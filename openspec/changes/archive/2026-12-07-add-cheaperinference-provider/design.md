# Design: Proveedor CheaperInference y arbitraje de precio

## Contexto

`BackendKind` es un enum cerrado (`Static`, `OpenrouterFree`, `OpenrouterPaid`) con la lógica por proveedor repartida en `config.rs` (`is_dynamic`, etc.), `discovery.rs` (`fetch_catalog` de OpenRouter, `ModelEntry`, cache, cuota) y `proxy.rs` (`expand_backends`). Los precios ya se normalizan a USD/1M en el ledger. Objetivo: segundo proveedor + arbitraje + extensibilidad, en un repo con ~238 tests unitarios y suite de integración determinista.

## Decisiones

### D1. Trait `Provider` (elegido) frente a tercer brazo de enum

Se extrae un trait en `src/providers/mod.rs`:

```rust
pub struct ProviderModel {
    pub id: String,
    pub context_length: Option<u32>,
    pub tool_use: bool,
    pub streaming: bool,
    pub is_free: bool,
    pub input_price_per_m: f64,   // USD / 1M tokens
    pub output_price_per_m: f64,  // USD / 1M tokens
}

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    fn name(&self) -> &'static str;
    async fn fetch_catalog(&self) -> Result<Vec<ProviderModel>, DiscoveryError>;
}
```

- `OpenRouterProvider` implementa `fetch_catalog` reutilizando la petición actual a `/api/v1/models` de OpenRouter; la cache (`CatalogCache`), el sondeo de cuota y el gate free quedan donde están y reciben `Vec<ProviderModel>`/`ModelEntry` convertidos. La conversión OpenRouter: `pricing.prompt`/`completion` por token → ×1_000_000; `0` en ambos → `is_free`.
- `CheaperInferenceProvider` parsea `pricing.input_per_million`/`output_per_million` (strings decimales, **precio efectivo ya descontado**; no usar `list_*`); `features` contiene `tool-use` → `tool_use`; `capabilities.streaming` → `streaming`; solo `type=="text"`.
- `BackendKind` sigue existiendo como discriminador de config (el YAML es el punto de entrada del usuario), pero deja de tener brazos con lógica propia donde importa: `expand_backends` y la validación delegan en el proveedor asociado al backend.

Motivación: con un tercer brazo, cada proveedor futuro repetiría los brazos de switch en tres ficheros. Con el trait, un proveedor nuevo es implementar `fetch_catalog` + entrada de config.

### D2. Identidad canónica: normalización conservadora + aliases

- OpenRouter: `vendor/model:tag` → se descarta `vendor/` y `:tag` → `model`. CheaperInference: id tal cual. Canonicalización: `trim`, `to_lowercase`. Match solo si igualdad exacta tras canonicalizar.
- El desacoplado de nombres por vendor (OpenRouter `deepseek/deepseek-chat-v3.1` vs CI `deepseek-v3.1`) NO se resuelve con heurísticas agresivas (riesgo de comparar modelos distintos). Para esos casos, config opcional:

```yaml
model_aliases:
  "deepseek-chat-v3.1": ["openrouter:deepseek/deepseek-chat-v3.1", "cheaperinference:deepseek-v3.1"]
```

- Clave de un alias = identidad canónica; los valores van cualificados con proveedor. Un slug solo puede aparecer en una entrada (validación de config, error al arrancar si hay conflicto).
- Los candidatos sin match se mantienen como modelos independientes (sin dedupe), nunca se descartan.

### D3. Arbitraje y orden de failover

En `expand_backends`, después de expandir y filtrar como hoy (blacklist, gate de cuota cerrado → candidato no disponible, tool-use si procede):

1. Cada candidato recibe su clave canónica.
2. Agrupar por clave canónica.
3. Dentro del grupo: orden estable por precio ascendente (`input_price*peso + output_price*peso`? No: se ordena por `(is_free desc, precio promedio blend como en el ledger asc, orden de config asc)` — el blend prompt/completion ya existe en el ledger y se reutiliza como precio de comparación).
4. Los grupos conservan la posición del primer candidato en el orden de expansión original (failover estable entre grupos).

Interacción con la cuota free de OpenRouter: si el gate está cerrado, los candidatos free ya no están disponibles y no participan en el orden (el segundo más barato disponible pasa a ser primero). El sticky-selection de `openrouter_paid` solo agrupa candidatos del mismo proveedor.

### D4. Métricas con `provider`

`llm_gateway_backend_attempts_total{route,backend,result}` y los gauges `llm_gateway_selected_model_price_usd` / `llm_gateway_allowlist_price_usd` ganan atributo `provider` con el valor del nombre del proveedor (`static` para backends fijos). No se elimina ningún atributo existente (cards/alertas existentes siguen funcionando).

### D5. Rechazadas

- Score de calidad entre modelos distintos (benchmark externo o curación): fuera de alcance; seleccionable en el futuro como segunda fase sobre el mismo `expand_backends`.
- Usar `usage.cost` de CheaperInference para el ledger: se mantiene el cálculo local con precios de catálogo, uniforme para todos los proveedores.
- Dedupe heurístico difuso de nombres (stemming, similitud): demasiado riesgo de falsos positivos.

## Riesgos

- Doble fetch de catálogo al arranque (OpenRouter + CI): se mitiga con la cache/TTL y refresco en background ya existentes; los fetch son independientes y un fallo de uno no bloquea el otro.
- Precio comparado con esquemas distintos: mitigado porque el trait normaliza a USD/1M en el borde.
- Alias mal escrito puede agrupar modelos distintos: validación en arranque + match cualificado con proveedor reduce el error a configuración explícita.

## Follow-ups conocidos

- `Catalogs::ensure` (CI) refresca de forma **bloqueante** con single-flight: cuando el TTL vence, la petición espera al fetch en vuelo en lugar de servir el snapshot vencido mientras el refresco corre en segundo plano (stale-while-revalidate). Follow-up aceptado: el fallo del fetch ya se cubre con stale-while-error (se sirve el snapshot previo), así que solo afecta a la latencia del primer candidato tras el vencimiento del TTL. No se reimplementa en este change.

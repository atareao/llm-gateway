# Change Proposal: Proveedor CheaperInference y arbitraje de precio

## Why

El gateway solo soporta OpenRouter como proveedor dinámico, con la lógica de catálogo y expansión acoplada a él en `config.rs`, `discovery.rs` y `proxy.rs`. Queremos añadir **CheaperInference** como segundo proveedor y seleccionar el **mejor candidato por precio** entre todos los proveedores configurados para el mismo modelo. Cada proveedor nuevo no puede exigir un brazo de enum hardcodeado en tres ficheros: se introduce una abstracción de proveedor ahora.

API de CheaperInference verificada (issue #77): catálogo `GET {base_url}/v1/models` y chat `POST {base_url}/v1/chat/completions`, OpenAI-compatible; el mapeo de `type`, `features` (`tool-use`), `streaming`, `is_free` y precios efectivos USD/1M queda especificado en el requirement del proveedor. `{base_url}` es el host de la API, sin prefijo de ruta.

Decisión de producto: la selección es **arbitraje por modelo canónico** (mismo modelo lógico → el proveedor más barato primero); no se introduce score de calidad entre modelos distintos.

## What Changes

- Nuevo módulo `src/providers/` con el trait `Provider`: normaliza la obtención de catálogo a `Vec<ProviderModel>` (id, contexto, tool-use, streaming, `is_free`, precios prompt/completion en USD/1M como `f64`). La implementación `OpenRouterProvider` migra la obtención de catálogo actual de `discovery.rs` (comportamiento preservado); la implementación `CheaperInferenceProvider` es nueva.
- Nuevo `BackendKind::CheaperInference` en `src/config.rs`; reutiliza los campos existentes de `Backend` (`base_url`, `api_key_env`, `timeout_ms`, `discovery`). El gate de cuota free solo aplica a OpenRouter.
- Bloque opcional top-level `model_aliases` en la config: mapa de identidad canónica → lista de slugs de proveedor para los casos que la normalización conservadora no puede casar sola.
- Identidad canónica de modelo: OpenRouter `vendor/model[:tag]` → modelo sin vendor ni tag; CheaperInference usa el id tal cual. Solo se agrupan candidatos con match exacto tras normalizar o vía alias.
- Arbitraje en `expand_backends`: tras expandir los backends dinámicos, los candidatos del mismo modelo canónico se ordenan por precio total estimado ascendente (con `price=0`/free primero), desempate por orden de config. Los `-batch`/`-fast`/sufijos de precio propio son modelos distintos y no se deduplican.
- Métricas y ledger: atributo `provider` (openrouter/cheaperinference/estático) en los intentos y en los gauges de precio, para poder verificar el ahorro del arbitraje.
- `gateway.yaml.example` actualizado con un backend `kind: cheaperinference` de ejemplo y la tabla `model_aliases`.

## Capabilities

### Modified Capabilities

- `gateway`: config de rutas admite `kind: cheaperinference`; la expansión de backends dinámicos incorpora el orden por precio entre proveedores del mismo modelo canónico; nueva abstracción de proveedor; nuevas métricas con `provider`.

## Impact

- Afecta: `src/config.rs` (nuevo `BackendKind`, `model_aliases`), nuevo `src/providers/` (trait + OpenRouter + CheaperInference), `src/discovery.rs` (el catálogo pasa por el trait; cache y cuota free se conservan), `src/proxy.rs` (`expand_backends` + arbitraje), `src/metrics.rs` (atributo `provider`), `gateway.yaml.example`.
- Specs: delta en `openspec/specs/gateway/spec.md` (2 requirements modificados, 3 añadidos).
- Sin cambio del contrato HTTP con el cliente. Las rutas existentes (`static`, `openrouter_free`, `openrouter_paid`) no cambian de comportamiento salvo el orden por precio cuando hay dos proveedores para el mismo modelo canónico en la misma ruta.
- Compatibilidad de config: `model_aliases` es opcional y su ausencia no rompe configs existentes.

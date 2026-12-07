# Proveedor CheaperInference y arbitraje de precio

## Qué es

El gateway incorpora un **proveedor de descuento** (`kind: cheaperinference`) y
un **arbitraje de precio por identidad canónica**. Un backend
`cheaperinference` descubre el catálogo del proveedor con
`GET {base_url}/v1/models` (autenticado con `Authorization: Bearer`), filtra
los modelos de texto (`type: "text"`) y los usa como candidatos dinámicos,
igual que los backends `openrouter_paid`/`openrouter_free`.

Sobre la expansión habitual, `expand_backends` agrupa los candidatos
**equivalentes** (misma identidad canónica, ver abajo) y los ordena por
**precio**: primero los gratuitos, después el *blend* de precios efectivos
ascendente y, a igualdad, el orden de la configuración. Así, si el mismo modelo
existe en CheaperInference y en OpenRouter, se sirve primero el más barato y el
failover conserva el resto de la cadena.

Los precios se normalizan a **USD por millón de tokens** (los **efectivos** ya
descontados, nunca los de lista), la misma unidad del ledger y de los eventos
`gateway_catalog`/`gateway_selection`. Además, las métricas de backend y el
evento `gateway_requests` incorporan el atributo **`provider`** para poder
distinguir a qué proveedor pertenece cada intento.

Es opt-in: las configuraciones existentes siguen funcionando sin cambios
(`kind` por defecto es `static` y los estáticos no participan en el arbitraje).

## Ficheros implicados

- `src/providers/mod.rs` (nuevo) — `ProviderModel` (entrada normalizada de
  catálogo con precios USD/1M), trait `Provider` (RPITIT nativo, sin
  `async-trait`), `canonical_id` (identidad canónica), `provider_name`
  (`static`, `openrouter`, `cheaperinference`), `build_alias_table`/`AliasError`
  y `arbitrate`/`ArbitrationCandidate`.
- `src/providers/cheaperinference.rs` (nuevo) — parser `parse_catalog`
  (filtro `type == "text"`, precios efectivos, flags `tool-use`,
  `streaming` e `is_free`), fetch del catálogo con Bearer, helper `api_base`
  y caché `Catalogs` on-demand con TTL, *single-flight* y *stale-while-error*.
- `src/providers/openrouter.rs` (nuevo) — `fetch_models` migrado de
  `discovery.rs` (que ahora delega; caché, cuota y gate quedan intactos) y
  normalización de modelos a `ProviderModel` (×1M, `0/0` → `is_free`,
  `tools`+`tool_choice` → `tool_use`). Migración por fases: fase 1 solo
  catálogo; la integración completa del pipeline OR es follow-up.
- `src/proxy.rs` — `expand_backends` con brazos explícitos por `BackendKind`
  (+ `expand_cheaperinference`: `missing_api_key` antes del fetch, filtro
  blacklist/tool-call, precios solo conocidos), `arbitrate_candidates`
  (agrupación y orden por precio real de cada proveedor) y
  `RequestEvent.provider`.
- `src/config.rs` — variante `BackendKind::CheaperInference` (requiere
  `api_key_env` como los demás dinámicos) y bloque top-level opcional
  `model_aliases`, validado en `validate()` (slugs duplicados rechazados al
  arrancar, con orden de error determinista).
- `src/metrics.rs` — atributo `provider` pre-registrado en
  `llm_gateway_backend_attempts_total`, `llm_gateway_backend_duration_seconds`,
  `llm_gateway_warmup_total` y en los gauges de precio
  (`llm_gateway_selected_model_price_usd`,
  `llm_gateway_allowlist_price_usd`).
- `src/discovery.rs` — delega `fetch_models` en `providers::openrouter`; añade
  `DiscoveryError::Body`; el ticker de refresco espera al refresco on-demand en
  vuelo antes de publicar gauges.
- `src/warmup.rs` — la base de la petición de warmup se normaliza por
  `BackendKind` (CI ⇒ `cheaperinference::api_base`, con `/v1`).
- `gateway.yaml.example` — ruta `savings` de ejemplo con
  `kind: cheaperinference` y bloque `model_aliases` comentado.

## Cómo funciona

### Catálogo

Cada backend CI consulta `GET {base_url}/v1/models` con
`Authorization: Bearer <CHEAPERINFERENCE_API_KEY>` y un timeout total
(`CATALOG_TIMEOUT`, 10 s). **`base_url` es el host de la API sin prefijo**
(p. ej. `https://api.cheaperinference.com`): el helper compartido
`cheaperinference::api_base` añade `/v1`, y el mismo helper se usa para el chat
de candidatos y para el warmup (todos piden `/v1/...`).

Del catálogo se conservan solo los modelos de texto (`type: "text"`, se
descartan embeddings, imágenes, rerankers…). De cada uno se extraen:

- **precios efectivos**: `pricing.input_per_million` y
  `pricing.output_per_million` en USD/1M, ya con el descuento aplicado (no los
  de lista). Un precio ausente, inválido, `NaN`, `inf` o negativo es
  **desconocido** (`f64::INFINITY`): nunca gratuito ni cero;
- **tool-calling**: `features` contiene `tool-use`;
- **streaming**: `capabilities.streaming`;
- **gratuito**: flag `is_free`.

El resultado se cachea por backend con TTL `refresh_interval_ms`. El refresco
es **on-demand**: cuando un candidato vence el TTL, la petición espera al
fetch en curso (*single-flight*) y, si falla, se conserva la última caché
válida (*stale-while-error*). Un backend sin `api_key_env` resuelta no llega a
pedir catálogo: se graba `missing_api_key` en su slot durante la expansión.

### Identidad canónica

Para decidir qué candidatos son «el mismo modelo» se canonicaliza el
identificador:

- **OpenRouter**: `vendor/model:tag` → `model` (sin `vendor/` ni `:tag`).
- **CheaperInference**: el id tal cual.
- Todo en minúsculas.

Cuando los slugs **no** coinciden entre proveedores (p. ej.
`deepseek/deepseek-chat-v3.1` en OpenRouter frente a `deepseek-v3.1` en CI), el
bloque opcional `model_aliases` agrupa slugs cualificados
(`"<proveedor>:<slug>"`) bajo una misma identidad canónica. Un slug solo puede
aparecer en una entrada: la validación rechaza la config si se duplica. Los
slugs cuya identidad natural ya coincide no necesitan alias.

### Arbitraje de precio

Tras la expansión (estáticos en su posición + candidatos dinámicos),
`arbitrate_candidates` agrupa los candidatos no estáticos por identidad
canónica y reordena **dentro** de cada grupo:

1. la posición del grupo es la del **primer candidato** que la declara en el
   orden de expansión (los grupos no cambian de sitio entre sí);
2. **`is_free` primero** (un gratuito gana siempre su grupo);
3. después, **precio blend ascendente** `0.75·p_in + 0.25·p_out` (los pesos de
   `classify::{PROMPT,COMPLETION}_WEIGHT`);
4. a igualdad de precio, **orden de configuración**; el sort es estable, así
   que los empates restantes conservan el orden de expansión.

El precio que arbitra es el **real de cada proveedor**: CI lo trae de su
catálogo y OpenRouter lo resuelve contra su snapshot de precios. Un precio
desconocido es `∞` y **jamás cuenta como gratuito**, de modo que no puede ganar
un grupo mixto. Si el candidato elegido falla (429/5xx/transporte), el failover
sigue con el siguiente del grupo (p. ej. CI → OR), y la histéresis/rotación de
`openrouter_paid`/`free` entre grupos queda intacta.

### Blacklist y cuota

La blacklist dinámica aplica igual que en los backends OR: un
`429`/`5xx`/`Retry-After` del modelo abre el cooldown
(`blacklist_cooldown_ms`) y lo excluye de la expansión. Los candidatos con el
gate de cuota diaria cerrado no participan en el arbitraje; pasa al siguiente
más barato disponible.

### Métricas y evento

El atributo **`provider`** (valores `static`, `openrouter`,
`cheaperinference`) se pre-registra en:

- `llm_gateway_backend_attempts_total` (counter, junto a `route`, `backend`,
  `result`);
- `llm_gateway_backend_duration_seconds` (histograma);
- `llm_gateway_warmup_total` (counter);
- `llm_gateway_selected_model_price_usd` (junto a `route`, `model`, `side`):
  se publica en el refresco y, desde ahora, también al servir la petición con
  éxito (streaming y no-streaming); un candidato sin precio conocido no publica
  precio (nunca `Infinity`);
- `llm_gateway_allowlist_price_usd` (junto a `model`).

El evento `gateway_requests` (ledger OTLP) lleva también `provider`, de modo
que en OpenObserve se puede filtrar el ahorro por proveedor. En OpenRouter el
gauge de precio repite la serie que ya publicaba el refresco (misma serie, sin
series nuevas).

## Variables / configuración

```yaml
route:
  - name: savings
    backend:
      - kind: cheaperinference
        base_url: "https://api.cheaperinference.com"   # host, SIN /v1
        api_key_env: "CHEAPERINFERENCE_API_KEY"
        timeout_ms: 30000          # opcional (no-stream: total; stream: primer byte)
        discovery:
          refresh_interval_ms: 300000    # TTL del catálogo (ms), refresco on-demand
          blacklist_cooldown_ms: 60000   # cooldown tras 429/5xx/Retry-After

# Aliases opcionales: solo para slugs que NO coinciden entre proveedores.
model_aliases:
  "deepseek-v3.1":
    - "openrouter:deepseek/deepseek-chat-v3.1"
    - "cheaperinference:deepseek-v3.1"
```

- **Variables de entorno**: `CHEAPERINFERENCE_API_KEY` (clave Bearer del
  proveedor). Se inyecta en producción vía **crypta** + podman secrets, como el
  resto de claves; nunca en repos.
- `kind: cheaperinference` es un backend dinámico y **exige `api_key_env`**
  (la validación de config lo rechaza si falta).
- `model_aliases` es top-level y opcional; los duplicados de slug fallan al
  arrancar con error determinista.

## Cómo habilitar / desplegar

1. Añadir la clave al almacén de crypta del host y pasarla al contenedor como
   secret (`CHEAPERINFERENCE_API_KEY`).
2. Añadir la ruta (o el backend a una ruta existente) en `gateway.yaml` como en
   el ejemplo anterior, preferiblemente **delante** del backend OR equivalente
   si se quiere que el ahorro sea el camino feliz (el arbitraje reordena
   dentro del grupo, pero la posición del grupo la marca el primer candidato).
3. Añadir `model_aliases` solo si algún slug no coincide entre proveedores.
4. Arrancar (o reiniciar) el gateway y verificar:
   - `GET /metrics`: series `llm_gateway_backend_attempts_total` con
     `provider="cheaperinference"` y el gauge de precio del modelo elegido;
   - logs/evento `gateway_requests` con `provider="cheaperinference"`;
   - en un grupo mixto, `x-gateway-backend` apunta primero al candidato más
     barato (CI) y, tras forzar su fallo, hace failover al OR.

## Verificación

- `cargo test --no-fail-fast`: 462 tests (238 lib + integración), incluidos
  `tests/providers.rs` (parser, identidad canónica, aliases, arbitraje),
  `tests/cheaperinference.rs` (catálogo mock, contrato de URLs exacto
  `/v1/models` y `/v1/chat/completions`, failover con catálogo caído,
  `missing_api_key`, métricas con `provider`) y `tests/route_regression.rs`
  (rutas `static`/`openrouter_free`/`openrouter_paid` sin cambio de orden).
- `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` limpios.
- Verificación con la API real: hosts `api.` y `www.` de CheaperInference
  responden `200` en `/v1/models` (el `base_url` de config es el host).

## Decisiones y follow-ups

- **Precios efectivos en USD/1M como unidad única**: catálogo, ledger y
  eventos comparten unidad; el blend del arbitraje reusa
  `classify::{PROMPT,COMPLETION}_WEIGHT` en vez de definir pesos nuevos.
- **Precio desconocido = `∞`, nunca gratuito**: hallazgo crítico de la
  auditoría (los candidatos OR entraban como `(0.0, 0.0)` y ganaban siempre
  los grupos mixtos); el precio real de cada proveedor llega al arbitraje vía
  `candidate_price` (CI de su catálogo, OR de su snapshot).
- **Contrato de URLs `{base_url}/v1/...` con base sin prefijo**: helper único
  `cheaperinference::api_base` compartido por catálogo, chat y warmup; test de
  contrato que exige los paths exactos.
- **Migración de `OpenRouterProvider` por fases**: fase 1 (esta) mueve el
  catálogo al trait `Provider` y `discovery.rs` delega; la integración completa
  del pipeline OR (cuota, gate, selección pegajosa) sobre el proveedor queda
  como follow-up para no arriesgar el motor existente.
- **Arbitraje conservador**: no reordena grupos entre sí (histéresis y rotación
  de OR intactas), y los aliases solo unen slugs que la identidad natural no
  iguala; duplicados rechazados en config.
- **Follow-up — `Catalogs::ensure` bloqueante**: hoy el refresco on-demand
  bloquea la petición hasta resolver (*single-flight* con stale-while-error);
  un *stale-while-revalidate* puro (responder con la copia y refrescar en
  segundo plano, como hace el ticker de OR) quedaría para una iteración
  posterior.
- **Follow-up — menciones restantes del review (6/8)**: ver tasks 5.x del
  change para el detalle de los hallazgos ya resueltos y los documentados sin
  cablear.

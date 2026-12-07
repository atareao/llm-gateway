# Delta de Especificación: add-cheaperinference-provider

## ADDED Requirements

### Requirement: Abstracción de proveedores (trait `Provider`)

El gateway SHALL definir un trait `Provider` en `src/providers/` que normalice la obtención de catálogos a `Vec<ProviderModel>`, con precios en USD por millón de tokens (`input_price_per_m`, `output_price_per_m`), flags `tool_use`, `streaming` e `is_free`. La implementación de OpenRouter SHALL preservar el comportamiento actual del catálogo (filtros, cache TTL, cuota free) y las implementaciones SHALL poder fallar de forma independiente sin afectar a los demás proveedores de la misma ruta.

#### Scenario: Catálogo de un proveedor caído no afecta al resto
- **GIVEN** una ruta con backends de OpenRouter y CheaperInference
- **WHEN** el catálogo de CheaperInference responde error de red
- **THEN** la expansión sigue produciendo los candidatos de OpenRouter
- **AND** se registra un evento de error de descubrimiento con `provider="cheaperinference"`

#### Scenario: Regresión del catálogo de OpenRouter
- **GIVEN** la configuración existente con `openrouter_free` y `openrouter_paid`
- **WHEN** el gateway arranca y refresca el catálogo
- **THEN** los candidatos y su clasificación por perfil son los mismos que antes del cambio

### Requirement: Proveedor CheaperInference

El gateway SHALL soportar `kind: cheaperinference` en la config de rutas, con `base_url`, `api_key_env`, `timeout_ms` y bloque `discovery` como el resto de backends dinámicos. El catálogo SHALL obtenerse de `GET {base_url}/v1/models` con `Authorization: Bearer` y el chat de `POST {base_url}/v1/chat/completions`, donde `{base_url}` es el **host de la API** (p. ej. `https://api.cheaperinference.com`, sin prefijo de ruta; el gateway añade `/v1`). De la respuesta SHALL considerarse solo `type=="text"`; `features` que contenga `tool-use` mapea a `tool_use=true`; `capabilities.streaming` a `streaming`; `is_free` se toma del campo homónimo; los precios SHALL parsearse de `pricing.input_per_million` y `pricing.output_per_million` (strings decimales, precio efectivo ya descontado) a USD/1M; un precio ausente, no finito (`NaN`/`inf`) o negativo SHALL tratarse como **desconocido** (nunca como gratuito ni como `0`). Sin API key resoluble, el proveedor SHALL quedar excluido con `result="missing_api_key"` como el resto de backends.

#### Scenario: Expansión del catálogo de CheaperInference
- **GIVEN** un backend `kind: cheaperinference` con catálogo disponible
- **WHEN** se expande la ruta
- **THEN** se generan candidatos por cada modelo `type=="text"` elegible
- **AND** ningún modelo `embedding`, `image`, `rerank` u otro tipo no-text produce candidato

#### Scenario: API key ausente
- **GIVEN** un backend `cheaperinference` con `api_key_env` sin resolver
- **WHEN** se expande la ruta
- **THEN** el proveedor se excluye de los candidatos con `result="missing_api_key"`
- **AND** los candidatos del resto de proveedores de la ruta siguen disponibles

#### Scenario: Precios efectivos
- **GIVEN** un modelo con `input_per_million: "0.812500"` y `discount_percent: "35.00"`
- **WHEN** se normaliza al catálogo del proveedor
- **THEN** `input_price_per_m` es `0.8125` (precio efectivo, no `list_input_per_million`)

### Requirement: Identidad canónica de modelo y arbitraje de precio

El gateway SHALL asignar a cada candidato dinámico una identidad canónica: para OpenRouter, el modelo sin prefijo `vendor/` ni sufijo `:tag`; para CheaperInference, el id; todo en minúsculas. La tabla opcional `model_aliases` de la config SHALL poder agrupar explícitamente slugs cualificados por proveedor (`"<proveedor>:<slug>"`) bajo una identidad canónica. Los candidatos de la misma identidad canónica disponibles en la misma expansión SHALL ordenarse por precio (blend del ledger) ascendente, con `is_free` primero, y desempate por orden de config; los demás grupos SHALL conservar el orden de expansión original. Los modelos con sufijos de precio propio (`-batch`, `-fast`, …) SHALL tratarse como modelos distintos.

#### Scenario: Mismo modelo en dos proveedores gana el más barato
- **GIVEN** el modelo canónico `deepseek-chat-v3.1` disponible en OpenRouter a 1.25 USD/1M y en CheaperInference a 0.8125 USD/1M
- **WHEN** se expande la ruta
- **THEN** el primer candidato es el de CheaperInference
- **AND** el de OpenRouter queda como fallback inmediato

#### Scenario: Empate de precio mantiene el orden de config
- **GIVEN** el mismo modelo canónico al mismo precio en ambos proveedores
- **WHEN** se expande la ruta
- **THEN** el orden entre ellos es el orden de los backends en la config

#### Scenario: Alias agrupa nombres distintos
- **GIVEN** `model_aliases` con `deepseek-chat-v3.1: ["openrouter:deepseek/deepseek-chat-v3.1", "cheaperinference:deepseek-v3.1"]`
- **WHEN** se expande la ruta
- **THEN** ambos slugs comparten identidad canónica y se arbitran por precio

#### Scenario: Gate de cuota cerrado desplaza al siguiente más barato
- **GIVEN** el candidato free de OpenRouter (precio 0) con el gate de cuota cerrado y el mismo modelo canónico disponible en CheaperInference de pago
- **WHEN** se expande la ruta
- **THEN** el primer candidato disponible es el de CheaperInference

#### Scenario: Sufijos de precio propio no se deduplican
- **GIVEN** `model-a` y `model-a-batch` presentes en ambos proveedores
- **WHEN** se expande la ruta
- **THEN** `model-a` se arbitra solo entre los `model-a` y `model-a-batch` solo entre los `-batch`

## MODIFIED Requirements

### Requirement: Configuración de rutas por YAML

(Se modifica el vocabulario de `kind` y se añade el bloque opcional top-level `model_aliases`; el resto del requirement queda como está.)

El gateway SHALL aceptar `kind: cheaperinference` en los backends de las rutas, con la misma forma de config que los backends dinámicos existentes. El bloque top-level `model_aliases` es opcional, un mapa `<identidad_canónica> → [<proveedor>:<slug>]`; si un mismo slug aparece en dos entradas, la validación de config SHALL fallar al arrancar.

#### Scenario: Config válida con CheaperInference
- **GIVEN** un `gateway.yaml` con una ruta cuyo backend declara `kind: cheaperinference` y `api_key_env: CHEAPERINFERENCE_API_KEY`
- **WHEN** arranca el gateway
- **THEN** la config se valida y la ruta funciona con el proveedor

#### Scenario: Alias duplicado rechazado
- **GIVEN** `model_aliases` donde un mismo slug aparece en dos identidades
- **WHEN** arranca el gateway
- **THEN** la validación de config falla con mensaje que identifica el slug y las dos entradas

### Requirement: Expansión y rotación de backends dinámicos

(Se modifica el orden de los candidatos tras la expansión; los mecanismos de rotación, blacklist y failover quedan como están.)

Tras expandir los backends dinámicos, los candidatos disponibles SHALL agruparse por identidad canónica y ordenarse según el requirement "Identidad canónica de modelo y arbitraje de precio". La rotación, la blacklist y el failover SHAN'T cambiar de semántica.

#### Scenario: Failover tras el más barato funciona como siempre
- **GIVEN** una ruta cuyo primer candidato (el más barato) responde `503` reintentable
- **WHEN** llega una petición
- **THEN** el siguiente candidato del grupo (segundo proveedor del mismo modelo) es el siguiente intento
- **AND** `llm_gateway_failover_total{route}` vale `1`

### Requirement: Métricas de peticiones, failover y backends

(Se añade el atributo `provider`; lo demás queda como está.)

`llm_gateway_backend_attempts_total{route,backend,result}` SHALL incorporar el atributo `provider` con el nombre del proveedor del backend (`openrouter`, `cheaperinference` o `static`). Los gauges `llm_gateway_selected_model_price_usd` y `llm_gateway_allowlist_price_usd` SHALL incorporar el mismo atributo. El evento `gateway_requests` SHALL incluir el campo `provider` del backend que atendió la petición.

#### Scenario: Atributo provider en el intento
- **GIVEN** una petición atendida por un candidato de CheaperInference
- **WHEN** se registran las métricas
- **THEN** `llm_gateway_backend_attempts_total{provider="cheaperinference",...}` vale `1`
- **AND** el evento `gateway_requests` lleva `provider="cheaperinference"`

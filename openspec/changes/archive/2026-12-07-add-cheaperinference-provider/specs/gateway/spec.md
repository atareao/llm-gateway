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

### Requirement: Identidad canónica de modelo y arbitraje de precio

El gateway SHALL asignar a cada candidato dinámico una identidad canónica: para OpenRouter, el modelo sin prefijo `vendor/` ni sufijo `:tag`; para CheaperInference, el id; todo en minúsculas. La tabla opcional `model_aliases` de la config SHALL poder agrupar explícitamente slugs cualificados por proveedor (`"<proveedor>:<slug>"`). Los candidatos de la misma identidad canónica disponibles en la misma expansión SHALL ordenarse por precio (blend del ledger) ascendente, con `is_free` primero, y desempate por orden de config; los demás grupos SHALL conservar el orden de expansión original. Los modelos con sufijos de precio propio (`-batch`, `-fast`, …) SHALL tratarse como modelos distintos.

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

El gateway SHALL configurarse con un fichero YAML (por defecto `gateway.yaml`, o la ruta indicada por `GATEWAY_CONFIG`) que define una lista de rutas; cada ruta tiene un `name` y una lista ordenada `backend`. Cada `Backend` SHALL tener un `kind` opcional (`static` por defecto, `openrouter_free` o `cheaperinference`). Un `Backend` con `kind: static` SHALL requerir `base_url` y `model`. Un `Backend` con `kind: openrouter_free` SHALL requerir `base_url` y `api_key_env`, SHALL aceptar un `profile` opcional (`architect` | `code` | `writer`, default `code`) y un bloque `discovery` opcional. Un `Backend` con `kind: cheaperinference` SHALL usar la misma forma de config que los backends dinámicos existentes (`base_url`, `api_key_env`, `timeout_ms` y bloque `discovery` opcionales). El bloque `Discovery` SHALL aplicar defaults por campo: `refresh_interval_ms` (default `300000`) y `blacklist_cooldown_ms` (default `60000`); `min_context` y `overrides` SHALL ser opcionales. Un bloque `discovery` con solo `min_context` SHALL ser válido. Los valores explícitos de `refresh_interval_ms` o `blacklist_cooldown_ms` iguales a `0` SHALL ser error de configuración que indique la ruta y el backend. El gateway SHALL aceptar además un bloque top-level `model_aliases` opcional, un mapa `<identidad_canónica> → [<proveedor>:<slug>]`; si un mismo slug aparece en dos entradas, la validación de config SHALL fallar al arrancar.

- `pub struct Discovery { pub refresh_interval_ms: u64, pub blacklist_cooldown_ms: u64, pub min_context: Option<u32>, pub overrides: Option<ClassifyOverrides> }`
- `refresh_interval_ms` SHALL deserializarse con `#[serde(default = "default_refresh_interval_ms")]`.
- `blacklist_cooldown_ms` SHALL deserializarse con `#[serde(default = "default_blacklist_cooldown_ms")]`.

**Scenarios:**

#### Scenario: Config válida
- **GIVEN** un `gateway.yaml` con una ruta `mech-writer` y dos backends
- **WHEN** se carga la config
- **THEN** la ruta existe con 2 backends en orden

#### Scenario: Config válida con CheaperInference
- **GIVEN** un `gateway.yaml` con una ruta cuyo backend declara `kind: cheaperinference` y `api_key_env: CHEAPERINFERENCE_API_KEY`
- **WHEN** arranca el gateway
- **THEN** la config se valida y la ruta funciona con el proveedor

#### Scenario: Ruta sin backends
- **GIVEN** una ruta con `backend: []`
- **WHEN** se valida
- **THEN** error de configuración indicando el nombre de la ruta

#### Scenario: Fichero ausente
- **GIVEN** que `GATEWAY_CONFIG` apunta a un fichero inexistente
- **WHEN** arranca
- **THEN** el proceso aborta con un error claro

#### Scenario: YAML inválido
- **GIVEN** un `gateway.yaml` con sintaxis YAML incorrecta
- **WHEN** se carga
- **THEN** el proceso aborta con un error que incluye la línea y la columna del problema

#### Scenario: Backend estático sin `kind`
- **GIVEN** un `gateway.yaml` con un backend sin `kind` y con `base_url` y `model`
- **WHEN** se carga la config
- **THEN** el backend se interpreta como `kind: static` y la ruta queda disponible

#### Scenario: Backend dinámico válido
- **GIVEN** un backend con `kind: openrouter_free`, `base_url`, `api_key_env` y `profile: code`
- **WHEN** se carga la config
- **THEN** el backend se acepta como dinámico con perfil `code`

#### Scenario: Backend estático sin `model`
- **GIVEN** un backend con `kind: static` sin `model`
- **WHEN** se valida
- **THEN** error de configuración indicando el nombre de la ruta y el backend

#### Scenario: Backend dinámico sin `api_key_env`
- **GIVEN** un backend con `kind: openrouter_free` sin `api_key_env`
- **WHEN** se valida
- **THEN** error de configuración indicando el backend afectado

#### Scenario: Perfil inválido
- **GIVEN** un backend con `kind: openrouter_free` y `profile: cualquiera`
- **WHEN** se valida
- **THEN** error de configuración listando los perfiles admitidos

#### Scenario: `discovery` con solo `min_context`
- **GIVEN** un backend `openrouter_free` con `discovery: { min_context: 32768 }`
- **WHEN** se carga la config
- **THEN** el bloque se acepta con `refresh_interval_ms` y `blacklist_cooldown_ms` en sus valores por defecto

#### Scenario: `discovery` vacío
- **GIVEN** un backend `openrouter_free` con `discovery: {}`
- **WHEN** se carga la config
- **THEN** el bloque se acepta con todos los campos en sus valores por defecto

#### Scenario: TTL cero explícito
- **GIVEN** un bloque `discovery` con `refresh_interval_ms: 0`
- **WHEN** se valida
- **THEN** error de configuración que indica ruta, backend y campo

#### Scenario: Alias duplicado rechazado
- **GIVEN** `model_aliases` donde un mismo slug aparece en dos identidades
- **WHEN** arranca el gateway
- **THEN** la validación de config falla con mensaje que identifica el slug y las dos entradas

### Requirement: Expansión y rotación de backends dinámicos

En cada petición, el gateway SHALL expandir cada `Backend` de tipo `openrouter_free` a la lista de modelos concretos clasificados para su perfil, en la misma posición que ocupa dentro de la ruta, y SHALL excluir los modelos en blacklist. Por defecto (`discovery.rotation` ausente o `false`), el gateway SHALL aplicar selección pegajosa: SHALL mantener como primer candidato el modelo elegido en la expansión anterior de ese `(route, backend)` mientras siga siendo elegible (presente en el catálogo y no en blacklist); si no hay estado previo o el modelo pegajoso deja de ser elegible, SHALL elegir el primer modelo de la clasificación y SHALL mantenerlo. El resto de modelos elegibles SHALL seguir en el orden de la clasificación como cadena de failover. Con `discovery.rotation: true`, el gateway SHALL aplicar rotación round-robin entre peticiones sucesivas, de modo que el orden de expansión avance en cada petición. El candidato resultante SHALL ser una estructura ligera que contenga únicamente el índice de slot, `model`, `base_url`, `timeout_ms`, `api_key_env` y el cooldown de blacklist aplicable; la expansión no SHALL clonar el `Backend` completo (ni `discovery`, ni `overrides`, ni `warmup`). La resolución del modelo, la cabecera de autenticación, el timeout y el marcado en blacklist SHALL producir exactamente los mismos valores que antes del cambio. Tras expandir los backends dinámicos, los candidatos disponibles SHALL agruparse por identidad canónica y ordenarse según el requirement "Identidad canónica de modelo y arbitraje de precio" (precio ascendente, `is_free` primero, desempate por orden de config). La rotación, la blacklist y el failover SHAN'T cambiar de semántica.

**Scenarios:**

#### Scenario: Selección pegajosa por defecto
- **GIVEN** una ruta con un backend `openrouter_free`, varios modelos elegibles y `discovery.rotation` ausente o `false`
- **WHEN** llegan peticiones sucesivas sin que el modelo elegido deje de ser elegible
- **THEN** todas las expansiones devuelven el mismo primer candidato (el primero de la clasificación)
- **AND** el resto de elegibles sigue en el orden de la clasificación como failover

#### Scenario: Rotación round-robin
- **GIVEN** una ruta con un backend `openrouter_free`, varios modelos elegibles y `discovery.rotation: true` (rotación opt-in)
- **WHEN** llegan peticiones sucesivas
- **THEN** el primer modelo de la lista rota de forma round-robin entre peticiones

#### Scenario: Cambio de pegajoso por blacklist
- **GIVEN** un modelo pegajoso `A` que pasa a estar blacklisted
- **WHEN** se expande el backend dinámico
- **THEN** el primer candidato pasa a ser el primer elegible `B`
- **AND** las expansiones sucesivas mantienen `B` mientras siga elegible

#### Scenario: Cambio de pegajoso por baja del catálogo
- **GIVEN** un modelo pegajoso `A` que desaparece del catálogo tras un refresco
- **WHEN** se expande el backend dinámico
- **THEN** el primer candidato pasa a ser el primer elegible `B`
- **AND** las expansiones sucesivas mantienen `B` mientras siga elegible

#### Scenario: Expansión en posición
- **GIVEN** una ruta con un backend dinámico entre dos backends estáticos
- **WHEN** se resuelve la ruta
- **THEN** los modelos expandidos aparecen entre el primero y el último backend estático

#### Scenario: Exclusión de blacklist
- **GIVEN** un modelo marcado en blacklist
- **WHEN** se expande el backend dinámico
- **THEN** ese modelo no aparece entre los candidatos

#### Scenario: Perfil sin modelos elegibles
- **GIVEN** un perfil sin ningún modelo elegible tras el filtrado
- **WHEN** se resuelve la ruta
- **THEN** el backend dinámico no aporta candidatos y la ruta continúa con el siguiente backend

#### Scenario: Candidato ligero sin clon del backend
- **GIVEN** una ruta con un backend dinámico con `discovery.overrides` y `warmup` declarados
- **WHEN** se expande la ruta
- **THEN** cada candidato expone solo `model`, `base_url`, `timeout_ms` y `api_key_env` (más slot y cooldown) y la petición se envía con el `model` expandido y la `api_key_env` del backend original

#### Scenario: Blacklist compartida entre rutas
- **GIVEN** dos rutas con la misma `base_url` y perfiles distintos
- **WHEN** un modelo se marca en blacklist desde la primera ruta
- **THEN** la segunda ruta tampoco lo propone mientras dure el cooldown

#### Scenario: `/v1/models` deduplica sin duplicados
- **GIVEN** dos backends dinámicos con perfiles distintos que producen modelos solapados
- **WHEN** se consulta `GET /v1/models`
- **THEN** cada identificador aparece una sola vez

#### Scenario: Failover tras el más barato funciona como siempre
- **GIVEN** una ruta cuyo primer candidato (el más barato) responde `503` reintentable
- **WHEN** llega una petición
- **THEN** el siguiente candidato del grupo (segundo proveedor del mismo modelo) es el siguiente intento
- **AND** `llm_gateway_failover_total{route}` vale `1`

### Requirement: Métricas de peticiones, failover y backends

El gateway SHALL registrar, por cada petición a `/v1/chat/completions`:

- `llm_gateway_requests_total{route,streaming,outcome}` con `outcome` en `success`, `upstream_error` o `all_failed`.
- `llm_gateway_request_duration_seconds{route,streaming}` como histograma con los buckets `0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120` y `+Inf`.
- `llm_gateway_failover_total{route}` incrementado **una vez** por petición que necesitó más de un intento.

Y por cada intento contra un backend:

- `llm_gateway_backend_attempts_total{route,backend,provider,result}` con `provider` en `openrouter`, `cheaperinference` o `static` y `result` en `success`, `upstream_error`, `retryable_status`, `transport_error`, `first_byte_timeout`, `missing_api_key`, `body_error` o `no_tool_call`.
- `llm_gateway_backend_duration_seconds{route,backend}` como histograma con los mismos buckets.

Las peticiones rechazadas antes de resolver ruta SHALL incrementar `llm_gateway_errors_total{kind}` con `kind` en `invalid_request` o `model_not_found`.

El `outcome` de la petición SHALL ser `success` cuando el backend elegido devuelva una respuesta `2xx`; SHALL ser `upstream_error` cuando el backend elegido devuelva una respuesta **no `2xx` y no reintentable** (pasada tal cual al cliente); SHALL ser `all_failed` cuando se agote la cadena de backends sin obtener respuesta. El `result` del intento SHALL ser `upstream_error` en el mismo caso de respuesta no `2xx` no reintentable. Los gauges `llm_gateway_selected_model_price_usd` y `llm_gateway_allowlist_price_usd` SHALL incorporar el mismo atributo `provider` con el nombre del proveedor del backend. El evento `gateway_requests` SHALL incluir el campo `provider` del backend que atendió la petición.

**Scenarios:**

#### Scenario: Petición con éxito
- **GIVEN** una ruta con un backend que responde `200`
- **WHEN** llega una petición no-stream
- **THEN** `llm_gateway_requests_total{route="mech-writer",streaming="false",outcome="success"}` vale `1`
- **AND** `llm_gateway_backend_attempts_total{route="mech-writer",backend="<id>",result="success"}` vale `1`
- **AND** `llm_gateway_failover_total{route="mech-writer"}` vale `0`

#### Scenario: Error de upstream pasado al cliente
- **GIVEN** una ruta con un backend que responde `400`
- **WHEN** llega una petición no-stream
- **THEN** la respuesta al cliente es `400` con el cuerpo del upstream, sin cambios
- **AND** `llm_gateway_requests_total{route="mech-writer",streaming="false",outcome="upstream_error"}` vale `1`
- **AND** `llm_gateway_backend_attempts_total{route="mech-writer",backend="<id>",result="upstream_error"}` vale `1`
- **AND** `llm_gateway_requests_total{route="mech-writer",streaming="false",outcome="success"}` NO se incrementa

#### Scenario: Error de upstream en streaming
- **GIVEN** una ruta con un backend que responde `422` a una petición `stream: true`
- **WHEN** llega la petición
- **THEN** el cliente recibe `422`
- **AND** `llm_gateway_requests_total{route="mech-writer",streaming="true",outcome="upstream_error"}` vale `1`

#### Scenario: Failover por backend caído
- **GIVEN** una ruta con primario caído y fallback OK
- **WHEN** llega una petición
- **THEN** `llm_gateway_failover_total{route="mech-writer"}` vale `1`
- **AND** el primario acumula `result="transport_error"`
- **AND** el fallback acumula `result="success"`

#### Scenario: Failover por status reintentable
- **GIVEN** un primario que responde `503` y un fallback que responde `200`
- **WHEN** llega una petición
- **THEN** el primario acumula `result="retryable_status"`
- **AND** la respuesta es `200`

#### Scenario: Todos los backends fallan
- **GIVEN** una ruta con todos los backends caídos
- **WHEN** llega una petición
- **THEN** responde `502`
- **AND** `llm_gateway_requests_total{...,outcome="all_failed"}` vale `1`

#### Scenario: Modelo desconocido
- **GIVEN** una petición con `model: "no-existe"`
- **WHEN** se atiende
- **THEN** responde `404`
- **AND** `llm_gateway_errors_total{kind="model_not_found"}` vale `1`

#### Scenario: `api_key_env` sin resolver
- **GIVEN** un backend con `api_key_env` apuntando a una variable no definida
- **WHEN** se intenta usar
- **THEN** acumula `result="missing_api_key"` y se pasa al siguiente backend

#### Scenario: Atributo provider en el intento
- **GIVEN** una petición atendida por un candidato de CheaperInference
- **WHEN** se registran las métricas
- **THEN** `llm_gateway_backend_attempts_total{provider="cheaperinference",...}` vale `1`
- **AND** el evento `gateway_requests` lleva `provider="cheaperinference"`
# gateway Specification

## Purpose
Proxy local compatible con la API de OpenAI que enruta cada petición a una cadena ordenada de backends y hace failover antes del primer token, permitiendo usar modelos locales sin perder robustez.

## Requirements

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

### Requirement: Endpoint compatible con OpenAI

El gateway SHALL exponer `POST /v1/chat/completions`, que SHALL aceptar el mismo cuerpo que la API de OpenAI.

**Scenarios:**

#### Scenario: Modelo lógico conocido
- **GIVEN** una ruta `mech-writer`
- **WHEN** llega `POST /v1/chat/completions` con `{"model":"mech-writer", ...}`
- **THEN** se reenvía al backend primario con `model` sustituido por el suyo

#### Scenario: Modelo desconocido
- **GIVEN** que no existe la ruta `foo`
- **WHEN** llega `{"model":"foo"}`
- **THEN** responde `404` con error estilo OpenAI `model_not_found`

### Requirement: Paso transparente del cuerpo y de los tool_calls

El gateway SHALL reenviar el cuerpo tal cual, sustituyendo únicamente el campo `model` por el del backend de destino. El gateway SHALL NOT modificar ni eliminar ningún otro campo de la petición, incluidos `tools` y `tool_choice`. El gateway MAY inspeccionar el cuerpo de la **respuesta** para decidir el failover, pero SHALL devolver al cliente los bytes del upstream sin alterarlos.

**Scenarios:**

#### Scenario: Preserva campos desconocidos
- **GIVEN** un cuerpo con `tools`, `tool_choice`, `temperature`, `response_format` y un campo futuro `x_custom`
- **WHEN** se reenvía
- **THEN** el backend recibe exactamente esos campos
- **AND** solo `model` cambió

#### Scenario: Preserva tool_calls en la respuesta
- **GIVEN** que el backend responde con `tool_calls`
- **WHEN** el gateway devuelve la respuesta
- **THEN** el cliente recibe los `tool_calls` intactos

#### Scenario: La inspección no altera la respuesta
- **GIVEN** una respuesta `200` cuyo cuerpo se inspecciona para decidir el failover
- **WHEN** el gateway la devuelve al cliente
- **THEN** el cuerpo es byte a byte el del upstream
- **AND** el `content-type` del upstream se preserva

### Requirement: Streaming SSE

El gateway SHALL reenviar los chunks SSE del backend en streaming, sin bufferizar, terminando con `data: [DONE]`.

**Scenarios:**

#### Scenario: Passthrough de stream
- **GIVEN** `stream: true`
- **WHEN** el backend emite chunks SSE `data:`
- **THEN** el gateway los reenvía en streaming sin bufferizar
- **AND** termina con `data: [DONE]`

#### Scenario: Stream no solicitado
- **GIVEN** `stream` ausente o `false`
- **THEN** la respuesta se devuelve sin streaming

### Requirement: Failover antes del primer token

Ante fallo de conexión, timeout, `429`, `5xx`, o un `403`/`404` de un backend del tier free (`openrouter_free`) **antes de emitir el primer byte**, el gateway SHALL reintentar con el siguiente backend de la cadena. Un `403` o `404` de un backend de pago (`openrouter_paid`) o de un backend `static` NO SHALL considerarse reintentable y SHALL devolverse al cliente tal cual. El resto de `4xx` distintos de `429` (p. ej. `401`) tampoco SHALL reintentarse.

**Scenarios:**

#### Scenario: Primario caído
- **GIVEN** `mech-writer` con el primario local caído y un fallback remoto
- **WHEN** llega la petición
- **THEN** intenta el primario, falla, y responde desde el fallback
- **AND** la respuesta incluye la cabecera `x-gateway-backend` con el fallback usado

#### Scenario: Primario OK
- **GIVEN** que el primario responde `200`
- **THEN** NO se usa el fallback
- **AND** `x-gateway-backend` indica el primario

#### Scenario: Todos los backends fallan
- **GIVEN** todos los backends caídos
- **THEN** responde `502` con un error estilo OpenAI

#### Scenario: Corte a mitad de stream
- **GIVEN** que el primario empieza a emitir y se corta
- **THEN** NO se reintenta (limitación documentada)
- **AND** se cierra el stream con error

#### Scenario: 403 de un modelo free hace failover
- **GIVEN** una ruta cuyo primer backend es `openrouter_free` y devuelve `403` ("not available in your region")
- **WHEN** llega la petición
- **THEN** el gateway reintenta con el siguiente backend (de pago o estático)
- **AND** la respuesta proviene del siguiente backend, no del 403

#### Scenario: 403 de un backend estático no hace failover
- **GIVEN** una ruta con dos backends `static` y el primero responde `403`
- **WHEN** llega la petición
- **THEN** el gateway devuelve el `403` al cliente sin reintentar
- **AND** el segundo backend no se contacta

#### Scenario: 404 de un modelo free hace failover
- **GIVEN** una ruta cuyo primer backend es `openrouter_free` y el endpoint roto devuelve `404`
- **WHEN** llega la petición
- **THEN** el gateway reintenta con el siguiente backend (de pago, CheaperInference o estático)
- **AND** la respuesta proviene del siguiente backend, no del 404

#### Scenario: 404 de un backend de pago o estático no hace failover
- **GIVEN** una ruta con dos backends `openrouter_paid`/`static` y el primero responde `404`
- **WHEN** llega la petición
- **THEN** el gateway devuelve el `404` al cliente sin reintentar
- **AND** el segundo backend no se contacta

### Requirement: Endpoints auxiliares

El gateway SHALL exponer `GET /v1/models` y `GET /healthz`.

**Scenarios:**

#### Scenario: Listado de modelos
- **GIVEN** la config cargada
- **WHEN** `GET /v1/models`
- **THEN** devuelve la lista de nombres lógicos de ruta

#### Scenario: Salud
- **WHEN** `GET /healthz`
- **THEN** responde `200` con `ok`

### Requirement: Secretos solo por entorno

El gateway SHALL resolver las claves de API exclusivamente desde variables de entorno, nunca desde el YAML.

**Scenarios:**

#### Scenario: Clave resuelta en tiempo de petición
- **GIVEN** un backend con `api_key_env = "OPENROUTER_API_KEY"`
- **WHEN** se reenvía
- **THEN** se añade `Authorization: Bearer <valor>`
- **AND** la clave NUNCA aparece en los logs

#### Scenario: Variable ausente
- **GIVEN** que `api_key_env` apunta a una variable no definida
- **THEN** ese backend se considera no disponible y se salta al siguiente

### Requirement: Presupuesto de timeout por defecto sin `timeout_ms`

Cuando un backend no declara `timeout_ms`, el gateway SHALL aplicar un presupuesto por defecto que acote la petición y permita disparar el failover. El presupuesto SHALL diferir según el modo:

- **No-stream**: un **timeout total** de la petición (`DEFAULT_REQUEST_TIMEOUT`), que abarca desde el establecimiento de la conexión hasta el último byte del cuerpo.
- **Stream**: un **time-to-first-byte** (`DEFAULT_FIRST_BYTE_TIMEOUT`), que acota únicamente el arranque; una vez recibidas las cabeceras, el stream fluye sin deadline.

Si el backend **sí** declara `timeout_ms`, ese valor SHALL tener prioridad sobre el presupuesto por defecto correspondiente. El vencimiento del presupuesto SHALL considerarse un fallo **antes del primer byte**, elegible para failover.

**Scenarios:**

#### Scenario: No-stream sin `timeout_ms` responde desde el fallback
- **GIVEN** una ruta cuyo primario no declara `timeout_ms` y acepta la conexión pero nunca responde
- **AND** un fallback que responde con normalidad
- **WHEN** llega una petición no-stream
- **THEN** al vencer `DEFAULT_REQUEST_TIMEOUT` el primario se considera fallido
- **AND** la respuesta la sirve el fallback
- **AND** `x-gateway-backend` identifica al fallback

#### Scenario: No-stream sin `timeout_ms` y sin fallback disponible
- **GIVEN** una ruta con un único backend sin `timeout_ms` que nunca responde
- **WHEN** llega una petición no-stream
- **THEN** al vencer `DEFAULT_REQUEST_TIMEOUT` el gateway responde `502` con error estilo OpenAI
- **AND** NO deja la petición colgada indefinidamente

#### Scenario: `timeout_ms` explícito tiene prioridad sobre el default
- **GIVEN** un backend que declara `timeout_ms` con un valor concreto
- **WHEN** llega una petición no-stream
- **THEN** se respeta ese `timeout_ms` y NO se aplica `DEFAULT_REQUEST_TIMEOUT`

#### Scenario: Stream sin `timeout_ms` acota solo el primer byte
- **GIVEN** un backend sin `timeout_ms` que tarda más que `DEFAULT_FIRST_BYTE_TIMEOUT` en emitir el primer byte
- **WHEN** llega una petición con `stream: true`
- **THEN** el gateway lo considera fallido antes del primer byte y prueba el siguiente backend de la cadena

### Requirement: Tests de integración deterministas

Los tests de integración SHALL simular un backend caído sin liberar el puerto efímero reservado, de forma que ningún otro test pueda enlazarlo y alterar el escenario.

El helper compartido `tests/common/mod.rs` SHALL exponer `pub async fn dead_backend() -> String`, que devuelve una `base_url` cuyo listener permanece enlazado y cierra cada conexión aceptada sin responder.

**Scenarios:**

#### Scenario: Puerto del backend caído no reutilizable
- **GIVEN** el `base_url` devuelto por `dead_backend()`
- **WHEN** otro componente intenta `TcpListener::bind` sobre esa misma dirección
- **THEN** el bind falla porque el puerto sigue ocupado

#### Scenario: Failover ante backend caído
- **GIVEN** una ruta con primario `dead_backend()` y fallback OK
- **WHEN** llega `POST /v1/chat/completions`
- **THEN** responde `200` con `x-gateway-backend` del fallback
- **AND** el test es estable en ejecuciones repetidas y en paralelo

#### Scenario: Sin duplicación del helper
- **GIVEN** los ficheros `tests/failover.rs`, `tests/stream.rs`, `tests/integration.rs` y `tests/secrets.rs`
- **WHEN** se compilan los tests
- **THEN** todos usan `common::dead_backend` y no queda ninguna copia local

### Requirement: Endpoint de métricas Prometheus

El gateway SHALL exponer `GET /metrics` devolviendo `200` con `content-type: text/plain; version=0.0.4; charset=utf-8` y el cuerpo en formato de exposición de Prometheus (`# HELP`, `# TYPE` y líneas `nombre{etiquetas} valor`).

El endpoint SHALL ser de solo lectura y SHALL NOT requerir autenticación.

El gateway SHALL servir este endpoint desde el mismo registro OTel que alimenta la exportación OTLP, de modo que exista una única fuente de verdad. El gateway SHALL conservar los nombres de serie `llm_gateway_*` como contrato observable.

**Scenarios:**

#### Scenario: Scrape vacío
- **GIVEN** un gateway recién arrancado sin peticiones
- **WHEN** se hace `GET /metrics`
- **THEN** responde `200` con `text/plain; version=0.0.4`
- **AND** el cuerpo contiene `# TYPE llm_gateway_requests_total counter`

#### Scenario: Etiquetas escapadas
- **GIVEN** una ruta cuyo nombre contiene `"` o `\`
- **WHEN** se renderizan las métricas
- **THEN** el valor de la etiqueta se escapa con `\"` y `\\`

#### Scenario: Mismo registro para scrape y export
- **GIVEN** una petición registrada
- **WHEN** se consulta `GET /metrics` y, a la vez, se exporta por OTLP
- **THEN** el valor de la serie coincide en ambos

#### Scenario: El endpoint sigue disponible sin observabilidad
- **GIVEN** un fichero de configuración sin el bloque `observability`
- **WHEN** se hace `GET /metrics`
- **THEN** responde `200` con el formato y los nombres `llm_gateway_*` de hoy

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

### Requirement: Logs estructurados correlacionados

Cada petición a `/v1/chat/completions` SHALL abrir un span `request` con los campos `request_id`, `route` y `streaming`, y SHALL emitir al terminar un evento con `outcome`, `attempts` y `latency_ms`.

Cada intento contra un backend SHALL emitir un evento con `backend`, `result` y `latency_ms`; los fallos SHALL ser `warn` y los éxitos `debug`.

El gateway SHALL NOT registrar el valor de ninguna API key.

**Scenarios:**

#### Scenario: Correlación por request_id
- **GIVEN** una petición con `x-request-id: abc123`
- **WHEN** se atiende
- **THEN** todos los eventos de esa petición llevan `request_id="abc123"`

#### Scenario: Formato JSON
- **GIVEN** `GATEWAY_LOG_FORMAT=json`
- **WHEN** arranca el gateway
- **THEN** los logs se emiten como objetos JSON de una línea

### Requirement: Cabecera `x-request-id`

El gateway SHALL devolver `x-request-id` en todas las respuestas de `/v1/chat/completions`.

Si la petición trae `x-request-id` con un valor ASCII visible de 1 a 128 bytes, SHALL reutilizarlo; en caso contrario SHALL generar uno con el formato `req-<pid>-<contador>`.

**Scenarios:**

#### Scenario: Reutiliza el identificador del cliente
- **GIVEN** una petición con `x-request-id: cliente-42`
- **WHEN** se atiende
- **THEN** la respuesta trae `x-request-id: cliente-42`

#### Scenario: Genera uno si falta
- **GIVEN** una petición sin `x-request-id`
- **WHEN** se atiende
- **THEN** la respuesta trae un `x-request-id` con prefijo `req-`

#### Scenario: Valor inválido
- **GIVEN** una petición con `x-request-id` de 200 bytes
- **WHEN** se atiende
- **THEN** la respuesta trae un identificador generado, no el del cliente

### Requirement: Keep-alive de backends (warmup)

El gateway SHALL permitir declarar, por backend, un bloque opcional `warmup` con `interval_ms` y un `timeout_ms` opcional. Cuando esté presente, el gateway SHALL enviar una petición mínima OpenAI-compatible a `POST <base_url>/chat/completions` de forma inmediata al arrancar y SHALL repetirla cada `interval_ms` milisegundos, para mantener el modelo residente en el backend. Si `warmup` está ausente, el gateway SHALL NOT enviar peticiones de warmup para ese backend. Cada warmup SHALL acotarse con el `timeout_ms` del backend o, si se omite, con un valor por defecto de 30 s. Tras un warmup que dure más que `interval_ms`, el gateway SHALL NOT disparar los ticks acumulados en ráfaga: SHALL reanudar la cadencia desde el instante de finalización del warmup.

**Scenarios:**

#### Scenario: Warmup deshabilitado no envía peticiones
- **GIVEN** un backend sin bloque `warmup`
- **WHEN** el gateway arranca y transcurre al menos un intervalo de observación
- **THEN** el backend NO recibe ninguna petición de warmup

#### Scenario: Warmup habilitado carga el modelo al arrancar
- **GIVEN** un backend con `warmup.interval_ms = 240000`
- **WHEN** el gateway arranca
- **THEN** el backend recibe de inmediato un `POST /v1/chat/completions` con su `model` real, un único mensaje `user` y `max_tokens: 1`
- **AND** el cuerpo NO incluye `stream: true`

#### Scenario: Heartbeat periódico
- **GIVEN** un backend con `warmup.interval_ms = 50`
- **WHEN** transcurren ~200 ms desde el arranque
- **THEN** el backend ha recibido al menos dos peticiones de warmup

#### Scenario: Un warmup fallido no interrumpe el keep-alive
- **GIVEN** un backend con `warmup` cuyo backend está caído
- **WHEN** el warmup falla
- **THEN** el gateway lo registra como `failure` y sigue repitiendo en el siguiente tick
- **AND** las peticiones normales de otros backends no se ven afectadas

#### Scenario: Sin ráfaga tras un warmup lento
- **GIVEN** un backend con `warmup.interval_ms = 5000` cuyo warmup tarda más de 5 s (p. ej. cold load o timeout)
- **WHEN** el warmup por fin termina
- **THEN** el gateway NO dispara de inmediato una ráfaga de warmups por los ticks acumulados
- **AND** el siguiente warmup se ejecuta ~`interval_ms` después de terminar el anterior

#### Scenario: Timeout de warmup configurable
- **GIVEN** un backend con `warmup.interval_ms = 60000` y `warmup.timeout_ms = 300000`
- **WHEN** el cold load del modelo tarda entre 30 s y 300 s
- **THEN** el warmup de arranque espera hasta 300 s y se registra como `success`
- **AND** sin `timeout_ms`, ese mismo backend se acotaría al default de 30 s

### Requirement: Validación de la configuración de warmup

El gateway SHALL rechazar, al cargar la configuración, un bloque `warmup` cuyo `interval_ms` sea `0` o cuyo `timeout_ms`, si está presente, sea `0`, con un error que nombre la ruta y el backend afectados.

**Scenarios:**

#### Scenario: interval_ms cero
- **GIVEN** un `gateway.yaml` con un backend cuyo `warmup.interval_ms` es `0`
- **WHEN** se carga la config
- **THEN** el proceso falla con un error de configuración que identifica la ruta y el backend

#### Scenario: timeout_ms cero
- **GIVEN** un `gateway.yaml` con un backend cuyo `warmup.timeout_ms` es `0`
- **WHEN** se carga la config
- **THEN** el proceso falla con un error de configuración que identifica la ruta y el backend

#### Scenario: interval_ms válido
- **GIVEN** un `gateway.yaml` con `warmup.interval_ms = 240000`
- **WHEN** se carga la config
- **THEN** la config es válida y ese backend conserva su `warmup`

#### Scenario: timeout_ms válido y opcional
- **GIVEN** un `gateway.yaml` con dos backends: uno con `warmup.timeout_ms = 300000` y otro sin `timeout_ms`
- **WHEN** se carga la config
- **THEN** la config es válida; el primero conserva su `timeout_ms` y el segundo lo tiene a `None`

### Requirement: Métricas de warmup

El gateway SHALL exponer, para cada backend con `warmup` habilitado, un gauge `llm_gateway_backend_warm{route,backend}` que valga `1` si el último warmup respondió `2xx` y `0` en caso contrario, y un counter `llm_gateway_warmup_total{route,backend,result}` con `result` en `success` o `failure`. Para backends sin `warmup`, el gateway SHALL NOT emitir estas series.

**Scenarios:**

#### Scenario: Warmup con éxito
- **GIVEN** un backend con `warmup` que responde `200`
- **WHEN** se ejecuta un warmup
- **THEN** `llm_gateway_backend_warm{route="mech-writer",backend="<id>"}` vale `1`
- **AND** `llm_gateway_warmup_total{route="mech-writer",backend="<id>",result="success"}` vale `1`

#### Scenario: Warmup fallido
- **GIVEN** un backend con `warmup` caído
- **WHEN** se ejecuta un warmup
- **THEN** `llm_gateway_backend_warm{route="mech-writer",backend="<id>"}` vale `0`
- **AND** `llm_gateway_warmup_total{route="mech-writer",backend="<id>",result="failure"}` vale `1`

#### Scenario: Backend sin warmup no expone series
- **GIVEN** un backend sin `warmup`
- **WHEN** se hace `GET /metrics`
- **THEN** no aparece ninguna serie `llm_gateway_backend_warm` ni `llm_gateway_warmup_total` para ese backend

### Requirement: Autenticación del warmup

El warmup SHALL resolver la API key del backend por el mismo camino que el tráfico normal (`api_key_env`); el valor de la clave SHALL NOT aparecer en los logs. La resolución SHALL realizarse **una vez** al iniciar la tarea de keep-alive del backend, no en cada tick. Si la variable de entorno no está definida, el warmup SHALL registrarse como fallido y SHALL emitir **como máximo un** aviso `warn` por backend (no uno por tick), sin emitir ninguna petición HTTP.

**Scenarios:**

#### Scenario: Cabecera de autorización presente
- **GIVEN** un backend con `warmup` y `api_key_env` resuelto
- **WHEN** se ejecuta un warmup
- **THEN** el backend recibe `Authorization: Bearer <valor>`

#### Scenario: Variable de entorno ausente
- **GIVEN** un backend con `warmup` y `api_key_env` apuntando a una variable no definida
- **WHEN** se ejecuta un warmup
- **THEN** el warmup se registra como `failure` y NO se emite ninguna petición HTTP

#### Scenario: Aviso único por backend
- **GIVEN** un backend con `warmup` y `api_key_env` sin resolver
- **WHEN** transcurren varios ticks de keep-alive
- **THEN** el aviso `warn` de clave no resuelta se emite una sola vez para ese backend
- **AND** los ticks posteriores no repiten el `warn`

### Requirement: Diagnóstico de fallos de warmup

Cuando un warmup falla por un error de transporte (conexión rechazada, timeout de la petición o error de red), el gateway SHALL registrar la causa subyacente en el log de nivel `warn`, incluyendo el backend afectado, y SHALL NOT descartar el mensaje de error.

**Scenarios:**

#### Scenario: Fallo de transporte con causa
- **GIVEN** un backend con `warmup` que no acepta conexiones
- **WHEN** el warmup falla por error de transporte
- **THEN** el log incluye el backend afectado y la causa del error
- **AND** el resultado se registra como `failure`

#### Scenario: Timeout de la petición con causa
- **GIVEN** un backend con `warmup` que tarda más que el `timeout_ms` configurado
- **WHEN** la petición de warmup expira
- **THEN** el log identifica el backend y que el fallo se debió al timeout

### Requirement: Apagado ordenado de las tareas de warmup

El gateway SHALL conservar los handles de las tareas de keep-alive y, al recibir una señal de terminación (SIGINT o SIGTERM), SHALL abortarlas antes de finalizar el proceso, de modo que no queden tareas de fondo activas durante el cierre.

**Scenarios:**

#### Scenario: Abortar keep-alive al terminar
- **GIVEN** un gateway en ejecución con al menos un backend con `warmup`
- **WHEN** el proceso recibe SIGINT o SIGTERM
- **THEN** el gateway aborta las tareas de keep-alive y finaliza de forma ordenada

#### Scenario: Sin backends con warmup
- **GIVEN** un gateway sin ningún backend con `warmup`
- **WHEN** el proceso recibe SIGINT o SIGTERM
- **THEN** el gateway finaliza de forma ordenada sin tareas de keep-alive que abortar

### Requirement: Failover cuando la petición exige un tool call y la respuesta no lo trae

Cuando la petición incluya `tools` como lista no vacía y `tool_choice` exija una llamada a herramienta (`required`, `any` o un objeto que nombre una función), en modo **no-stream**, el gateway SHALL considerar intento fallido toda respuesta de éxito (`2xx`) cuyo cuerpo no contenga `tool_calls` en `choices[*].message`, y SHALL continuar con el siguiente backend de la cadena. Con `tool_choice` igual a `auto`, `none` o ausente, el gateway SHALL NOT aplicar esta condición. La condición SHALL NOT aplicarse en modo `stream: true`.

Si todos los backends de la cadena se agotan sin una respuesta con `tool_calls`, el gateway SHALL responder un error en formato OpenAI y SHALL NOT devolver la respuesta sin `tool_calls`.

**Scenarios:**

#### Scenario: Primario ignora las tools → failover
- **GIVEN** una ruta con primario y fallback, y una petición con `tools` y `tool_choice: "required"`
- **WHEN** el primario responde `200` sin `tool_calls` y el fallback responde `200` con `tool_calls`
- **THEN** el gateway devuelve la respuesta del fallback
- **AND** `x-gateway-backend` identifica el fallback

#### Scenario: tool_choice auto no dispara failover
- **GIVEN** una petición con `tools` y `tool_choice: "auto"`
- **WHEN** el primario responde `200` sin `tool_calls`
- **THEN** la respuesta del primario se devuelve tal cual
- **AND** NO se contacta el fallback

#### Scenario: tool_choice ausente no dispara failover
- **GIVEN** una petición con `tools` pero sin `tool_choice`
- **WHEN** el primario responde `200` sin `tool_calls`
- **THEN** la respuesta se devuelve y NO se contacta el fallback

#### Scenario: Función concreta exigida
- **GIVEN** una petición con `tool_choice` como objeto que nombra una función
- **WHEN** el primario responde `200` sin `tool_calls`
- **THEN** el gateway hace failover al siguiente backend

#### Scenario: Primario responde con tool_calls → sin failover
- **GIVEN** una petición con `tools` y `tool_choice: "required"`
- **WHEN** el primario responde `200` con `tool_calls`
- **THEN** la respuesta del primario se devuelve tal cual
- **AND** NO se contacta el fallback

#### Scenario: Todos sin tool call
- **GIVEN** todos los backends responden `200` sin `tool_calls`
- **WHEN** se agota la cadena
- **THEN** el gateway responde error estilo OpenAI con código `no_tool_call`
- **AND** NO devuelve ninguna respuesta sin `tool_calls`

#### Scenario: Streaming no aplica la condición
- **GIVEN** `stream: true` con `tools` y `tool_choice: "required"`
- **WHEN** el primario abre el stream
- **THEN** el gateway lo reenvía sin inspeccionar `tool_calls`
- **AND** NO hace failover por esta condición

### Requirement: Configuración de exportación OTLP

El gateway SHALL aceptar un bloque opcional `observability.otlp` en el fichero de configuración. Si el bloque está ausente, el gateway SHALL NOT inicializar ningún exportador y SHALL mantener el comportamiento actual. La validación SHALL rechazar: `endpoint` vacío o en blanco, `organization` vacío o en blanco, `interval_ms` o `timeout_ms` presentes e iguales a 0, `signals` con todas las señales a `false`, y un `token_env` definido cuya variable de entorno no exista.

**Scenarios:**

#### Scenario: Ausencia del bloque no cambia nada
- **GIVEN** un fichero de configuración sin el bloque `observability`
- **WHEN** el gateway arranca
- **THEN** no se inicializa ningún exportador OTLP
- **AND** `GET /metrics` sigue operativo con el contrato actual

#### Scenario: Endpoint vacío se rechaza
- **GIVEN** un bloque `observability.otlp` con `endpoint: ""`
- **WHEN** se carga la configuración
- **THEN** la carga falla con un error de configuración

#### Scenario: Intervalo cero se rechaza
- **GIVEN** un bloque `observability.otlp` con `interval_ms: 0`
- **WHEN** se carga la configuración
- **THEN** la carga falla con un error de configuración

#### Scenario: Token de ingesta inexistente se rechaza
- **GIVEN** un bloque `observability.otlp` con `token_env: OPENOBSERVE_TOKEN` y sin esa variable en el entorno
- **WHEN** el gateway arranca
- **THEN** el arranque falla con un error de configuración

### Requirement: Exportación de métricas por OTLP

Cuando `signals.metrics` sea `true`, el gateway SHALL exportar sus métricas por OTLP a `{endpoint}/api/{organization}/v1/metrics` cada `interval_ms` (por defecto 15000 ms). La exportación SHALL conservar los nombres y la semántica de las series actuales (`llm_gateway_*`): counters acumulativos, un gauge y los histogramas de latencia. Cuando `signals.metrics` sea `false`, el gateway SHALL NOT exportar métricas.

**Scenarios:**

#### Scenario: Métricas llegan al receptor OTLP
- **GIVEN** `signals.metrics = true` y un receptor OTLP de prueba
- **WHEN** se registran peticiones y transcurre un intervalo de exportación
- **THEN** el receptor recibe data points cuyos nombres y valores coinciden con las series registradas

#### Scenario: Métricas desactivadas no exportan
- **GIVEN** `signals.metrics = false`
- **WHEN** se registran peticiones y transcurre un intervalo de exportación
- **THEN** el receptor no recibe ninguna exportación de métricas

### Requirement: Exportación de logs por OTLP

Cuando `signals.logs` sea `true`, el gateway SHALL exportar sus eventos `tracing` por OTLP a `{endpoint}/api/{organization}/v1/logs`, conservando los campos estructurados actuales (`request_id`, `route`, `streaming`, `outcome`, `attempts`, `latency_ms`, etc.). Cuando `signals.logs` sea `false`, el gateway SHALL mantener únicamente la salida local de logs.

**Scenarios:**

#### Scenario: Un evento de petición se exporta como log OTLP
- **GIVEN** `signals.logs = true` y un receptor OTLP de prueba
- **WHEN** se atiende una petición
- **THEN** el receptor recibe un log con los campos `request_id`, `route` y `latency_ms`

### Requirement: Exportación de trazas por OTLP y propagación de contexto

Cuando `signals.traces` sea `true`, el gateway SHALL crear un span por petición entrante y spans de cliente hacia los backends, y SHALL exportarlos por OTLP a `{endpoint}/api/{organization}/v1/traces`. El gateway SHALL propagar el contexto de traza mediante el estándar W3C Trace Context: SHALL extraer `traceparent` de la petición entrante y SHALL inyectarlo en las peticiones a los backends.

**Scenarios:**

#### Scenario: traceparent se propaga al backend
- **GIVEN** `signals.traces = true` y una petición con cabecera `traceparent`
- **WHEN** el gateway reenvía al backend
- **THEN** la petición al backend incluye un `traceparent` con el mismo `trace-id`

#### Scenario: Spans de servidor y cliente se exportan
- **GIVEN** `signals.traces = true`
- **WHEN** se atiende una petición con failover
- **THEN** el receptor recibe un span de servidor y un span por intento contra backend

### Requirement: Credenciales de ingesta por entorno

El gateway SHALL enviar la cabecera `Authorization: Basic <token>` en las exportaciones OTLP cuando `token_env` esté definido, con el valor leído de esa variable de entorno. El gateway SHALL NOT admitir credenciales embebidas en el fichero de configuración.

**Scenarios:**

#### Scenario: Cabecera Authorization presente
- **GIVEN** `token_env` definido y la variable con valor `abc123`
- **WHEN** el gateway exporta a OpenObserve
- **THEN** la petición incluye `Authorization: Basic abc123`

### Requirement: Apagado ordenado con flush

Ante SIGINT o SIGTERM, el gateway SHALL forzar el flush y el shutdown de los providers OTLP antes de terminar, de forma que las señales pendientes no se pierdan.

**Scenarios:**

#### Scenario: Flush en el cierre
- **GIVEN** telemetría OTLP activa con datos pendientes
- **WHEN** el gateway recibe SIGTERM
- **THEN** realiza el flush de los providers antes de finalizar el proceso

### Requirement: Descubrimiento del catálogo free de OpenRouter

El gateway SHALL obtener el catálogo de modelos desde `GET {base_url}/models` sin autenticación, SHALL filtrar a modelos gratuitos (identificador con sufijo `:free` o con `pricing.prompt` y `pricing.completion` iguales a `0`) que además expongan tool-calling (`supported_parameters` contiene `tools` y `tool_choice`), y SHALL almacenarlo en una caché con TTL por `base_url`. El TTL de cada `base_url` SHALL ser el `refresh_interval_ms` común de todos los backends dinámicos que la comparten; si dos backends dinámicos declaran TTLs distintos para la misma `base_url`, la validación de configuración SHALL fallar con un error que nombre la `base_url` y las rutas implicadas. Si un backend dinámico no declara `discovery`, SHALL usar el TTL por defecto. Un catálogo vacío `{"data": []}` SHALL ser válido y producir cero modelos elegibles, sin error. El refresco SHALL ejecutarse en segundo plano con `stale-while-error`.

**Scenarios:**

#### Scenario: Descubrimiento inicial
- **GIVEN** un backend `openrouter_free` sin caché previa
- **WHEN** llega la primera petición
- **THEN** el gateway consulta `/models`, puebla la caché y resuelve la ruta con los modelos elegibles

#### Scenario: Exclusión de modelos de pago
- **GIVEN** un catálogo que contiene modelos con pricing no nulo
- **WHEN** se filtra
- **THEN** esos modelos no aparecen como elegibles

#### Scenario: Exclusión de modelos sin tool-calling
- **GIVEN** un modelo gratuito cuyo `supported_parameters` no contiene `tools` ni `tool_choice`
- **WHEN** se filtra
- **THEN** ese modelo no aparece como elegible

#### Scenario: Fallo de red con caché válida
- **GIVEN** una caché poblada y un fallo al refrescar
- **WHEN** se intenta el refresco
- **THEN** se conserva la última caché válida y las peticiones siguen resolviéndose

#### Scenario: TTL vencido en segundo plano
- **GIVEN** una caché cuyo TTL ha vencido
- **WHEN** llega una petición
- **THEN** el gateway responde con la caché existente y dispara el refresco en segundo plano sin bloquear la petición

#### Scenario: Catálogo vacío
- **GIVEN** `GET /models` devuelve `{"data": []}`
- **WHEN** se consulta el catálogo
- **THEN** la caché queda vacía, no se produce error y la ruta dinámica no aporta candidatos

#### Scenario: TTL vencido combinado con fallo de red
- **GIVEN** una caché con TTL vencido y una petición de refresco que falla
- **WHEN** se solicita la expansión de la ruta dinámica
- **THEN** se usan los modelos de la caché previa si existe, o cero candidatos si nunca hubo catálogo, sin pánico ni error propagado

#### Scenario: TTL incoherente por `base_url`
- **GIVEN** dos backends dinámicos con la misma `base_url` y `refresh_interval_ms` distintos
- **WHEN** se valida la config
- **THEN** error de configuración que indica la `base_url` y las rutas afectadas

#### Scenario: TTL coherente por `base_url`
- **GIVEN** dos backends dinámicos con la misma `base_url` y el mismo `refresh_interval_ms`
- **WHEN** se valida la config
- **THEN** la config se acepta y ambos comparten un único catálogo con ese TTL

### Requirement: Clasificación de modelos por perfil

El gateway SHALL clasificar cada modelo free elegible en los perfiles `architect`, `code` y `writer` mediante una heurística sobre `id`, `name`, `description` y `context_length`, SHALL ordenar cada perfil por tier, después por `context_length` descendente y, a igualdad, por `id` ascendente, y SHALL permitir reclasificaciones manuales por configuración (`exclude`/`include`). Un `include` que nombra un modelo no elegible (ausente del catálogo, filtrado por `min_context` o por `exclude`) SHALL ignorarse en la lista resultante y SHALL emitir un `tracing::warn!` que incluya el identificador del modelo, el perfil y la `base_url`. La clasificación no SHALL cambiar su salida por efecto del aviso.

**Scenarios:**

#### Scenario: `architect` prioriza razonamiento
- **GIVEN** un catálogo con un modelo de la familia de razonamiento (p. ej. `deepseek-r1`, `qwq`, `o3`, `reasoner`) y varios generales
- **WHEN** se clasifica el perfil `architect`
- **THEN** el modelo de razonamiento queda en el primer lugar

#### Scenario: `architect` cae a general grande
- **GIVEN** un catálogo sin modelos de razonamiento elegibles pero con un general grande (p. ej. `llama-3.3-70b`, `qwen-*72b`, `deepseek-v3`)
- **WHEN** se clasifica el perfil `architect`
- **THEN** el general grande queda como primer candidato

#### Scenario: `code` prioriza familias coder
- **GIVEN** un catálogo con un modelo de familia coder (p. ej. `coder`, `codestral`, `devstral`) y varios generales
- **WHEN** se clasifica el perfil `code`
- **THEN** el modelo coder queda en el primer lugar

#### Scenario: `writer` prioriza instruct general
- **GIVEN** un catálogo con modelos coder y generales
- **WHEN** se clasifica el perfil `writer`
- **THEN** los modelos generales instruct preceden a los exclusivamente coder

#### Scenario: Orden determinista
- **GIVEN** dos modelos elegibles con distinto `context_length`
- **WHEN** se clasifica un perfil
- **THEN** el de mayor `context_length` precede al de menor

#### Scenario: `min_context` descarta modelos pequeños
- **GIVEN** `discovery.min_context` configurado y un modelo elegible con `context_length` inferior
- **WHEN** se clasifica
- **THEN** ese modelo no aparece en ningún perfil

#### Scenario: Override manual
- **GIVEN** un override de configuración que excluye un modelo del perfil `code`
- **WHEN** se clasifica el perfil `code`
- **THEN** ese modelo no aparece en la lista resultante

#### Scenario: `include` antepone un modelo elegible
- **GIVEN** un `include` con un modelo presente y elegible
- **WHEN** se clasifica
- **THEN** ese modelo aparece el primero y no se duplica

#### Scenario: `include` no elegible avisa y se descarta
- **GIVEN** un `include` con un modelo ausente del catálogo o filtrado por `min_context`
- **WHEN** se clasifica
- **THEN** el modelo no aparece en la lista y se emite un warning con su identificador, el perfil y la `base_url`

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

### Requirement: Blacklist dinámica de modelos

El gateway SHALL marcar un modelo como no elegible durante `blacklist_cooldown_ms` cuando una petición dirigida a ese modelo devuelva `429`, un código `5xx`, un `403` o un `404` en un backend del tier free (`openrouter_free`) o un encabezado `Retry-After`, y SHALL compartir esa blacklist entre todas las rutas.

**Scenarios:**

#### Scenario: 429 marca el modelo
- **GIVEN** una petición a un modelo que responde `429`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`

#### Scenario: 5xx marca el modelo
- **GIVEN** una petición a un modelo que responde `503`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist

#### Scenario: 403 de un modelo free marca el modelo
- **GIVEN** una petición a un modelo `openrouter_free` que responde `403`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`
- **AND** una petición posterior no vuelve a intentarlo

#### Scenario: 404 de un modelo free marca el modelo
- **GIVEN** una petición a un modelo `openrouter_free` que responde `404`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`
- **AND** una petición posterior no vuelve a intentarlo

#### Scenario: Retry-After respetado
- **GIVEN** una respuesta con encabezado `Retry-After`
- **WHEN** se calcula el cooldown
- **THEN** el modelo queda en blacklist al menos durante el tiempo indicado

#### Scenario: Expiración del cooldown
- **GIVEN** un modelo en blacklist cuyo cooldown ha vencido
- **WHEN** se expande un backend dinámico
- **THEN** ese modelo vuelve a ser elegible

#### Scenario: Blacklist compartida
- **GIVEN** un modelo marcado en blacklist por una ruta
- **WHEN** otra ruta intenta usar el mismo modelo
- **THEN** el modelo sigue excluido

### Requirement: Fallback y agotamiento de ruta

El gateway SHALL continuar al siguiente backend de la ruta cuando un backend dinámico no aporte candidatos o todos sus modelos fallen, SHALL usar los backends de pago declarados como respaldo y, si se agota la ruta completa, SHALL responder con un error `AllBackendsFailed`.

**Scenarios:**

#### Scenario: Free agotados, fallback de pago
- **GIVEN** una ruta con un backend dinámico y un backend de pago posterior, y todos los modelos free en blacklist o fallando
- **WHEN** se procesa la petición
- **THEN** la petición se sirve con el backend de pago

#### Scenario: Ruta sin backends utilizables
- **GIVEN** una ruta cuyos backends dinámicos no aportan candidatos y sin backends estáticos disponibles
- **WHEN** se procesa la petición
- **THEN** el gateway responde `AllBackendsFailed`

#### Scenario: Failover antes del primer token
- **GIVEN** un modelo free que falla antes de emitir el primer token
- **WHEN** se procesa la petición
- **THEN** el gateway prueba el siguiente candidato de la ruta sin haber enviado nada al cliente

### Requirement: Métricas de descubrimiento

El gateway SHALL exponer métricas con el prefijo `llm_gateway_discovery_` que incluyan, al menos, el número de modelos del catálogo, el número de modelos free elegibles, el número de elegibles por perfil, el resultado de los refrescos y el tamaño de la blacklist, integradas en la exportación OTLP/Prometheus existente. El gauge `llm_gateway_discovery_blacklist` SHALL reflejar el número de modelos en blacklist tras purgar los cooldowns vencidos en cada acceso, y su escritura SHALL omitirse cuando el tamaño no ha cambiado desde la última escritura, sin alterar el valor observable.

**Scenarios:**

#### Scenario: Métricas tras descubrimiento
- **GIVEN** un descubrimiento completado
- **WHEN** se consultan las métricas
- **THEN** aparecen el total de modelos y los elegibles por perfil

#### Scenario: Fallo de refresco
- **GIVEN** un refresco fallido
- **WHEN** se consultan las métricas
- **THEN** el contador de fallos de refresco aumenta

#### Scenario: Tamaño de blacklist
- **GIVEN** uno o más modelos en blacklist
- **WHEN** se consultan las métricas
- **THEN** el tamaño de la blacklist refleja el número de modelos excluidos

#### Scenario: Gauge refleja una marca
- **GIVEN** una blacklist vacía
- **WHEN** se marca un modelo
- **THEN** el gauge vale 1

#### Scenario: Gauge vuelve a cero al expirar
- **GIVEN** un modelo marcado con cooldown corto
- **WHEN** vence el cooldown y se consulta la blacklist
- **THEN** el gauge vale 0

#### Scenario: Escritura solo ante cambios
- **GIVEN** una blacklist con un modelo marcado
- **WHEN** se realizan accesos sucesivos sin cambios de tamaño
- **THEN** el gauge conserva el mismo valor y no se reescribe en cada acceso

### Requirement: Gate de cuota diaria free de OpenRouter

El gateway SHALL dejar de proponer modelos de un backend dinámico `openrouter_free` mientras la cuota diaria de modelos free de la cuenta esté agotada. El gateway SHALL abrir un gate global *free tier agotado hasta T* cuando (a) una respuesta `429` de OpenRouter indique agotamiento de la cuota **diaria** (mediante `error.metadata.limit_source` igual a `openrouter_free_tier_daily`, o mediante `X-RateLimit-Remaining` igual a `0` junto con un `X-RateLimit-Reset` a más de cinco minutos vista), o (b) el sondeo de cuota observe `free_model_daily_requests.remaining` igual a `0`. El gate SHALL ser global (compartido entre rutas y `base_url`) y SHALL NOT afectar a los backends `static`.

El deadline T SHALL ser el `X-RateLimit-Reset` indicado (epoch en milisegundos) o, en su defecto, el siguiente `00:00 UTC`, acotado a un máximo de 24 h. Mientras el gate esté abierto, un backend `openrouter_free` SHALL expandirse a **cero** candidatos y la ruta SHALL continuar con el siguiente backend (típicamente el de pago). Al vencer T, los modelos free SHALL volver a ser elegibles sin intervención.

Un `429` que **no** indique cuota diaria agotada (p. ej. `openrouter_free_tier_per_minute` o `upstream_provider_shared_pool`) SHALL NOT abrir el gate y SHALL seguir el tratamiento de blacklist por modelo existente.

**Scenarios:**

#### Scenario: 429 de cuota diaria abre el gate
- **GIVEN** un backend `openrouter_free` cuya petición devuelve `429` con `limit_source: openrouter_free_tier_daily` y `X-RateLimit-Reset` a 6 h
- **WHEN** se procesa la respuesta
- **THEN** el gate queda abierto hasta ese reset
- **AND** las peticiones siguientes a cualquier ruta dinámica no proponen modelos free y usan el backend de pago

#### Scenario: Sondeo proactivo abre el gate sin 429
- **GIVEN** el sondeo de cuota habilitado y `GET /api/v1/key` con `free_model_daily_requests.remaining = 0`
- **WHEN** se ejecuta el sondeo
- **THEN** el gate se abre hasta el siguiente `00:00 UTC`
- **AND** no se emite ningún intento free posterior

#### Scenario: Gate abierto no propone candidatos free
- **GIVEN** el gate abierto
- **WHEN** se expande un backend dinámico en cualquier ruta
- **THEN** aporta cero candidatos
- **AND** la ruta continúa con el backend de pago declarado

#### Scenario: 429 de minuto no abre el gate
- **GIVEN** un `429` con `limit_source: openrouter_free_tier_per_minute`
- **WHEN** se procesa
- **THEN** el gate permanece cerrado
- **AND** el modelo se blacklistea según la regla por modelo existente

#### Scenario: 429 de proveedor no abre el gate
- **GIVEN** un `429` con `error.metadata.provider_code` presente (límite del proveedor)
- **WHEN** se procesa
- **THEN** el gate permanece cerrado y el modelo sigue el tratamiento de blacklist por modelo

#### Scenario: Expiración del gate reactiva el free
- **GIVEN** el gate abierto hasta T
- **WHEN** transcurre T
- **THEN** los modelos free vuelven a proponerse con normalidad

#### Scenario: Gate sin cabeceras cae a 00:00 UTC
- **GIVEN** un `429` de cuota diaria sin `X-RateLimit-Reset` pero con `limit_source: openrouter_free_tier_daily`
- **WHEN** se abre el gate
- **THEN** T es el siguiente `00:00 UTC`

#### Scenario: Config desactiva el gate
- **GIVEN** `discovery.respect_daily_quota: false`
- **WHEN** llega un `429` de cuota diaria
- **THEN** el gate no se abre y se aplica solo la blacklist por modelo

### Requirement: Sondeo de la cuota free de OpenRouter

Cuando el sondeo esté habilitado, el gateway SHALL consultar `GET {base_url}/key` con la API key del backend dinámico, cada `quota_poll_interval_ms` (default 60000), y SHALL leer `free_model_daily_requests.remaining`. Una llamada por `base_url` SHALL compartirse entre todos los backends dinámicos que la usan. Un fallo del sondeo SHALL NOT alterar el estado del gate (stale-while-error: se conserva el último estado conocido) y SHALL registrarse como fallo de métrica. El sondeo SHALL NOT consumir cuota de modelos free.

**Scenarios:**

#### Scenario: Sondeo periódico
- **GIVEN** `quota_poll_interval_ms = 50` y `remaining > 0`
- **WHEN** transcurren ~200 ms
- **THEN** el gateway ha consultado `/key` al menos dos veces y el gate sigue cerrado

#### Scenario: Fallo de sondeo conserva el estado
- **GIVEN** el gate cerrado y un sondeo que falla por red
- **WHEN** se procesa el fallo
- **THEN** el gate permanece cerrado y no se emite error al cliente

#### Scenario: Una llamada por base_url
- **GIVEN** tres backends dinámicos con la misma `base_url` y el sondeo habilitado
- **WHEN** se ejecuta un ciclo de sondeo
- **THEN** solo se realiza una consulta a `/key` para esa `base_url`

### Requirement: Métricas de la cuota free

El gateway SHALL exponer un gauge `llm_gateway_free_quota_remaining{base_url}` con el último `remaining` observado, y un counter `llm_gateway_free_quota_skips_total{route}` que cuente las veces que una ruta ha saltado el tier free por el gate abierto. Cuando el sondeo esté deshabilitado y no se haya observado cuota, el gateway SHALL NOT emitir el gauge.

**Scenarios:**

#### Scenario: Gauge refleja la cuota observada
- **GIVEN** un sondeo que devuelve `remaining = 250`
- **WHEN** se consulta `GET /metrics`
- **THEN** `llm_gateway_free_quota_remaining{base_url="https://openrouter.ai/api/v1"}` vale `250`

#### Scenario: Contador de saltos
- **GIVEN** el gate abierto
- **WHEN** una petición de la ruta `code` salta el tier free
- **THEN** `llm_gateway_free_quota_skips_total{route="code"}` incrementa en 1

#### Scenario: Sin sondeo no hay gauge
- **GIVEN** `respect_daily_quota: false` y sin observación de cuota
- **WHEN** se consulta `GET /metrics`
- **THEN** no aparece ninguna serie `llm_gateway_free_quota_remaining`

### Requirement: Backend de pago dinámico `openrouter_paid`

El gateway SHALL soportar un backend dinámico de pago declarado con `kind: openrouter_paid`, que reutiliza el catálogo descubierto por `GET {base_url}/models` (con su TTL y su caché compartida por `base_url`) para proponer modelos de pago.

Para ser elegible, un modelo SHALL: pasar el `quality_gate` del backend (ver el requisito «Gate de calidad data-driven del tier paid»); soportar tool-calling (declarar `tools` y `tool_choice` en `supported_parameters`); tener precio estrictamente positivo (`pricing.prompt > 0` o `pricing.completion > 0`), lo que SHALL excluir el tier free; tener `context_length >= min_context`; no ser un modelo `:batch`; y no estar descalificado por `discovery.overrides.exclude` de su perfil.

La condición de elegibilidad que exigía coincidir con `discovery.allow` SHALL eliminarse: el gate de calidad es el único criterio de curación del catálogo paid.

El gateway SHALL ordenar los elegibles por precio ascendente usando `blend = 0.75 · pricing.prompt + 0.25 · pricing.completion`, con desempate por `context_length` descendente y `id` ascendente. El primer candidato SHALL ser el modelo elegido y el resto SHALL ser el orden de failover. El backend `openrouter_paid` SHALL NOT aplicar rotación round-robin en ningún caso.

**Scenarios:**

#### Scenario: Orden por precio ascendente
- **GIVEN** dos modelos elegibles con `blend` 0.0484 y 0.0872
- **WHEN** se expande el backend de pago
- **THEN** el primero de la lista es el de `blend` 0.0484
- **AND** el segundo es el de `blend` 0.0872

#### Scenario: Excluye el tier free
- **GIVEN** un modelo que pasa el `quality_gate` pero tiene `pricing.prompt = 0` y `pricing.completion = 0`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Exige tool-calling y contexto mínimo
- **GIVEN** un modelo que pasa el `quality_gate` pero no declara `tools` o cuyo `context_length` es inferior a `min_context`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Sin coincidencias con la lista curada
- **GIVEN** que ni el `quality_gate` ni `bypass` dejan ningún candidato elegible en el catálogo (p. ej. ningún modelo paid declara tool-calling), agotada la escalera anti-desierto
- **WHEN** se expande el backend de pago
- **THEN** aporta cero candidatos
- **AND** la ruta continúa con el siguiente backend declarado (el `static` final si existe)

#### Scenario: Sin rotación entre expansiones
- **GIVEN** un backend de pago con varios modelos elegibles
- **WHEN** se expande dos veces seguidas
- **THEN** el primer candidato es el mismo en ambas expansiones

#### Scenario: Config con `allow` presente sigue cargando
- **GIVEN** una configuración con `discovery.allow` y patrones glob
- **WHEN** se carga la configuración
- **THEN** la carga NO falla por `allow`
- **AND** los patrones se ignoran (el backend aporta candidatos curados por el `quality_gate`)
- **AND** se registra un aviso de deprecación

### Requirement: Selección pegajosa del modelo de pago

El gateway SHALL mantener el modelo de pago elegido en cada `(route, backend)` y SHALL cambiarlo solo cuando concurra alguna de estas condiciones: (a) el modelo pegajoso deja de ser elegible o queda blacklisted, en cuyo caso SHALL pasar de inmediato al más barato disponible; o (b) ha transcurrido al menos `reselect_interval_ms` (default 14400000, 4 h) desde la elección **y** el modelo más barato disponible es al menos `min_price_delta` (default 0.20) más barato en términos relativos. El refresco del catálogo (`refresh_interval_ms`) SHALL NOT, por sí solo, cambiar el modelo elegido. El estado de selección SHALL NOT persistir entre reinicios: la primera elección tras arrancar SHALL ser el modelo más barato elegible.

**Scenarios:**

#### Scenario: Mantiene el modelo dentro de reselect_interval_ms
- **GIVEN** el modelo pegajoso `A` elegido hace 10 min y un candidato `B` más barato
- **WHEN** se expande el backend de pago
- **THEN** el primer candidato sigue siendo `A`

#### Scenario: Cambia tras reselect_interval_ms si hay mejora suficiente
- **GIVEN** el modelo pegajoso `A` elegido hace más de `reselect_interval_ms` y un candidato `B` un 30 % más barato (`min_price_delta` 0.20)
- **WHEN** se expande el backend de pago
- **THEN** el primer candidato pasa a ser `B`

#### Scenario: No cambia si la mejora es marginal
- **GIVEN** el modelo pegajoso `A` elegido hace más de `reselect_interval_ms` y un candidato `B` solo un 5 % más barato
- **WHEN** se expande el backend de pago
- **THEN** el primer candidato sigue siendo `A`

#### Scenario: Cambia de inmediato si el modelo falla o desaparece
- **GIVEN** el modelo pegajoso `A` y `A` pasa a no ser elegible (blacklisted o ausente del catálogo)
- **WHEN** se expande el backend de pago
- **THEN** el primer candidato es el más barato disponible

#### Scenario: Tras reinicio elige el más barato
- **GIVEN** un gateway recién arrancado sin estado de selección
- **WHEN** se expande el backend de pago por primera vez
- **THEN** el primer candidato es el más barato elegible de la lista curada

### Requirement: Ejemplo con respaldo de pago dinámico y red de seguridad estática

El fichero `gateway.yaml.example` SHALL declarar, en las rutas dinámicas (`architect`, `code`, `writer`), un backend `kind: openrouter_paid` con el `profile` correspondiente, y SHALL incluir una `discovery.allow` por defecto formada por patrones de modelos *flash* de frontera. El ejemplo SHALL conservar además un backend `static` final como último recurso. La documentación de rutas free SHALL reflejar este diseño y la lista de patrones.

**Scenarios:**

#### Scenario: El ejemplo usa el backend dinámico con static final
- **GIVEN** el fichero `gateway.yaml.example`
- **WHEN** se inspeccionan los backends de la ruta `code`
- **THEN** hay un backend `kind: openrouter_paid` con `profile: code`
- **AND** tras él hay un backend `kind: static` como último recurso
- **AND** `discovery.allow` contiene el patrón `z-ai/glm-5.*-flash`

### Requirement: El gate de cuota free DEBE usar tiempo de reloj real (SystemTime) para sobrevivir a suspend/resume
El gate de cuota free MUST almacenar y comparar deadlines usando `SystemTime` (reloj de pared) en lugar de `Instant` (monotónico), porque `Instant` no avanza durante suspend/resume del sistema.

#### Scenario: Gate se abre y cierra correctamente en tiempo real
**Given** el gate está cerrado
**When** se abre con deadline = ahora + 100ms (SystemTime)
**Then** `quota_gate_open()` devuelve `true`
**When** pasan 150ms en reloj real
**Then** `quota_gate_open()` devuelve `false`

#### Scenario: Gate sobrevive a suspend/resume simulado
**Given** el gate está abierto con deadline = ahora + 1 hora (SystemTime)
**When** el sistema "duerme" 2 horas (simulado avanzando `SystemTime` manualmente o mockeando)
**When** el sistema "despierta"
**Then** `quota_gate_open()` devuelve `false` (el deadline real ya pasó)

#### Scenario: Gate no se abre si reset_epoch_ms es pasado
**Given** `reset_epoch_ms` = epoch de hace 1 hora
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `None` (no abre gate por reset en el pasado)

#### Scenario: Gate respeta MAX_QUOTA_GATE (24h)
**Given** `reset_epoch_ms` = epoch de dentro de 30 horas
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** deadline devuelto = ahora + 24h (acotado por MAX_QUOTA_GATE)

#### Scenario: close_quota_gate cierra el gate inmediatamente
**Given** el gate está abierto
**When** se llama `close_quota_gate()`
**Then** `quota_gate_open()` devuelve `false`

### Requirement: `epoch_ms_to_instant` DEBE renombrarse a `epoch_ms_to_system_time` con retorno `Option<SystemTime>`
La función de conversión de epoch milliseconds MUST devolver `SystemTime` en lugar de `Instant`.

#### Scenario: Conversión de epoch ms a SystemTime
**Given** `epoch_ms` en el futuro
**When** se llama `epoch_ms_to_system_time(epoch_ms)`
**Then** devuelve `Some(SystemTime)` correspondiente
**Given** `epoch_ms` en el pasado
**When** se llama `epoch_ms_to_system_time(epoch_ms)`
**Then** devuelve `None`

### Requirement: `next_utc_midnight` DEBE renombrarse a `next_utc_midnight_system_time` con retorno `SystemTime`
La función que calcula la próxima medianoche UTC MUST devolver `SystemTime`.

#### Scenario: Próxima medianoche UTC como SystemTime
**When** se llama `next_utc_midnight_system_time()`
**Then** devuelve `SystemTime` > `SystemTime::now()`
**Then** el valor corresponde a 00:00 UTC del próximo día

### Requirement: `quota_deadline` DEBE devolver `Option<SystemTime>` en lugar de `Option<Instant>`
La función pública `quota_deadline` MUST cambiar su tipo de retorno para usar tiempo de reloj real.

#### Scenario: Deadline calculado con SystemTime
**Given** `reset_epoch_ms` válido en futuro
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `Some(SystemTime)` ≤ ahora + MAX_QUOTA_GATE
**Given** `reset_epoch_ms` en pasado
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `None`

### Requirement: `Registry::open_quota_gate` DEBE aceptar `SystemTime` en lugar de `Instant`
El método para abrir el gate de cuota MUST recibir `SystemTime`.

#### Scenario: Abrir gate con SystemTime
**Given** registry con `respect_daily_quota = true`
**When** se llama `open_quota_gate(deadline)` con `deadline = SystemTime::now() + 1h`
**Then** `quota_gate_open()` devuelve `true`

### Requirement: `Registry::quota_gate_open` DEBE comparar contra `SystemTime::now()`
La verificación de si el gate está abierto MUST usar tiempo de reloj real.

#### Scenario: Gate expira en tiempo real
**Given** gate abierto con deadline = ahora + 50ms
**When** pasan 100ms en reloj real
**Then** `quota_gate_open()` devuelve `false`

### Requirement: Tipo interno `free_quota_exhausted_until` DEBE cambiar a `RwLock<Option<SystemTime>>`
El campo que almacena el deadline del gate de cuota free MUST usar `SystemTime`.

#### Scenario: Almacenamiento de deadline en SystemTime
**Given** registry nuevo
**When** se inspecciona el tipo de `free_quota_exhausted_until`
**Then** es `RwLock<Option<SystemTime>>`

### Requirement: Referencia temporal única en el cálculo del deadline de cuota

El cálculo del deadline del gate de cuota free MUST usar una única lectura de reloj por invocación pública. Para ello:

- `next_utc_midnight_at(now: SystemTime) -> SystemTime` SHALL ser una función pura que derive el siguiente `00:00 UTC` a partir de `now`.
- `quota_deadline_at(now: SystemTime, reset_epoch_ms: Option<u64>) -> Option<SystemTime>` SHALL ser una función pura que valide `reset_epoch_ms`, aplique el fallback de medianoche y acote a `MAX_QUOTA_GATE`, todo con el mismo `now`.
- `epoch_ms_to_system_time_at(now: SystemTime, epoch_ms: u64) -> Option<SystemTime>` SHALL ser una función pura que devuelva `None` si el instante no es futuro respecto a `now`.
- `quota_deadline(...)` y `epoch_ms_to_system_time(...)` SHALL conservar sus firmas públicas y SHALL obtener `SystemTime::now()` exactamente una vez antes de delegar en el helper puro correspondiente.
- `next_utc_midnight_system_time()` SHALL eliminarse; `next_utc_midnight_at(now)` es la única fuente de la próxima medianoche UTC.
- El comportamiento del gate MUST NOT cambiar: reset en el pasado sigue devolviendo `None` y `MAX_QUOTA_GATE` (24 h) sigue acotando el resultado.

#### Scenario: Fallback de medianoche acotado a 24 horas
- **GIVEN** un instante de referencia `now` fijo
- **WHEN** se llama `next_utc_midnight_at(now)`
- **THEN** el resultado es estrictamente posterior a `now`
- **AND** la diferencia es menor o igual a 24 horas

#### Scenario: Reset futuro se respeta y se acota
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` a 2 horas de `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** el deadline devuelto es exactamente `now + 2h`

#### Scenario: Reset a más de 24 horas se acota a MAX_QUOTA_GATE
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` a 30 horas de `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** el deadline devuelto es `now + 24h`

#### Scenario: Reset en el pasado no abre el gate
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` 1 hora anterior a `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** devuelve `None`

#### Scenario: Ausencia de reset usa la medianoche UTC
- **GIVEN** un instante de referencia `now` fijo
- **WHEN** se llama `quota_deadline_at(now, None)`
- **THEN** devuelve `Some(next_utc_midnight_at(now))`

#### Scenario: Retirada de `next_utc_midnight_system_time`
- **GIVEN** el código de `src/discovery.rs`
- **WHEN** se busca `next_utc_midnight_system_time`
- **THEN** la función ya no existe
- **AND** `next_utc_midnight_at(now)` sigue siendo la fuente de la próxima medianoche UTC

### Requirement: La heurística de agotamiento diario documenta el efecto de un salto de reloj

`headers_show_daily_exhaustion` en `src/proxy.rs` MUST incluir un comentario que indique que `SystemTime` es reloj de pared y puede saltar (ajuste NTP o cambio manual), y que la heurística compara un instante absoluto contra el horizonte, no un intervalo, por lo que un salto no invalida la decisión más allá de ese umbral.

#### Scenario: Documentación presente en el código
- **GIVEN** la función `headers_show_daily_exhaustion`
- **WHEN** se revisa su documentación
- **THEN** el comentario menciona NTP y la razón por la que la comparación absoluta es segura

### Requirement: Heurística de agotamiento diario determinista mediante reloj inyectado

`headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` SHALL ser una función pura en `src/proxy.rs` que decida si las cabeceras indican agotamiento **diario** usando únicamente el instante `now` recibido. La función MUST devolver `true` solo cuando se cumplan ambas condiciones:

- `x-ratelimit-remaining` está presente, se puede interpretar como `f64` tras `trim()` y vale exactamente `0.0`.
- `reset_ms` está presente y representa un instante estrictamente futuro respecto a `now`, cuya distancia a `now` es estrictamente mayor que `QUOTA_RESET_HORIZON`.

En cualquier otro caso (cabecera ausente o no numérica, `remaining` distinto de cero, `reset_ms` ausente, `reset_ms` en el pasado o en el horizonte exacto) MUST devolver `false`.

`headers_show_daily_exhaustion(headers: &HeaderMap, reset_ms: Option<u64>) -> bool` SHALL conservar su firma pública y SHALL obtener `SystemTime::now()` exactamente una vez antes de delegar en `headers_show_daily_exhaustion_at`.

#### Scenario: `remaining` ausente
- **GIVEN** un `now` fijo y cabeceras sin `x-ratelimit-remaining`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset futuro lejano
- **THEN** devuelve `false`

#### Scenario: `remaining=0` sin `reset_ms`
- **GIVEN** un `now` fijo y cabeceras con `x-ratelimit-remaining: 0` pero `reset_ms = None`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, None)`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` en el pasado
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` anterior a `now`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` futuro dentro de `QUOTA_RESET_HORIZON`
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` posterior a `now` pero a menos de `QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` futuro más allá de `QUOTA_RESET_HORIZON`
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` posterior a `now` y a más de `QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `true`

#### Scenario: `reset_ms` exactamente en el horizonte
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` igual a `now + QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`, porque la comparación es estricta (`>`)

#### Scenario: `remaining=0.0` con espacios
- **GIVEN** un `now` fijo y la cabecera `x-ratelimit-remaining: " 0.0 "`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset a más de `QUOTA_RESET_HORIZON`
- **THEN** devuelve `true`

#### Scenario: `remaining` no numérico
- **GIVEN** un `now` fijo y la cabecera `x-ratelimit-remaining: "n/a"`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset a más de `QUOTA_RESET_HORIZON`
- **THEN** devuelve `false`

#### Scenario: El envoltorio público lee el reloj una sola vez y delega
- **GIVEN** unas cabeceras y un `reset_ms` dados
- **WHEN** se llama `headers_show_daily_exhaustion(headers, reset_ms)`
- **THEN** obtiene `SystemTime::now()` exactamente una vez
- **AND** el resultado coincide con `headers_show_daily_exhaustion_at(now, headers, reset_ms)` para ese `now`

### Requirement: Límite del cuerpo de la petición

El gateway SHALL aplicar un límite al tamaño del cuerpo de `POST /v1/chat/completions`, configurable mediante el bloque opcional de nivel raíz `limits`:

```yaml
limits:
  max_request_bytes: 33554432
```

- `GatewayConfig` SHALL incluir `pub limits: Limits`, deserializado con `#[serde(default)]`, de modo que un YAML sin bloque `limits` sea válido.
- `Limits` SHALL exponer `pub max_request_bytes: usize`, deserializado con `#[serde(default = "default_max_request_bytes")]`.
- [`DEFAULT_MAX_REQUEST_BYTES`] SHALL valer `33_554_432` (32 MiB) y ser el default documentado.
- Un `max_request_bytes: 0` explícito SHALL ser error de configuración; el mensaje SHALL nombrar `limits.max_request_bytes` y explicar que debe ser mayor que cero. El límite NO SHALL poder desactivarse.
- [`router`] SHALL aplicar `DefaultBodyLimit::max(state.config.limits.max_request_bytes)` a la ruta `/v1/chat/completions`, y SOLO a ella: `/v1/models`, `/healthz` y `/metrics` SHALL conservar el comportamiento previo.
- Cuando el cuerpo exceda el límite, el gateway SHALL responder `413 Payload Too Large` con el cuerpo de error OpenAI: `{"error": {"message": ..., "type": "invalid_request_error", "code": "payload_too_large"}}`. El mensaje SHALL incluir el límite configurado y la clave `limits.max_request_bytes`.
- El resto de rechazos del extractor JSON (JSON sintácticamente inválido, `content-type` ausente o incorrecto) SHALL seguir respondiendo `400` con `code: "invalid_request"` como hasta ahora.
- Al rechazar por tamaño, el gateway SHALL emitir un `tracing::warn!` que incluya el límite y el `content-length` recibido cuando la cabecera esté presente.
- Un cuerpo dentro del límite SHALL seguir el flujo normal (enrutado, failover, streaming) sin ningún cambio observable.

**Contracts:**

- `pub struct Limits { pub max_request_bytes: usize }` en `src/config.rs`.
- `pub const DEFAULT_MAX_REQUEST_BYTES: usize = 32 * 1024 * 1024;`
- `pub struct GatewayConfig { pub route: Vec<Route>, pub observability: Option<Observability>, pub limits: Limits }`
- `AppError::PayloadTooLarge { limit: usize }` en `src/error.rs`, con `#[error("request body exceeds the configured limit of {limit} bytes; raise limits.max_request_bytes")]`, mapeada a `StatusCode::PAYLOAD_TOO_LARGE`, `type: "invalid_request_error"`, `code: "payload_too_large"`.
- El handler `chat_completions` distingue `JsonRejection::BytesRejection(_)` (límite) del resto de variantes.

**Scenarios:**

#### Scenario: Sin bloque `limits` en el YAML
- **GIVEN** un `gateway.yaml` sin bloque `limits`
- **WHEN** se carga la config
- **THEN** `limits.max_request_bytes` vale `33554432` y el gateway arranca con normalidad

#### Scenario: Límite explícito
- **GIVEN** un `gateway.yaml` con `limits.max_request_bytes: 1048576`
- **WHEN** se carga la config
- **THEN** `limits.max_request_bytes` vale `1048576`

#### Scenario: Límite cero
- **GIVEN** un `gateway.yaml` con `limits.max_request_bytes: 0`
- **WHEN** se carga la config
- **THEN** el proceso aborta con un error que nombra `limits.max_request_bytes` y pide un valor mayor que cero

#### Scenario: Cuerpo por encima del límite
- **GIVEN** un gateway arrancado con `limits.max_request_bytes: 1048576`
- **WHEN** llega un `POST /v1/chat/completions` con un cuerpo de 2097152 bytes
- **THEN** la respuesta es `413` con `code: "payload_too_large"`
- **AND** el mensaje incluye `1048576` y `limits.max_request_bytes`
- **AND** se registra un `warn` con el límite y el `content-length`
- **AND** la petición no llega a ningún backend

#### Scenario: Cuerpo por debajo del límite
- **GIVEN** un gateway arrancado con `limits.max_request_bytes: 1048576`
- **WHEN** llega un `POST /v1/chat/completions` con un cuerpo de 1048576 bytes o menos
- **THEN** la petición se procesa con normalidad (200 del backend o el error de enrutado que corresponda), nunca `payload_too_large`

#### Scenario: Default de 32 MiB
- **GIVEN** un gateway sin bloque `limits`
- **WHEN** llega un `POST /v1/chat/completions` con un cuerpo de 4 MiB
- **THEN** la respuesta NO es `413 payload_too_large`; la petición se procesa con normalidad

#### Scenario: JSON inválido sigue siendo 400
- **GIVEN** un gateway con cualquier `limits.max_request_bytes`
- **WHEN** llega un `POST /v1/chat/completions` con un cuerpo pequeño pero JSON sintácticamente inválido
- **THEN** la respuesta es `400` con `code: "invalid_request"`

#### Scenario: Endpoints sin cuerpo
- **GIVEN** un gateway con `limits.max_request_bytes: 1024`
- **WHEN** se llama a `GET /v1/models`, `GET /healthz` o `GET /metrics`
- **THEN** responden con normalidad; el límite no les afecta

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

### Requirement: Acumulación diaria de gasto
El gateway SHALL acumular el `cost_usd` de cada petición atendida por proveedor
remoto en un acumulador diario. Las peticiones atendidas por inferencia local
SHALL NO contabilizarse. El acumulador SHALL reiniciarse a medianoche hora local.

#### Scenario: petición remota suma al acumulador
- Given watchdog activo con `daily_usd: 5.0`
- When se completa una petición remota con `cost_usd=0.0009`
- Then `gateway_budget_spent_usd` incrementa en 0.0009

#### Scenario: reset a medianoche
- Given acumulador con gasto del día anterior
- When el reloj cruza la medianoche local y llega una nueva petición
- Then el acumulador empieza desde 0

### Requirement: Configuración
El gateway SHALL aceptar la clave `budget` con `daily_usd` (f64 > 0),
`on_exceed` ∈ {log, notify, degrade} (default `log`) y `persist` (bool, default true).
Si `budget` no está presente, el watchdog SHALL estar desactivado.

#### Scenario: config ausente
- Given `gateway.yaml` sin clave `budget`
- When el gateway arranca
- Then no hay gauges de budget ni límites de comportamiento

### Requirement: Notificación de escritorio
Con `on_exceed: notify`, al superar el umbral el gateway SHALL emitir una
notificación de escritorio (notify-send vía D-Bus) con el gasto del día y el
umbral, **ademáis del WARN en el journal** (notify es aditivo, nunca sustituye
el log). Si D-Bus no está disponible (arranque headless/SSH), el WARN del
journal se emite igualmente y la ausencia de notificación no es error. La
notificación se envía una vez por cruce del umbral, no en bucle.

#### Scenario: umbral excedido con notify
- Given `daily_usd: 5.0` superado y `on_exceed: notify`
- When una petición remota hace que spent >= daily_usd
- Then se registra WARN en el journal y se emite una única notificación
  de escritorio con gasto y umbral

#### Scenario: gateway headless sin D-Bus
- Given `on_exceed: notify` y sin sesión D-Bus disponible
- When se supera el umbral
- Then el gateway registra WARN en el journal y sigue sirviendo sin error

### Requirement: Degradación opcional
Con `on_exceed: degrade`, al superar el umbral el gateway SHALL responder
HTTP 429 a las peticiones cuya resolución enrute a proveedor remoto, y SHALL
seguir atendiendo las que resuelvan a inferencia local.

#### Scenario: umbral excedido con degrade
- Given `daily_usd: 5.0` superado y `on_exceed: degrade`
- When llega una petición a una ruta cuyo primer backend es remoto
- Then el gateway responde 429 sin llamar al proveedor

#### Scenario: ruta local tras umbral
- Given umbral excedido y `on_exceed: degrade`
- When llega una petición que resuelve a backend local
- Then la petición se atiende con normalidad

### Requirement: Persistencia del acumulador
Con `persist: true`, el gateway SHALL escribir un snapshot `{date, spent_usd}`
tras cada actualización (write-through barato: fichero único atómico) y SHALL
recuperarlo al arrancar si la fecha coincide con hoy.

#### Scenario: restart a mitad de día
- Given gasto acumulado 3.2 USD hoy y persist activo
- When el gateway se reinicia
- Then `gateway_budget_spent_usd` vuelve a reportar 3.2

### Requirement: Métricas
El gateway SHALL exponer `gateway_budget_spent_usd` y
`gateway_budget_remaining_usd` (negativo o 0 tras el umbral, según sea más útil:
remaining = max(0, daily_usd - spent)) cuando el watchdog esté activo.

#### Scenario: gauges visibles
- Given watchdog activo
- When se consulta `/metrics`
- Then ambas series existen con el valor actual

### Requirement: Notificaciones de eventos del gateway
El gateway SHALL exponer un canal de notificaciones de escritorio (el mismo
mecanismo notify-send/D-Bus del budget) configurable en `gateway.yaml`:

```yaml
notificaciones:
  desktop: true            # false => sin notificaciones de eventos (default true)
  eventos:
    lifecycle: true        # arranque y parada graceful
    model_change: true     # el modelo seleccionado cambia entre peticiones
    provider_change: true  # el proveedor seleccionado cambia entre peticiones
    tier_change: true      # cambia entre proveedor free y paid
```

Si la clave `notificaciones` no está presente, `desktop` SHALL ser true y todos
los `eventos` SHALL estar activos. Sin D-Bus disponible, las notificaciones
SHALL degradar a INFO/WARN en el journal sin error. Ninguna notificación de
evento SHALL bloquear ni retrasar la petición que la origina (se envía en
background tras completarla).

#### Scenario: arranque y parada
- Given `eventos.lifecycle: true` y sesión D-Bus disponible
- When el gateway arranca y luego se detiene de forma graceful
- Then se emiten las notificaciones "gateway iniciado" y "gateway detenido"

#### Scenario: cambio de modelo entre peticiones
- Given `eventos.model_change: true`
- When dos peticiones consecutivas resuelven a modelos distintos
- Then se emite una notificación indicando el modelo anterior y el nuevo

#### Scenario: sin cambio, sin notificación
- Given `eventos.tier_change: true`
- When N peticiones consecutivas usan el mismo tier (free o paid)
- Then solo la primera genera notificación; las demás, ninguna

#### Scenario: ráfaga de cambios con debounce
- Given cambios de modelo en más de 5 peticiones dentro de 60 s
- When el debounce de 60 s está activo
- Then se agrupan en una única notificación "N cambios de modelo en 60 s"

#### Scenario: petición no se retrasa
- Given cualquier notificación de evento pendiente
- When se completa una petición
- Then la latencia de la petición no incluye el tiempo de envío de la notificación

### Requirement: Elegibilidad por criterios globales

El gateway SHALL aplicar un conjunto de **criterios de elegibilidad
configurables a TODOS los candidatos** (free y paid, de todos los proveedores).
Un candidato que incumpla cualquier criterio de exclusión SHALL NOT
seleccionarse. Los criterios SHALL poder definirse a nivel global con override
por ruta.

Criterios de exclusión:
- `capabilities`: subconjunto de `{text, tool_use, streaming, structured_output,
  reasoning}`. El modelo SHALL declararlas todas. `text` SHALL ser implícito por
  defecto (excluye `speech`/`transcription`).
- `min_context`: tokens de contexto mínimo declarado; por defecto `128000`; el
  modelo SHALL declarar `context_length >= min_context`.
- `exclude_unstable`: por defecto `false`; si `true`, excluye ids inestables
  (`*-alpha`, `*-beta`, `*-preview`, `*-experimental`).
- Precio conocido obligatorio: un precio desconocido (`∞`) SHALL excluir al
  candidato. Un tier free SHALL exigir precio `0` estricto en ambos precios.

#### Scenario: solo texto
- Given `capabilities: [text]`
- When el catálogo ofrece un modelo `type: speech`
- Then el modelo se excluye de la selección

#### Scenario: exige tool_use
- Given `capabilities: [text, tool_use]`
- When un modelo free no declara `tool-use`
- Then el modelo se excluye

#### Scenario: min_context por defecto 128k
- Given un candidato con `context_length: 100000` y sin `min_context` configurado
- When se evalúa su elegibilidad
- Then se excluye (por debajo de 128000)

#### Scenario: contexto 1M configurable
- Given `min_context: 1000000` en la ruta
- When un modelo free declara solo `context-128k`
- Then se excluye

#### Scenario: modelos inestables
- Given `exclude_unstable: true`
- When un modelo se llama `tinsel-alpha`
- Then se excluye

### Requirement: Contexto suficiente para la petición

Cuando esté disponible la estimación de tokens de la petición, el gateway SHALL
excluir candidatos cuyo `context_length` sea inferior a esa estimación, además
del `min_context` estático.

#### Scenario: petición mayor que el contexto del modelo
- Given una petición estimada en 500k tokens
- When un candidato declara `context_length: 262144`
- Then el candidato se excluye para esa petición

### Requirement: Orden por criterios de preferencia

Entre los candidatos elegibles, el gateway SHALL ordenar/desempatar por
criterios de preferencia que **no excluyen**: preferir `implicit-caching`,
preferir mejor salud reciente (error-rate por debajo del umbral), preferir menor
latencia reciente, y a igualdad, mayor contexto y menor blend.

#### Scenario: preferir caché implícita
- Given dos candidatos free con idéntico contexto y salud
- When uno declara `implicit-caching` y el otro no
- Then el que cachea se prefiere

#### Scenario: preferir mejor salud
- Given dos candidatos elegibles equivalentes
- When uno tiene error-rate reciente por encima del umbral
- Then el de mejor salud se prefiere

### Requirement: Tier free por proveedor

Un candidato SHALL considerarse de tier free si su catálogo lo marca (`is_free`
en CheaperInference —el catálogo también lo marca por sufijo `:free`, aunque el
precio no sea `0`—; precio `0` estricto en ambos precios en OpenRouter) y cumple
los criterios de elegibilidad globales.

#### Scenario: candidato free del catálogo
- Given un catálogo con un modelo `is_free: true` que cumple los criterios
- When se expande ese backend
- Then el candidato resultante tiene tier free

### Requirement: Prioridad explícita de proveedores free

El gateway SHALL aceptar una lista ordenada de proveedores (`free_priority`) que
fija el orden de consumo del tier free, independiente del orden de los backends
en la ruta. Un proveedor de la lista sin backend configurado en la ruta SHALL
ignorarse.

#### Scenario: orden por prioridad
- Given `free_priority: [openrouter, cheaperinference]`
- When ambos proveedores ofrecen el mismo modelo canónico en free
- Then el candidato free de openrouter se prefiere antes que el de cheaperinference

#### Scenario: proveedor no configurado
- Given `free_priority: [openrouter, cheaperinference]` y una ruta sin backend cheaperinference
- When se expande la ruta
- Then cheaperinference se ignora sin error

### Requirement: Gate de cuota por proveedor

El gateway SHALL mantener un gate de cuota free **por proveedor** (no global).
Un proveedor sin endpoint de cuota SHALL NOT agotarse por cuota. Al agotarse el
free de un proveedor, sus candidatos free SHALL excluirse y la selección SHALL
continuar con el siguiente proveedor de `free_priority`.

#### Scenario: agotamiento del primer proveedor
- Given `free_priority: [openrouter, cheaperinference]` y la cuota free de openrouter agotada
- When llega una petición
- Then se usan los candidatos free de cheaperinference

#### Scenario: proveedor sin endpoint de cuota
- Given cheaperinference sin endpoint de cuota free
- When llegan peticiones
- Then sus candidatos free nunca se excluyen por cuota

#### Scenario: varios proveedores agotados
- Given todos los proveedores de `free_priority` con cuota free agotada
- When llega una petición
- Then se usa el tier paid

### Requirement: Salto a pago solo con todo el free agotado

El gateway SHALL usar un candidato paid para un modelo canónico solo si ningún
proveedor de `free_priority` ofrece ese modelo en free con cuota disponible.

#### Scenario: free disponible en un proveedor posterior
- Given cuota free de openrouter agotada y cheaperinference ofrece el modelo en free
- When llega una petición para ese modelo
- Then se sirve desde el free de cheaperinference, no desde paid

#### Scenario: ningún free ofrece el modelo
- Given ningún proveedor free ofrece el modelo canónico pedido
- When llega la petición
- Then se usa el tier paid

### Requirement: Blacklist persistente (global)

El gateway SHALL mantener una blacklist persistente en disco de modelos que no
cumplen las funcionalidades/características exigidas, aplicable a los
**candidatos dinámicos** (free y paid) de todos los proveedores; los backends
estáticos quedan **fuera**: no se marcan ni se excluyen por ella (marcar un
backend estático dejaría la ruta sin salida). La clave SHALL ser
`proveedor + modelo`. Un modelo en la blacklist persistente SHALL excluirse de
futuras selecciones hasta su limpieza manual. SHALL ser independiente de la
blacklist transitoria por cooldown (429/5xx), que conserva su comportamiento.

#### Scenario: modelo marcado por capacidad incumplida
- Given una petición que exige `tool_use` y un modelo que declara cumplirla pero falla en runtime
- When se detecta el fallo de capacidad
- Then el modelo se añade a la blacklist persistente con clave proveedor+modelo

#### Scenario: un backend estático no se excluye
- Given una entrada de la blacklist persistente cuyo `(proveedor, modelo)` coincide con un backend estático de la ruta
- When se expande la ruta
- Then el backend estático no se excluye por la blacklist persistente

#### Scenario: exclusión persistente tras reinicio
- Given un modelo en la blacklist persistente
- When el gateway se reinicia
- Then el modelo sigue excluido

#### Scenario: cooldown transitorio no persiste
- Given un modelo marcado por cooldown 429
- When el gateway se reinicia
- Then el modelo no está en la blacklist persistente

### Requirement: Observabilidad del gate y la blacklist

El gateway SHALL exponer métricas del estado del gate por proveedor (cuota
restante y saltos por agotamiento, etiquetadas por proveedor), de las
exclusiones por criterio (motivo) y el tamaño de la blacklist persistente. SHALL
registrar el evento de salto de proveedor free.

#### Scenario: métrica de saltos por proveedor
- Given la cuota free de openrouter agotada
- When se atiende una petición saltando al siguiente proveedor
- Then se incrementa el contador de saltos etiquetado con openrouter

#### Scenario: exclusión por criterio
- Given un modelo excluido por `min_context`
- When se expande la ruta
- Then se incrementa el contador de exclusiones con `reason="min_context"`

### Requirement: Exclusión manual de modelos en el backend CheaperInference

El backend `kind: cheaperinference` SHALL aplicar la lista
`discovery.overrides.exclude` al expandir su catálogo: todo modelo cuyo `id`
coincida **exactamente** con una entrada de la lista SHALL NOT ser candidato. Los
modelos excluidos SHALL contar con el motivo `config_exclude` en las métricas de
exclusión de candidatos.

#### Scenario: modelo excluido no es candidato
- Given un backend `cheaperinference` con `discovery.overrides.exclude: ["beam-contributor"]`
- When el catálogo de CI ofrece `beam-contributor` y otros modelos elegibles
- Then `beam-contributor` no aparece entre los candidatos del backend
- And se incrementa la métrica de exclusión con motivo `config_exclude`

#### Scenario: exclusión ausente o vacía no descarta nada
- Given un backend `cheaperinference` sin `discovery.overrides` (o con `exclude` vacío)
- When se expande su catálogo
- Then todos los modelos elegibles permanecen como candidatos

#### Scenario: la exclusión es por backend, no global
- Given un `exclude` con un id en el backend `cheaperinference`
- When el mismo id aparece en un backend OpenRouter
- Then el backend OpenRouter no se ve afectado por esa lista

#### Scenario: coincidencia exacta, no por patrón
- Given `discovery.overrides.exclude: ["beam"]`
- When el catálogo ofrece `beam-contributor`
- Then `beam-contributor` NO se excluye (la coincidencia es exacta)

### Requirement: Blacklist transitoria de modelos dinámicos ante fallos de transporte

Cuando un intento contra un candidato de backend dinámico (aquel con un cooldown de blacklist configurado) termina en un error de transporte o en un vencimiento del guard de primer byte, el gateway SHALL marcar el modelo en la blacklist transitoria global con el cooldown configurado del candidato. La marca SHALL ser transitoria: al expirar el cooldown el modelo vuelve a ser elegible. Los backends estáticos (sin cooldown dinámico) SHALL NOT verse afectados.

#### Scenario: first_byte_timeout marca el modelo dinámico
- Given un backend dinámico con `discovery.blacklist_cooldown_ms` configurado
- When un intento contra su modelo vence el guard de primer byte (`FirstByteTimeout`)
- Then el modelo se marca en la blacklist transitoria con el cooldown configurado
- And en la siguiente selección el modelo queda apartado

#### Scenario: error de transporte marca el modelo dinámico
- Given un backend dinámico con cooldown configurado
- When un intento contra su modelo falla con un error de transporte
- Then el modelo se marca en la blacklist transitoria con el cooldown configurado

#### Scenario: la blacklist es transitoria
- Given un modelo dinámico marcado por un fallo de transporte con cooldown C
- When transcurre el cooldown C
- Then el modelo vuelve a ser elegible en la selección

#### Scenario: un backend estático no se marca
- Given un backend estático (sin cooldown dinámico)
- When un intento contra él falla con un error de transporte o un timeout de primer byte
- Then no se marca ningún modelo en la blacklist transitoria por ese intento

### Requirement: Deduplicación de alias de catálogo por identidad canónica

El gateway SHALL definir la identidad canónica de una entrada del catálogo dinámico como su campo `canonical_slug` cuando esté presente y no vacío, y como su propio `id` en caso contrario. Al expandir el catálogo (tier free, tier de pago y listado `/v1/models`), el gateway SHALL producir como mucho un candidato por identidad canónica, conservando un representante estable: la entrada cuyo `id` coincida con el `canonical_slug` si existe; en su defecto, la primera por orden de catálogo. Entradas con identidades canónicas distintas SHALL permanecer como candidatos independientes.

#### Scenario: Dos alias del mismo modelo producen un candidato
- Given un catálogo con `z-ai/glm-flash-latest` y `z-ai/glm-5.3-flash` que comparten el mismo `canonical_slug`
- When se expande el catálogo
- Then solo uno de los dos aparece como candidato
- And el representante es la entrada cuyo `id` coincide con el `canonical_slug`

#### Scenario: Modelos distintos no se deduplican
- Given un catálogo con dos modelos de `canonical_slug` distinto
- When se expande el catálogo
- Then ambos aparecen como candidatos

#### Scenario: Sin canonical_slug se usa el id
- Given una entrada del catálogo sin `canonical_slug`
- When se expande el catálogo
- Then su identidad canónica es su `id`
- And el comportamiento no cambia respecto a no deduplicar por equivalencia

#### Scenario: El dedup es determinista entre refrescos
- Given un catálogo con alias equivalentes
- When se expande varias veces con el mismo catálogo
- Then el representante elegido es siempre el mismo

### Requirement: Gate de calidad data-driven del tier paid

El backend `openrouter_paid` SHALL filtrar sus candidatos con un gate de calidad configurado por `quality_gate`: un suelo de índice (`index`) y un techo de precio blend (`blend`), ambos calculados como el percentil indicado del catálogo de candidatos puntuados y acotados por sus valores absolutos (`clamp(P, min_absolute, max_absolute)`), recalculados cada `recompute_interval_ms` (por defecto 24 h). El blend SHALL calcularse como `0.75·precio_prompt + 0.25·precio_completion` por millón de tokens, con la misma fórmula que la clasificación existing. Con `exclude_unscored: true` (default), un candidato sin `coding_agent_index` SHALL ser no elegible salvo que su id esté en `bypass`.

Los ids listados en `discovery.overrides.exclude` del perfil SHALL quedar descalificados con precedence máxima: el `bypass` y la escalera anti-desierto SHALL NOT resucitarlos.

**Scenarios:**

#### Scenario: Modelo elegible pasa el gate
- **GIVEN** un candidato `openrouter_paid` con idx ≥ suelo efectivo y blend ≤ techo efectivo
- **WHEN** se expande el backend dinámico
- **THEN** el candidato es elegible y compite por selección

#### Scenario: Índice por debajo del suelo
- **GIVEN** un candidato puntuado con idx por debajo del suelo efectivo (clamp(P25, 30, 55))
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="quality_index"`
- **AND** no se contacta con ese modelo

#### Scenario: Precio por encima del techo
- **GIVEN** un candidato con blend por encima del techo efectivo (clamp(P25, 0.05, 0.50) $/M)
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="blend_cap"`

#### Scenario: Bypass exime de idx pero nunca de blend
- **GIVEN** un id en `quality_gate.bypass` sin `coding_agent_index`
- **WHEN** su blend cumple el techo
- **THEN** el candidato es elegible con `reason="quality_gate_bypass"` registrado
- **AND** si su blend SUPERARA el techo, se excluiría igualmente con `reason="blend_cap"`

#### Scenario: Bypass por glob de familia
- **GIVEN** `quality_gate.bypass` con el patrón `qwen/qwen4-*`
- **WHEN** el catálogo contiene `qwen/qwen4-35b-a3b` sin `coding_agent_index` y con blend dentro del techo
- **THEN** el candidato es elegible con `reason="quality_gate_bypass"` registrado

#### Scenario: Sin puntuación excluido
- **GIVEN** `exclude_unscored: true` y un candidato sin `coding_agent_index` fuera de `bypass`
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="unscored"`

#### Scenario: Exclude vence a bypass y a la escalera
- **GIVEN** un id en `quality_gate.bypass` y también en `discovery.overrides.exclude` del perfil
- **WHEN** se expande el backend, incluso con la escalera anti-desierto activa
- **THEN** el candidato queda excluido con `reason="exclude_override"`

#### Scenario: Escalera anti-desierto
- **GIVEN** que el filtro deja el pool de candidatos vacío
- **WHEN** se expande el backend
- **THEN** se relaja en orden: ① suelo idx→`min_absolute`, ② techo blend→`max_absolute`, ③ admitir sin-puntuar más barato
- **AND** cada paso registra `reason="quality_gate_relaxed"`
- **AND** el gateway NUNCA responde 429/502 por el gate

#### Scenario: StepNone - último recurso que admite a todos los estructurales
- **GIVEN** que la escalera anti-desierto ha agotado todos los pasos (0→1→2→3) y el pool sigue vacío
- **WHEN** se expande el backend
- **THEN** se devuelven todos los modelos estructuralmente elegibles (aunque no tengan `coding_agent_index`) con `reason=quality_gate_relaxed`
- **AND** el pool nunca queda vacío si hay candidatos estructurales (StepNone es el resorte final)
- **AND** los modelos admitidos vía StepNone NO se cuentan como exclusiones en `llm_gateway_candidate_exclusions_total`; solo los modelos realmente excluidos con su motivo `quality_index`, `blend_cap`, `unscored` o `exclude_override` se registran

#### Scenario: Catálogo sin puntuaciones
- **GIVEN** que el catálogo OpenRouter no trae `coding_agent_index` para ningún candidato (campo ausente o retirado)
- **WHEN** se expande el backend
- **THEN** el gate queda inactivo y no filtra a nadie
- **AND** se registra la degradación en métricas/logs

#### Scenario: Recálculo periódico de umbrales
- **GIVEN** `recompute_interval_ms: 86400000`
- **WHEN** transcurre el intervalo
- **THEN** los percentiles (y por tanto los umbrales efectivos) se recalculan del catálogo vigente
- **AND** entre recalculos los umbrales son estables

#### Scenario: El gate solo afecta al tier paid
- **GIVEN** backends `openrouter_free`, estáticos o locales en la misma configuración
- **WHEN** se sirve una petición por esas rutas
- **THEN** el gate de calidad no los filtra ni los reordena

### Requirement: Gate de calidad lite del tier free

El gateway SHALL aplicar a los candidatos del backend `openrouter_free` un gate de calidad lite configurable mediante el bloque opcional `free_quality_gate`, con campos `min_index` (entero, default 30, válido en 0..=100), `exclude_unscored` (booleano, default false) y `bypass` (lista de patrones glob, default vacía). Un valor de `min_index` fuera de 0..=100 SHALL producir un error de validación de configuración.

Tras los filtros vigentes de la ruta (tool-calling, precio cero, `discovery.overrides.exclude`, blacklist persistente), un candidato puntuado (con `coding_agent_index` del catálogo) cuyo índice sea menor que `min_index` SHALL excluirse salvo que su identificador coincida con un patrón de `bypass`; la exclusión SHALL registrarse en `llm_gateway_candidate_exclusions_total` con `reason="quality_index"`. Con `exclude_unscored: true`, un candidato sin `coding_agent_index` SHALL excluirse con `reason="unscored"`; con el default false los candidatos no puntuados SHALL conservarse siempre. `discovery.overrides.exclude` SHALL vencer a todo el gate.

Los candidatos elegibles SHALL ordenarse por `coding_agent_index` descendente —los no puntuados SHALL situarse al final— con desempate por las preferencias del gate free dinámico (implicit-caching, salud reciente, latencia), de forma estable. El primer candidato SHALL ser el modelo elegido y el resto el orden de failover.

Si el gate dejara el pool de candidatos vacío (única forma: `exclude_unscored: true` sin candidatos elegibles), el gateway SHALL admitir los candidatos excluidos ordenados por `coding_agent_index` descendente, con los no puntuados al final, registrando la exclusión relajada con `reason="quality_gate_relaxed"`. El gate SHALL NOT provocar 429/502 por sí solo.

Si el catálogo no contiene ningún `coding_agent_index`, el gate SHALL quedar inactivo: sin exclusiones por suelo y sin ordenación por índice, conservando la ruta free su comportamiento previo.

**Scenarios:**

#### Scenario: Suelo duro excluye puntuados bajos
- **GIVEN** un backend `openrouter_free` con `free_quality_gate.min_index: 40`
- **WHEN** el catálogo contiene un puntuado con `coding_agent_index: 25` y otro con `55`
- **THEN** el de índice 25 queda excluido con reason `quality_index` y el de índice 55 es elegible

#### Scenario: No puntuados pasan por defecto
- **GIVEN** un backend `openrouter_free` con `free_quality_gate` declarado y `exclude_unscored` ausente
- **WHEN** el catálogo contiene modelos sin `coding_agent_index`
- **THEN** esos modelos siguen siendo elegibles

#### Scenario: exclude_unscored excluye sin puntuación
- **GIVEN** un backend `openrouter_free` con `exclude_unscored: true`
- **WHEN** el catálogo contiene modelos sin `coding_agent_index`
- **THEN** esos modelos se excluyen con reason `unscored`

#### Scenario: Bypass exime del suelo
- **GIVEN** un backend `openrouter_free` con `min_index: 40` y `bypass: ["z-ai/*"]`
- **WHEN** `z-ai/glm-5.3:free` tiene `coding_agent_index: 10`
- **THEN** ese modelo es elegible pese a estar bajo el suelo

#### Scenario: Ordenación por índice descendente
- **GIVEN** un pool con puntuados de índices 70, 45 y 30 más modelos no puntuados
- **WHEN** se resuelve la ruta
- **THEN** el orden de failover es 70, 45, 30 y después los no puntuados según las preferencias vigentes

#### Scenario: Escalera anti-desierto
- **GIVEN** un backend `openrouter_free` con `exclude_unscored: true` y un catálogo donde todos los puntuados están bajo el suelo y no hay no puntuados elegibles
- **WHEN** se resuelve la ruta
- **THEN** el gateway admite los excluidos ordenados por índice descendente, emite `quality_gate_relaxed` y nunca devuelve 429/502 por el gate

#### Scenario: Degradación sin puntuaciones
- **GIVEN** un catálogo free sin ningún `coding_agent_index`
- **WHEN** se resuelve la ruta
- **THEN** el gate queda inactivo y la selección sigue el comportamiento free previo

#### Scenario: Defaults del bloque
- **GIVEN** un backend `openrouter_free` sin bloque `free_quality_gate`
- **WHEN** se valida la configuración
- **THEN** se aplican `min_index: 30`, `exclude_unscored: false` y `bypass` vacía

#### Scenario: min_index inválido
- **GIVEN** un backend `openrouter_free` con `min_index: 150`
- **WHEN** se valida la configuración
- **THEN** la validación falla con un error que nombra el campo y el rango válido

### Requirement: Ruta local de Qwen4 sobre Strata

El gateway SHALL exponer la ruta `local-qwen4` cuyo primer backend es `kind: static` con `base_url: http://127.0.0.1:8082/v1` y `model: qwen4-35b-a3b-ud-q4_k_xl` (el nombre servido por STRATA), seguido de al menos un backend `static` de OpenRouter como respaldo.

#### Scenario: Petición al modelo Qwen4 local resuelve contra Strata

- **GIVEN** un `gateway.yaml` con la ruta `local-qwen4` cuyo primer backend apunta a `http://127.0.0.1:8082/v1` con `model: qwen4-35b-a3b-ud-q4_k_xl`
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway responde `200` desde Strata
- **AND** la cabecera `x-gateway-backend` indica `http://127.0.0.1:8082/v1#qwen4-35b-a3b-ud-q4_k_xl`

#### Scenario: Strata caído hace failover al backend OpenRouter

- **GIVEN** la ruta `local-qwen4` con Strata (`:8082`) caído y un backend OpenRouter de respaldo
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway reintenta con el siguiente backend de la cadena
- **AND** la respuesta proviene del backend OpenRouter
- **AND** la cabecera `x-gateway-backend` indica el backend de OpenRouter usado

### Requirement: Ausencia de rutas llama-swap

Ninguna ruta de `gateway.yaml.example` SHALL apuntar a `127.0.0.1:9292`, y las rutas que antes lo hacían SHALL estar retiradas o convertidas a solo-cloud.

#### Scenario: El ejemplo no apunta a llama-swap

- **GIVEN** el fichero `gateway.yaml.example` tras el cambio
- **WHEN** se busca `127.0.0.1:9292` en su contenido
- **THEN** no hay ninguna coincidencia

#### Scenario: Ruta local convertida a solo-cloud

- **GIVEN** una ruta `local-*` que apuntaba a `:9292` y que se conserva
- **WHEN** se carga la config
- **THEN** su cadena de backends no incluye `base_url: http://127.0.0.1:9292/v1`

### Requirement: Cobertura de la ruta nemotron-local

La ruta `nemotron-local` SHALL eliminarse o SHALL incluir al menos un backend cloud de respaldo; no SHALL quedar configurada únicamente con un backend local en `:9292`.

#### Scenario: nemotron-local ausente

- **GIVEN** la config tras el cambio
- **WHEN** se busca la ruta `nemotron-local`
- **THEN** no existe ninguna ruta con ese `name`

#### Scenario: nemotron-local con fallback cloud

- **GIVEN** que se conserva la ruta `nemotron-local`
- **WHEN** se carga la config
- **THEN** su lista `backend` contiene al menos un backend cloud (p. ej. OpenRouter)
- **AND** el failover está garantizado ante caída del backend local

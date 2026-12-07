# Delta de Especificación: upstream-error-outcome

## MODIFIED Requirements

### Requirement: Métricas de peticiones, failover y backends

El gateway SHALL registrar, por cada petición a `/v1/chat/completions`:

- `llm_gateway_requests_total{route,streaming,outcome}` con `outcome` en `success`, `upstream_error` o `all_failed`.
- `llm_gateway_request_duration_seconds{route,streaming}` como histograma con los buckets `0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30, 60, 120` y `+Inf`.
- `llm_gateway_failover_total{route}` incrementado **una vez** por petición que necesitó más de un intento.

Y por cada intento contra un backend:

- `llm_gateway_backend_attempts_total{route,backend,result}` con `result` en `success`, `upstream_error`, `retryable_status`, `transport_error`, `first_byte_timeout`, `missing_api_key`, `body_error` o `no_tool_call`.
- `llm_gateway_backend_duration_seconds{route,backend}` como histograma con los mismos buckets.

Las peticiones rechazadas antes de resolver ruta SHALL incrementar `llm_gateway_errors_total{kind}` con `kind` en `invalid_request` o `model_not_found`.

El `outcome` de la petición SHALL ser `success` cuando el backend elegido devuelva una respuesta `2xx`; SHALL ser `upstream_error` cuando el backend elegido devuelva una respuesta **no `2xx` y no reintentable** (pasada tal cual al cliente); SHALL ser `all_failed` cuando se agote la cadena de backends sin obtener respuesta. El `result` del intento SHALL ser `upstream_error` en el mismo caso de respuesta no `2xx` no reintentable.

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
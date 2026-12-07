# Delta de Especificación: upstream-error-outcome

## MODIFIED Requirements

### Requirement: Evento de petición `gateway_requests`

El gateway SHALL emitir un evento estructurado con `event_type` igual a `request` por cada petición atendida, con los campos `ts`, `request_id`, `route`, `model_id`, `streaming`, `attempts`, `failover`, `outcome`, `upstream_status`, `finish_reason`, `latency_ms`, `tokens_in`, `tokens_out`, `pin`, `pout` y `cost_usd`. `cost_usd` SHALL calcularse como `tokens_in · pin + tokens_out · pout` (precios en USD por token) usando los precios del modelo en el momento de la petición; cuando `usage` falte, `tokens_in`, `tokens_out` y `cost_usd` SHALL quedar desconocidos. El `request_id` SHALL NOT usarse como etiqueta de métrica.

El campo `outcome` SHALL ser `success` cuando el backend elegido devuelva una respuesta `2xx`; `upstream_error` cuando devuelva una respuesta **no `2xx` y no reintentable** pasada tal cual al cliente; y `all_failed` cuando se agote la cadena de backends sin respuesta.

El campo `upstream_status` SHALL ser el código HTTP del backend que atendió la petición cuando hubo respuesta, y `null` cuando se agotó la cadena sin respuesta.

**Scenarios:**

#### Scenario: Petición correcta emite evento con coste
- **GIVEN** una petición atendida por el modelo `M` con `tokens_in = 1000`, `tokens_out = 200` y precios conocidos
- **WHEN** se completa la petición
- **THEN** se emite un evento `request` con esos tokens y `cost_usd` igual a la combinación de ambos precios
- **AND** `outcome` refleja el éxito y `finish_reason` el del upstream

#### Scenario: Error de upstream emite `outcome` y `upstream_status`
- **GIVEN** una petición atendida por un backend que responde `400`
- **WHEN** se completa la petición
- **THEN** el evento `request` lleva `outcome="upstream_error"` y `upstream_status=400`

#### Scenario: Cadena agotada sin respuesta
- **GIVEN** una petición cuyos backends agotan la cadena sin responder
- **WHEN** se completa la petición
- **THEN** el evento `request` lleva `outcome="all_failed"` y `upstream_status` nulo

#### Scenario: Sin usage el coste queda desconocido
- **GIVEN** una petición cuya respuesta no trae `usage`
- **WHEN** se completa la petición
- **THEN** el evento se emite con `tokens_in`, `tokens_out` y `cost_usd` desconocidos
- **AND** el resto de campos (route, model_id, latencia, outcome) se registran igualmente

#### Scenario: request_id no es etiqueta de métrica
- **GIVEN** una petición atendida
- **WHEN** se consulta `GET /metrics`
- **THEN** ninguna serie incluye `request_id` como etiqueta
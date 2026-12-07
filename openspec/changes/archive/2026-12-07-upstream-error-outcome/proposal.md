# Change Proposal: Upstream Error Outcome

## Why

El gateway etiqueta como `outcome=success` cualquier respuesta de upstream **no reintentable**, incluidos los `4xx` que pasa tal cual al cliente. La rama `Ok(response)` no reintentable de `route_with_failover` registra `AttemptResult::Success` y `Outcome::Success` sin mirar el status, y `chat_completions` deriva el outcome final de `result.is_ok()`, que también es cierto para esos passthrough. Caso real (2026-12-07): el modelo `scaledown/toolcall:free` devolvía `400` a las peticiones con `tool_choice: "none"`; el cliente recibía el 400, pero el evento `gateway_requests` y la métrica `llm_gateway_requests_total{outcome="success"}` lo contaban como éxito, dejando el error invisible.

## What Changes

- Nuevo `Outcome::UpstreamError` (label `upstream_error`) y `AttemptResult::UpstreamError` (label `upstream_error`).
- En la rama `Ok(response)` no reintentable de `route_with_failover` (streaming y no-streaming): si el status **no es `2xx`**, el intento y el outcome se registran como `upstream_error`; si es `2xx`, `success` (sin cambios).
- `chat_completions` SHALL derivar el outcome final del status de la respuesta devuelta: `2xx` → `success`; `Ok` no `2xx` → `upstream_error`; `Err` → `all_failed`.
- El evento `gateway_requests` añade el campo `upstream_status: Option<u16>` con el código HTTP del backend que atendió la petición (`None` si se agotó la cadena sin respuesta).
- Métricas: `llm_gateway_requests_total{outcome}` pasa a `success`/`upstream_error`/`all_failed`; `llm_gateway_backend_attempts_total{result}` incorpora `upstream_error`.
- El comportamiento hacia el cliente NO cambia: el status y el cuerpo del upstream se pasan tal cual, sin reintento.
- Tests: unitarios de `Outcome`/`AttemptResult` y de la clasificación status→outcome; integración con un backend que responde `400` (streaming y no-streaming) verificando evento y métricas; regresión de `2xx`.

## Capabilities

### Modified Capabilities

- `gateway`: cambia el vocabulario de `outcome` en `llm_gateway_requests_total` y de `result` en `llm_gateway_backend_attempts_total`.
- `observability`: cambia la semántica de `outcome` del evento `gateway_requests` y añade el campo `upstream_status`.

## Impact

- Afecta: `src/metrics.rs` (enums `Outcome`/`AttemptResult` y arrays `OUTCOMES`/`ATTEMPT_RESULTS`), `src/proxy.rs` (rama no reintentable, cálculo de outcome, `RequestEvent`).
- Specs: deltas en `openspec/specs/gateway/spec.md` y `openspec/specs/observability/spec.md`.
- Dashboards/alertas que filtren `outcome="success"` deben considerar `upstream_error`; `all_failed` no cambia.
- Compatibilidad: no rompe el contrato HTTP con el cliente; solo añade un valor de etiqueta y un campo al evento del ledger.
# PLAN-024: Límite de cuerpo configurable en el gateway — Issue #70

## Estado

**Completado** el 2026-12-06.

## Contexto

Cualquier petición a `POST /v1/chat/completions` con más de 2 MiB devuelve `400 invalid request: Failed to buffer the request body: length limit exceeded` y nunca llega al backend. Reproducido contra el gateway en `127.0.0.1:4010` el 2026-12-06: un cuerpo de 2.090.069 B pasa y uno de 2.100.069 B falla; el corte exacto son 2.097.152 B (2 MiB), el `DefaultBodyLimit` por defecto de axum.

La causa: `router()` (`src/proxy.rs:163`) no declara `DefaultBodyLimit` y el handler `chat_completions` (`src/proxy.rs:197`) recibe `Json<Value>`, que bufferiza el cuerpo completo y aplica el límite por defecto. El rechazo se mapea a `AppError::InvalidRequest` (`src/error.rs:16`), de ahí el texto exacto de la respuesta. Los clientes con contexto largo más esquema de tools (o una imagen base64) superan el umbral con facilidad.

## Objetivo

Que el tamaño máximo del cuerpo sea configurable en `gateway.yaml` mediante `limits.max_request_bytes` (default 32 MiB), con un tope explícito —nunca `disable()`— y un rechazo claro (`413`, `code: payload_too_large`) que diga el límite vigente.

## Alcance

- `src/config.rs`: `Limits { max_request_bytes: usize }`, `DEFAULT_MAX_REQUEST_BYTES = 32 * 1024 * 1024`, `default_max_request_bytes()`, campo `limits` en `GatewayConfig` con `#[serde(default)]`, y validación: `0` explícito es error de configuración.
- `src/proxy.rs`: `router()` aplica `DefaultBodyLimit::max(state.config.limits.max_request_bytes)` solo a `/v1/chat/completions`; el handler distingue el rechazo por tamaño (`JsonRejection::BytesRejection`) del resto.
- `src/error.rs`: nueva variante `AppError::PayloadTooLarge { limit }` → `413` con `type: invalid_request_error`, `code: payload_too_large`, mensaje que incluye el límite.
- `gateway.yaml.example`: bloque `limits` documentado.
- `docs/request-body-limit.md`: qué es, ficheros implicados, cómo funciona, configuración, cómo desplegar (rebuild + `systemctl --user restart llm-gateway`), decisiones y follow-ups.
- Tests: unitarios de parseo/validación del límite y de integración de 413 (cuerpo por encima) y de flujo normal (cuerpo por debajo).

## Fuera de alcance

- Streaming del cuerpo de petición hacia el upstream: el gateway debe bufferizar el JSON completo para reescribir `model` (`body_for_model`), así que se mantiene.
- Límites por ruta, por cliente o rate limiting.
- Aplicar el límite a `/v1/models`, `/healthz` o `/metrics`.

## Tareas

- [x] 1. Crear el change de OpenSpec `2026-12-06-configurable-request-body-limit` (proposal + spec delta + tasks).
- [x] 2. RED: tests unitarios de `Limits` (default 32 MiB, valor explícito, `0` es error) y test de integración de 413 con `code: payload_too_large`; ejecutar `cargo test` y confirmar que fallan.
- [x] 3. GREEN: implementar `Limits`, `DEFAULT_MAX_REQUEST_BYTES`, la validación y `AppError::PayloadTooLarge`.
- [x] 4. GREEN: aplicar `DefaultBodyLimit::max(..)` en la ruta de chat y traducir el rechazo por tamaño a 413 con mensaje que incluya el límite.
- [x] 5. REFACTOR: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` en verde.
- [x] 6. Actualizar `gateway.yaml.example` y escribir `docs/request-body-limit.md`.
- [x] 7. Rebuild, `systemctl --user restart llm-gateway` y verificación real con un cuerpo de 4 MiB (esperado: 400 `model_not_found` con modelo inventado, no `length limit exceeded`).
- [x] 8. PR a `development` (`🐛 fix(gateway): ...`, referencia a `#70`) y archivar el change (`openspec archive`).

## Resultado

Desplegado y verificado en `127.0.0.1:4010` el 2026-12-06: 4 MiB y 20 MiB pasan el límite (404 `model_not_found` con modelo inventado), 34 MB devuelve `413 payload_too_large` con `limit=33554432`, y el journal registra `warn` con `limit` y `content_length`. `cargo test` (22 targets), `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` en verde. Change de OpenSpec archivado.

## Verificación

- `cargo test` completo en verde (unitarios + integración).
- `cargo clippy --all-targets -- -D warnings` y `cargo fmt --check` sin avisos.
- Prueba manual contra `127.0.0.1:4010`: cuerpo de 4 MiB y 20 MiB ya no devuelven `length limit exceeded`.
- Rechazo por encima del límite devuelve `413` con `code: payload_too_large` y el límite en el mensaje.

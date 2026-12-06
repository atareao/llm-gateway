# Tasks: Configurable Request Body Limit

## 1. Tests (RED)

- [x] 1.1 `src/config.rs`: test de que un YAML sin `limits` da `max_request_bytes == DEFAULT_MAX_REQUEST_BYTES`.
- [x] 1.2 `src/config.rs`: test de que `limits.max_request_bytes: 1048576` se deserializa tal cual.
- [x] 1.3 `src/config.rs`: test de que `limits.max_request_bytes: 0` es error de configuración y el mensaje menciona `limits.max_request_bytes`.
- [x] 1.4 `tests/body_limit.rs`: mock de backend + gateway con límite de 1 MiB; cuerpo de 2 MiB → `413` y `code: "payload_too_large"`, mensaje con `1048576`.
- [x] 1.5 `tests/body_limit.rs`: cuerpo por debajo del límite → el mock recibe la petición (200 echo).
- [x] 1.6 `tests/body_limit.rs`: JSON inválido con cuerpo pequeño → `400` y `code: "invalid_request"`.
- [x] 1.7 Ejecutar `cargo test` y confirmar que los tests nuevos fallan por la razón correcta.

## 2. Implementación (GREEN)

- [x] 2.1 `src/config.rs`: `DEFAULT_MAX_REQUEST_BYTES`, `default_max_request_bytes()`, `Limits`, campo `limits` en `GatewayConfig` con `#[serde(default)]`, validación de `0` en la carga.
- [x] 2.2 `src/error.rs`: `AppError::PayloadTooLarge { limit }` → `413`, `code: "payload_too_large"`.
- [x] 2.3 `src/proxy.rs`: `router()` aplica `DefaultBodyLimit::max(state.config.limits.max_request_bytes)` a `/v1/chat/completions`.
- [x] 2.4 `src/proxy.rs`: `chat_completions` mapea `JsonRejection::BytesRejection(_)` a `AppError::PayloadTooLarge` con el límite configurado y emite el `warn` con `content-length`.
- [x] 2.5 `cargo test` en verde.

## 3. Limpieza (REFACTOR)

- [x] 3.1 `cargo fmt --check`.
- [x] 3.2 `cargo clippy --all-targets -- -D warnings`.
- [x] 3.3 `cargo test` completo, sin regresiones en `tests/dynamic_routing.rs` ni `tests/secrets.rs`.

## 4. Documentación y despliegue

- [x] 4.1 `gateway.yaml.example`: bloque `limits` con `max_request_bytes` y el default comentado.
- [x] 4.2 `docs/request-body-limit.md`: qué es, ficheros implicados, cómo funciona, configuración, despliegue, decisiones y follow-ups.
- [x] 4.3 Rebuild y `systemctl --user restart llm-gateway`.
- [x] 4.4 Verificación manual en `127.0.0.1:4010` con cuerpos de 4 MiB y 20 MiB.
- [x] 4.5 PR a `development` y `openspec archive 2026-12-06-configurable-request-body-limit`.

## Verificación

- `cargo test`: 22 targets en verde, 0 fallos; `tests/body_limit.rs` 6/6.
- `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings`: sin avisos.
- Desplegado en `127.0.0.1:4010` el 2026-12-06: 4 MiB y 20 MiB → `404 model_not_found` (pasan el límite); 34 MB → `413 payload_too_large` con `limit=33554432`; `warn` en journal con `content_length="34000069"`.

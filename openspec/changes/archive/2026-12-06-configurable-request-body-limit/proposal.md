# Change Proposal: Configurable Request Body Limit

## Why

`POST /v1/chat/completions` rechaza con `400 invalid request: Failed to buffer the request body: length limit exceeded` cualquier cuerpo de más de 2 MiB. El límite no está declarado en el código: es el `DefaultBodyLimit` de axum que aplica el extractor `Json<Value>` del handler. Contextos largos (96k) más el esquema de tools, o una sola imagen en base64, superan ese umbral con facilidad, y el cliente sólo ve un `invalid request` genérico que no menciona tamaño, límite ni cómo subirlo.

## What Changes

- Bloque opcional de nivel raíz `limits` en `gateway.yaml`, con `max_request_bytes` (default `33554432`, 32 MiB). `GatewayConfig` gana el campo `limits: Limits` con `#[serde(default)]`, así que un YAML sin el bloque sigue siendo válido.
- `0` explícito en `max_request_bytes` es error de configuración que nombra el campo y el valor; no se admite desactivar el límite ni con `0` ni con `disable()`.
- `router()` aplica `DefaultBodyLimit::max(state.config.limits.max_request_bytes)` únicamente a `/v1/chat/completions`; `/v1/models`, `/healthz` y `/metrics` quedan como están.
- El rechazo por tamaño deja de ser `400 invalid_request`: pasa a `413 Payload Too Large` con `code: payload_too_large` y un mensaje que incluye el límite vigente y la clave a subir. El resto de `JsonRejection` (JSON inválido, `content-type` ausente) mantiene el `400 invalid_request` actual.
- Al rechazar por tamaño se registra un `warn` con el límite y el `content-length` recibido (si llegó).
- Tests: unitarios de `Limits` (default, valor explícito, `0` inválido) e integración (`tests/body_limit.rs`) con cuerpo por encima del límite (413) y por debajo (flujo normal).
- Doc: `docs/request-body-limit.md` y el bloque `limits` documentado en `gateway.yaml.example`.

## Impact

- Afecta: `src/config.rs`, `src/proxy.rs`, `src/error.rs`, `gateway.yaml.example`, `docs/`, `tests/body_limit.rs`.
- Compatibilidad: los YAML existentes siguen cargando (default 32 MiB); los clientes que hoy reciben 400 pasan a recibir 413, ambos errores de cliente.
- No cambia: enrutado, failover, streaming, ni el resto de endpoints.
- Despliegue: rebuild del binario y `systemctl --user restart llm-gateway`.

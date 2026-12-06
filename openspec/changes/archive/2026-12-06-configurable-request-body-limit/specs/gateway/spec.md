# Delta de Especificación: configurable-request-body-limit

## ADDED Requirements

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

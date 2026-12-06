# Límite del cuerpo de la petición

## Qué es

El gateway bufferiza el JSON completo de `POST /v1/chat/completions` antes de
enrutar: necesita leer `model` y reescribirlo al del backend
(`body_for_model`). Ese buffer tiene un tope, y hasta la fecha era el
`DefaultBodyLimit` implícito de axum: **2 MiB**. Cualquier cuerpo mayor recibía

```json
{"error": {"code": "invalid_request", "message": "invalid request: Failed to buffer the request body: length limit exceeded", "type": "invalid_request_error"}}
```

con `HTTP 400`, sin llegar nunca al backend. El texto no mencionaba tamaño,
límite ni cómo subirlo, así que el síntoma parecía un fallo del gateway.

Desde `PLAN-024` (issue `#70`) el tope es explícito y configurable, y el rechazo
es un `413 payload_too_large` que dice el límite vigente.

## Ficheros implicados

- `src/config.rs` — `DEFAULT_MAX_REQUEST_BYTES`, `Limits`, campo `limits` de
  `GatewayConfig` y la validación de `0` en `validate()`.
- `src/proxy.rs` — `router()` aplica `DefaultBodyLimit::max(..)` a la ruta de
  chat; `handle_chat_completions` traduce el rechazo por tamaño a
  `AppError::PayloadTooLarge` y loguea límite y `content-length`.
- `src/error.rs` — `AppError::PayloadTooLarge { limit }` → `413`,
  `type: invalid_request_error`, `code: payload_too_large`.
- `tests/body_limit.rs` — integración: 413 por encima del límite, 200 por
  debajo, 400 con JSON inválido, 4 MiB aceptados con el default.
- `gateway.yaml.example` — bloque `limits` documentado.

## Cómo funciona

1. `router(state)` lee `state.config.limits.max_request_bytes` y monta
   `post(chat_completions).layer(DefaultBodyLimit::max(..))`. El layer se aplica
   **solo** a `/v1/chat/completions`: `/v1/models`, `/healthz` y `/metrics` no
   tienen cuerpo y conservan su comportamiento.
2. El extractor `Json<Value>` bufferiza el cuerpo hasta ese tope. Si lo supera,
   devuelve `JsonRejection::BytesRejection(FailedToBufferBody::LengthLimitError)`.
3. El handler distingue ese caso del resto:
   - `LengthLimitError` → `warn!` con `limit` y `content-length` (o
     `"<ausente>"` si no llegó la cabecera) + `413 payload_too_large`. La
     petición no llega a ningún backend.
   - `UnknownBodyError` (fallo de lectura del cuerpo, no tamaño) y el resto de
     rechazos (JSON inválido, `content-type` ausente o incorrecto) siguen
     siendo `400 invalid_request`, como antes.

Respuesta de rechazo por tamaño:

```json
{"error": {"code": "payload_too_large", "message": "request body exceeds the configured limit of 1048576 bytes; raise limits.max_request_bytes", "type": "invalid_request_error"}}
```

Log asociado (`RUST_LOG=info`):

```
WARN request{request_id=req-...}: llm_gateway_rs::proxy: cuerpo de petición demasiado grande limit=1048576 content_length=2097152
```

## Configuración

Bloque opcional de nivel raíz en `gateway.yaml` (o el fichero de
`GATEWAY_CONFIG`):

```yaml
limits:
  # Tamaño máximo del cuerpo de /v1/chat/completions, en bytes.
  # Default: 33554432 (32 MiB).
  max_request_bytes: 33554432
```

- Sin bloque `limits` el gateway usa 32 MiB y arranca igual.
- `max_request_bytes: 0` es **error de arranque**: el mensaje nombra
  `limits.max_request_bytes` y pide un valor mayor que cero. El límite no se
  puede desactivar; si necesitas más, súbelo.
- Orienta el valor con el caso real: 96k de contexto más esquema de tools ronda
  unos pocos MB; una imagen en base64 dentro de `messages` puede irse muy por
  encima de 32 MiB y entonces conviene subir el tope, no desactivarlo.

## Cómo habilitar / desplegar

No hay flag de entorno: se cambia el YAML y se reinicia.

```bash
cd /data/rust/llm-gateway
cargo build --release
install -m 755 target/release/llm-gateway ~/.local/bin/llm-gateway
systemctl --user restart llm-gateway
```

Verificación rápida (un modelo inexistente prueba que el cuerpo ya pasa el
límite sin llamar a ningún backend):

```bash
python3 -c "import json;print(json.dumps({'model':'noexiste','messages':[{'role':'user','content':'x'*4000000}]}))" > /tmp/opencode/big.json
curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:4010/v1/chat/completions \
  -H 'content-type: application/json' --data-binary @/tmp/opencode/big.json
```

Esperado: `404` (`model_not_found`) con el default de 32 MiB, nunca el viejo
`length limit exceeded`.

## Decisiones

- **Tope explícito, nunca `disable()`**: aceptar cuerpos sin límite convierte el
  gateway en un sumidero de memoria trivial de agotar. 32 MiB cubre contexto
  largo con tools de sobra.
- **`413` en vez de `400`**: el cuerpo no está mal formado, es demasiado grande.
  El código `payload_too_large` permite al cliente distinguirlo y no reintentar.
- **Layer solo en la ruta de chat**: añadirlo global no aporta nada a endpoints
  sin cuerpo y complica el razonamiento.
- **El límite sigue siendo por petición completa**: no hay streaming del cuerpo
  hacia el upstream porque el gateway debe reescribir `model`.

## Follow-ups y limitaciones

- No hay límite por ruta, por cliente ni rate limiting; si aparece abuso, eso va
  por otra vía.
- El rechazo no incluye el tamaño recibido en el cuerpo del error (solo en el
  log). El `content-length` se conoce sin leer el cuerpo, pero no se añade al
  JSON: puede faltar en peticiones chunked y el cliente ya tiene el `413` con el
  límite configurado. Si hace falta el tamaño exacto, está en el log del
  rechazo.
- `content-length` puede faltar (peticiones chunked); en ese caso el log dice
  `"<ausente>"` y el límite se aplica igual al bufferizar.
- Si algún cliente legítimo necesita más de 32 MiB, primero mide el tamaño real
  con `content-length` en el log del rechazo y ajusta el valor.

## Related

- [`docs/openrouter-free-routing.md`](openrouter-free-routing.md)
- [`docs/toolcall-failover.md`](toolcall-failover.md)
- [`docs/llama-swap-local-stack.md`](llama-swap-local-stack.md)

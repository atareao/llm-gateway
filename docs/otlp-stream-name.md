# OTLP stream-name — llm-gateway

## Qué es

Añade soporte de la cabecera HTTP `stream-name` en exportadores OTLP para que OpenObserve derive el stream correctamente (sin usar `service.name`).

## Ficheros implicados

- `src/config.rs`: nuevo campo opcional `Otlp::stream_name: Option<String>`
- `src/telemetry.rs`: método `headers()` añade `stream-name: <valor>` si está definido
- `gateway.yaml.example`: ejemplo de configuración `stream_name: llm_gateway`
- `Cargo.toml` / `Cargo.lock`: dependencias OTLP actualizadas

## Cómo funciona

- OpenObserve NO deriva el stream de `service.name` (a diferencia de Grafana Loki/Jaeger)
- Sin la cabecera HTTP `stream-name`, mete TODO en el stream `default`
- Al configurar `observability.otlp.stream_name`, el gateway envía la cabecera en cada petición OTLP (logs, métricas, trazas)
- OpenObserve recibe `stream-name=llm_gateway` y crea/usa ese stream

## Variables/config

### `gateway.yaml` (sección `observability.otlp`)

```yaml
otlp:
  endpoint: "https://openobserve.territoriolinux.es"
  organization: "default"
  token_env: "OPENOBSERVE_TOKEN"
  username: "default"
  stream_name: "llm_gateway"  # ← nuevo
  signals:
    logs: true
    metrics: true
    traces: true
```

### `.env` (`~/.config/opencode/llm-gateway.env`)

- `OPENOBSERVE_TOKEN=o2oi_...` (token de INGESTA, solo escritura)
- `OPENROUTER_API_KEY=sk-or-v1-...`

## Cómo habilitar/desplegar

1. Editar `~/.config/opencode/gateway.yaml` añadiendo `stream_name: "llm_gateway"` bajo `observability.otlp`
2. Verificar `OPENOBSERVE_TOKEN` en `.env`
3. Reconstruir: `cargo build --release`
4. Copiar binario: `cp target/release/llm-gateway ~/.local/bin/`
5. Reiniciar servicio: `systemctl --user restart llm-gateway`

## Decisiones

- Campo opcional: si no se define, comportamiento anterior (sin cabecera `stream-name`, OpenObserve usa `default`)
- Cabecera enviada en logs, métricas y trazas (mismo `headers()` compartido)
- Token `o2oi_...` es solo de INGESTA; para leer (UI, API `_search`, `/api/default/streams`) hace falta login usuario o token de lectura
- Tests añadidos en `src/telemetry.rs` cubren: con/sin stream_name, con/sin username, con/sin token_env

## Follow-ups

- Verificar en UI OpenObserve que aparecen streams `gateway_catalog`, `gateway_selection`, `gateway_request` bajo `llm_gateway`
- Confirmar que métricas y trazas también usan el mismo stream
- Monitorear que no hay `ExportErrors` en logs del gateway

**PR:** #42 merged into development (commit 24ed8e6)

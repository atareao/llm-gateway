# Tasks: Upstream Error Outcome

## 1. Tests (RED)

- [x] 1.1 `src/metrics.rs`: test de `Outcome::UpstreamError.label() == "upstream_error"` y su índice.
- [x] 1.2 `src/metrics.rs`: test de `AttemptResult::UpstreamError.label() == "upstream_error"` y su índice.
- [x] 1.3 `src/proxy.rs` (unit): helper de clasificación status→outcome: `200`→`success`; `400`/`404`/`422`→`upstream_error`.
- [x] 1.4 `tests/request_event.rs`: backend mock que responde `400`; petición no-stream → evento con `outcome="upstream_error"` y `upstream_status=400`.
- [x] 1.5 `tests/metrics.rs`: backend mock que responde `400` a `stream: true` → `outcome="upstream_error"`; el cliente recibe `400`.
- [x] 1.6 `tests/metrics.rs`: backend `400` → `llm_gateway_requests_total{outcome="upstream_error"}=1` y `llm_gateway_backend_attempts_total{result="upstream_error"}=1`; `success` no sube.
- [x] 1.7 Regresión: backend `200` → `outcome="success"` sin cambios.
- [x] 1.8 `cargo test` y confirmar que los tests nuevos fallan por la razón correcta.

## 2. Implementación (GREEN)

- [x] 2.1 `src/metrics.rs`: `Outcome::UpstreamError` + label + índice; array `OUTCOMES` a 3 entradas.
- [x] 2.2 `src/metrics.rs`: `AttemptResult::UpstreamError` + label + índice; array `ATTEMPT_RESULTS` a 8 entradas.
- [x] 2.3 `src/proxy.rs`: en la rama `Ok(response)` no reintentable, calcular el resultado del intento desde `response.status()` (`2xx`→`Success`, resto→`UpstreamError`); ajustar el log (éxito vs. error de upstream).
- [x] 2.4 `src/proxy.rs`: `RequestEvent` gana `upstream_status: Option<u16>`; poblarlo en las ramas `Ok` (status de la respuesta) y `all_failed` (`None`).
- [x] 2.5 `src/proxy.rs`: `chat_completions` deriva el outcome final del status de `Ok(response)`.
- [x] 2.6 `cargo test` en verde.

## 3. Limpieza (REFACTOR)

- [x] 3.1 `cargo fmt --check`.
- [x] 3.2 `cargo clippy --all-targets -- -D warnings`.
- [x] 3.3 `cargo test` completo, sin regresiones en `tests/dynamic_routing.rs` ni `tests/stream.rs`.

## 4. Documentación y despliegue

- [x] 4.1 Documentar `upstream_error` y `upstream_status` en el doc del ledger (`README.md` y `docs/observability-ledger.md`).
- [x] 4.2 Rebuild y `systemctl --user restart llm-gateway`.
- [x] 4.3 Verificación manual: forzar un `400` de upstream y comprobar el evento y la métrica.
- [ ] 4.4 PR a `development` y `openspec archive upstream-error-outcome`.

## Verificación

- 2026-12-07: RED confirmado (4 tests de integración fallaban por `outcome=success` en un `400`).
- GREEN: `cargo test` (238 unit + todas las integraciones) en verde; `cargo clippy --all-targets -- -D warnings` sin warnings; `cargo fmt --check` OK.
- Auditoría `@rust-reviewer`: APROBADO; hallazgos menores resueltos (doc comment de `outcome`, logs condicionales, aserción de `upstream_status` nulo, `no_tool_call` en el delta).
- Verificación manual (gateway efímero + mock `400`): cliente recibe `400` con el cuerpo intacto; `llm_gateway_requests_total{outcome="upstream_error",streaming="false"}=1`; `llm_gateway_backend_attempts_total{result="upstream_error"}=1`; evento `outcome="upstream_error" upstream_status=400`.
- Desplegado en producción: binario reinstalado, servicio `active`, `healthz: ok`.

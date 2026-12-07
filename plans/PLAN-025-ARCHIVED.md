# PLAN-025 — Upstream Error Outcome

- **Issue:** https://github.com/atareao/llm-gateway/issues/73
- **Fecha:** 2026-12-07
- **Estado:** completado
- **Change de OpenSpec:** `openspec/changes/upstream-error-outcome/` (archivado)

## Objetivo

Dejar de etiquetar como `success` las respuestas de upstream no `2xx` y no reintentables que el gateway pasa tal cual al cliente. Añadir `Outcome::UpstreamError` y `AttemptResult::UpstreamError`, el campo `upstream_status` al evento `gateway_requests`, y ajustar las métricas.

## Contexto

Detectado al revisar el error `tool_choice 'none' is not supported by the toolcall model` (modelo `scaledown/toolcall:free`, 2026-12-07): el cliente recibía `400` pero el ledger lo contaba como `outcome="success"`. La rama `Ok(response)` no reintentable de `route_with_failover` (`src/proxy.rs`) registraba `AttemptResult::Success`/`Outcome::Success` sin mirar el status; `chat_completions` derivaba el outcome de `result.is_ok()`.

## Alcance

1. `src/metrics.rs`: `Outcome::UpstreamError`, `AttemptResult::UpstreamError`, arrays ampliados.
2. `src/proxy.rs`: clasificación por status en la rama no reintentable; `upstream_status` en `RequestEvent`; outcome final en `chat_completions`.
3. Tests unitarios y de integración (streaming y no-streaming, `400`; regresión `200`).
4. Doc del ledger + despliegue.

## Tareas

Ver `openspec/changes/upstream-error-outcome/tasks.md`.

## Fuera de alcance

- Reintentar `4xx` no reintentables.
- Cambiar la taxonomía de `all_failed`.
- Añadir el cuerpo del error de upstream al ledger.

## Verificación

- Completado 2026-12-07. Tests en verde (238 unit + integración), clippy limpio, fmt OK.
- Auditoría `@rust-reviewer`: aprobado; hallazgos menores resueltos.
- Verificación manual con mock `400`: `outcome=upstream_error`, `upstream_status=400`, `success` no se incrementa.
- Desplegado y verificado en producción.

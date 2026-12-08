---
# PLAN-027 — Arreglar flakiness del gauge global de blacklist en tests

- **Issue:** https://github.com/atareao/llm-gateway/issues/89
- **Change OpenSpec:** `fix-free-gate-gauge-flakiness` (skip_specs)
- **Fecha:** 2026-12-08

## Objetivo

Hacer deterministas los tests de `tests/free_gate.rs` que leen el gauge global
`llm_gateway_persistent_blacklist`, hoy flaky bajo paralelismo, sin tocar
producción.

## Contexto

- Gauge sin etiquetas ⇒ serie global del proceso; `Metrics::new` la pre-registra
  a 0 en cada gateway.
- En tests de integración no aplica el guard `BLACKLIST_GAUGE_LOCK`
  (`#[cfg(test)] pub(crate)`).
- `development` falla 8/10 con `--test-threads=2`; CI (ubuntu-latest) falla
  consistentemente. Bloquea PRs a `development`.

## Alcance

- `tests/free_gate.rs`: serializar los tests que arrancan gateway con un
  `static Mutex<()>`.

## Tareas

Ver `openspec/changes/fix-free-gate-gauge-flakiness/tasks.md`.

## Non-goals

- No cambiar la métrica ni añadir dependencias.

## Riesgos

- Serializar el binario de test lo hace algo más lento (son tests rápidos).
- Evitar re-entrada del guard (deadlock) si un helper ya lo toma.
---
---
# Change Proposal: arreglar flakiness de los tests del gauge global de blacklist

## Why

Los tests de integración de `tests/free_gate.rs` que esperan el gauge **global**
`llm_gateway_persistent_blacklist >= 1`
(`no_tool_call_marks_persistent_blacklist_and_stops_retries`,
`preseeded_blacklist_excludes_ci_model`) son **flaky bajo paralelismo**:

- El gauge no lleva etiquetas: su serie es global del proceso.
- `Metrics::new` lo pre-registra a **0** en cada arranque de gateway.
- En los tests de integración el crate se compila **sin `cfg(test)`**, así que el
  guard interno `BLACKLIST_GAUGE_LOCK` (`#[cfg(test)] pub(crate)`) no aplica.
- Cualquier test concurrente que arranque un gateway resetea el gauge a 0 y el
  lector no lo ve llegar a 1 en los 3 s de `wait_metric_min`.

Evidencia: en `development`, `cargo test --test free_gate -- --test-threads=2`
falla **8/10**; en `ubuntu-latest` (runner de CI, pocos cores) falla de forma
consistente. Bloquea el CI de cualquier PR a `development`.

Issue: #89.

## Objetivo

Que los tests de integración de `tests/free_gate.rs` sean deterministas bajo
paralelismo, sin cambiar el comportamiento de producción ni el contrato de la
métrica.

## Alcance

- Serializar el acceso al gauge global en `tests/free_gate.rs`: un `static
  Mutex<()>` de proceso tomado por **todos** los tests que arrancan un gateway
  (todos comparten el gauge global).
- Sin cambios en `src/` (producción) ni en el esquema de la métrica.

## Non-goals

- No se cambia el gauge a una serie con etiquetas.
- No se añaden dependencias nuevas (p. ej. `serial_test`).

## Impacto

- Solo `tests/free_gate.rs`. El resto de la suite no se toca.

Este change es de tooling/tests: `skip_specs: true`.
---
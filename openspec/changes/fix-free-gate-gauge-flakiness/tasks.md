---
# Tareas: fix-free-gate-gauge-flakiness

## Implementación
- [ ] 1.1 Añadir un `static Mutex<()>` (p. ej. `GAUGE_SERIAL`) y un helper `fn serial() -> MutexGuard<'static, ()>` en `tests/free_gate.rs`.
- [ ] 1.2 Tomar el guard al inicio de **todos** los tests que arrancan un gateway (para que el gauge global quede estable durante cada test).
- [ ] 1.3 Evitar deadlock: el guard debe tomarse una sola vez por test, fuera de cualquier `async` que pueda re-entrar; si un helper ya lo toma, no volver a tomarlo.

## Verificación
- [ ] 2.1 `cargo test --test free_gate -- --test-threads=2` en bucle (≥30 veces) → 0 fallos.
- [ ] 2.2 `cargo test` (suite completa, sin flags) → verde.
- [ ] 2.3 `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` limpios.

## Cierre
- [ ] 3.1 PR a `development` (gitmoji) y CI verde.
- [ ] 3.2 `openspec archive fix-free-gate-gauge-flakiness`.
- [ ] 3.3 Archivar `plans/PLAN-027.md` → `-ARCHIVED`.
---
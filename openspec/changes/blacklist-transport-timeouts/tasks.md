# Tareas: blacklist-transport-timeouts

## Implementación (TDD)
- [ ] 1.1 RED: test que reproduce el fallo — un backend dinámico que solo devuelve timeouts/errores de transporte se aparta tras el primer intento (no se vuelve a elegir en la siguiente petición hasta expirar el cooldown).
- [ ] 1.2 GREEN: en la rama `Err(SendError)` de `src/proxy.rs`, si `candidate.dynamic_cooldown` es `Some(cooldown)`, llamar a `state.discovery.blacklist().mark(&candidate.model, cooldown)`.
- [ ] 1.3 Log `tracing::warn!` con modelo, motivo y cooldown.
- [ ] 1.4 REFACTOR: limpieza sin cambio de comportamiento.

## Verificación
- [ ] 2.1 `cargo test`
- [ ] 2.2 `cargo test --test free_gate -- --test-threads=2`
- [ ] 2.3 `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` limpios.

## Cierre
- [ ] 3.1 PR a `development` (gitmoji 🐛) y CI verde.
- [ ] 3.2 `openspec archive blacklist-transport-timeouts`.
- [ ] 3.3 Archivar `plans/PLAN-028.md` → `-ARCHIVED`.
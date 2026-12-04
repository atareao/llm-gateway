# PLAN-017: Fix gate de cuota free — suspend/resume (Issue #47)

## Contexto
El gate de cuota free usaba `std::time::Instant` (monotónico) para el deadline. `Instant` no avanza durante suspend/resume del sistema, por lo que al despertar el equipo el gate seguía abierto aunque la cuota se hubiera reseteado (observado en producción: gate 5h abierto tras resume).

## Objetivo
Reemplazar `Instant` por `SystemTime` (reloj de pared) en el almacenamiento y comparación de deadlines del gate de cuota free, de modo que sobreviva a suspend/resume.

## Alcance
- `src/discovery.rs`: tipo de `free_quota_exhausted_until`, funciones `quota_deadline`, `epoch_ms_to_system_time`, `next_utc_midnight_system_time`, `open_quota_gate`, `quota_gate_open`.
- `src/proxy.rs`: `headers_show_daily_exhaustion` (usa `epoch_ms_to_system_time`).
- Tests nuevos y migración de tests existentes.

## Tareas
- [x] 1. Crear change proposal OpenSpec (`fix-quota-gate-suspend-resume`)
- [x] 2. RED: tests nuevos (SystemTime) fallan
- [x] 3. GREEN: implementación con SystemTime
- [x] 4. REFACTOR: fmt + clippy limpios
- [x] 5. 210 tests passing
- [x] 6. `openspec archive fix-quota-gate-suspend-resume`
- [ ] 7. Auditoría @rust-reviewer
- [ ] 8. Commit + PR gitflow (feature/fix-quota-gate-suspend-resume → development)
- [ ] 9. docs/quota-gate-suspend-resume.md

## Verificación
- `cargo test --all-targets`: 210 passed, 0 failed
- `cargo clippy --all-targets -- -D warnings`: 0 warnings
- `cargo fmt --all -- --check`: OK

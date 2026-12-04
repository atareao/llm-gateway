# PLAN-018: Higiene temporal del gate de cuota free (Issue #49)

## Contexto

El fix #47 (PR #48, commit `93e3ff3`) migró el gate de cuota free de `Instant` a `SystemTime` para que sobreviva a suspend/resume. `@rust-reviewer` dio PASS con hallazgos INFO: lecturas múltiples del reloj dentro del mismo cálculo y ausencia de nota sobre saltos NTP.

## Objetivo

Eliminar las micro-races de borde de medianoche leyendo el reloj una sola vez por invocación y documentar el riesgo residual de salto de reloj, sin cambiar el comportamiento del gate.

## Alcance

- `src/discovery.rs`: helpers puros `next_utc_midnight_at`, `quota_deadline_at`, `epoch_ms_to_system_time_at`; envoltorios públicos con una única lectura.
- `src/proxy.rs`: comentario NTP en `headers_show_daily_exhaustion`.
- `docs/quota-gate-clock-hygiene.md`.
- Tests deterministas con instantes fijos.

Fuera de alcance: comportamiento del gate, `MAX_QUOTA_GATE`, rotación, configuración de despliegue, `gateway.yaml`.

## Tareas

- [x] RED: 7 tests deterministas de los helpers puros (ver `openspec/changes/quota-gate-clock-hygiene/tasks.md`).
- [x] GREEN: helpers + envoltorios; 210 tests previos intactos y en verde.
- [x] REFACTOR: comentario NTP, revisión de imports, `fmt` + `clippy -D warnings`.
- [x] DOCS: `docs/quota-gate-clock-hygiene.md`.
- [ ] CIERRE: `openspec validate --strict`, `@rust-reviewer`, rama `feature/quota-gate-clock-hygiene`, PR a `development`, archivar change y plan.

## Verificación

1. `cargo test --all-targets` → 0 fallos (210 previos + nuevos).
2. `cargo clippy --all-targets -- -D warnings` → 0 warnings.
3. `cargo fmt --all -- --check` → limpio.
4. `openspec validate quota-gate-clock-hygiene --strict` → OK.
5. Auditoría `@rust-reviewer` → PASS.
6. CI Rust del PR en verde y squash merge a `development`.

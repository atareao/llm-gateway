# Tasks: add-free-gate-lite

## RED — tests que fallan primero

- [ ] T1 Unit `src/free_gate.rs`: suelo excluye puntuados bajos, conserva `idx >= min_index`
- [ ] T2 Unit `src/free_gate.rs`: no puntuados pasan por defecto; excluidos con `exclude_unscored: true`
- [ ] T3 Unit `src/free_gate.rs`: `bypass` exime del suelo
- [ ] T4 Unit `src/free_gate.rs`: ordenación idx desc, no puntuados al final, desempate por preferencia, estable
- [ ] T5 Unit `src/free_gate.rs`: escalera anti-desierto emite `quality_gate_relaxed`
- [ ] T6 Unit `src/free_gate.rs`: catálogo sin idx → gate inactivo
- [ ] T7 Config `src/config.rs` o `tests/config.rs`: defaults 30/false/[] y error con `min_index` fuera de 0..=100
- [ ] T8 Integración `tests/free_gate_lite.rs`: ruta completa — elegido = idx máximo; métrica con reason correcta; failover en orden

## GREEN — implementación mínima

- [ ] T9 `FreeQualityGate` en `src/config.rs` (struct, serde defaults, validación)
- [ ] T10 `apply_free_quality_gate` + ordenación en `src/free_gate.rs`
- [ ] T11 Cableado en `src/proxy.rs` (ruta `openrouter_free`)
- [ ] T12 `gateway.yaml.example` + `docs/free-gate-lite.md`

## REFACTOR — limpieza y verificación

- [ ] T13 `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --all-targets` verdes + `openspec validate add-free-gate-lite --strict` OK

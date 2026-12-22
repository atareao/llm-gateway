# Tasks: add-free-gate-lite

## RED — tests que fallan primero

- [x] T1 Unit `src/free_gate.rs`: suelo excluye puntuados bajos, conserva `idx >= min_index`
- [x] T2 Unit `src/free_gate.rs`: no puntuados pasan por defecto; excluidos con `exclude_unscored: true`
- [x] T3 Unit `src/free_gate.rs`: `bypass` exime del suelo
- [x] T4 Unit `src/free_gate.rs`: ordenación idx desc, no puntuados al final, desempate por preferencia, estable
- [x] T5 Unit `src/free_gate.rs`: escalera anti-desierto emite `quality_gate_relaxed`
- [x] T6 Unit `src/free_gate.rs`: catálogo sin idx → gate inactivo
- [x] T7 Config `src/config.rs` o `tests/config.rs`: defaults 30/false/[] y error con `min_index` fuera de 0..=100
- [x] T8 Integración `tests/free_gate_lite.rs`: ruta completa — elegido = idx máximo; métrica con reason correcta; failover en orden

## GREEN — implementación mínima

- [x] T9 `FreeQualityGate` en `src/config.rs` (struct, serde defaults, validación)
- [x] T10 `apply_free_quality_gate` + ordenación en `src/free_gate.rs`
- [x] T11 Cableado en `src/proxy.rs` (ruta `openrouter_free`)
- [x] T12 `gateway.yaml.example` + `docs/free-gate-lite.md`

## REFACTOR — limpieza y verificación

- [x] T13 `cargo fmt` + `cargo clippy -- -D warnings` + `cargo test --all-targets` verdes + `openspec validate add-free-gate-lite --strict` OK

## Notas de desviación (aceptadas)

- T1–T7: implementados como tests de integración en `tests/free_gate_lite.rs`
  (en vez de unit tests en `src/free_gate.rs`); cubren la misma semántica.
- T11: el cableado quedó en `src/discovery.rs` (`expand_free`), no en
  `src/proxy.rs`: la ruta CI de proxy opera sobre `ProviderModel`, que no trae
  benchmarks/idx; la expansión del catálogo OpenRouter free es la de
  discovery.rs. En proxy el gate degradaría a inactivo (documentado en
  `docs/free-gate-lite.md`).
- T8: test en el test-mod de `discovery.rs` sobre `Registry::expand` (ruta
  completa de selección); la métrica de exclusiones se verifica por revisión,
  no aserta.

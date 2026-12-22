# Tasks: Quality Gate Data-Driven para el Tier Paid

## TDD Tasks

### RED Phase - Write Failing Tests
- [ ] **Test 1**: Unit - umbrales: clamp(P25, min_absolute, max_absolute) para idx y blend
- [ ] **Test 2**: Unit - bypass exime del suelo idx y de unscored, pero NO del techo blend
- [ ] **Test 3**: Unit - escalera anti-desierto: orden ① idx→min_absolute, ② blend→max_absolute, ③ unscored
- [ ] **Test 4**: Integration - modelo con idx bajo el suelo se excluye (reason=quality_index)
- [ ] **Test 5**: Integration - modelo sobre el techo de blend se excluye (reason=blend_cap), incluso en bypass
- [ ] **Test 6**: Integration - modelo sin índice se excluye (reason=unscored); con bypass entra
- [ ] **Test 7**: Integration - pool vacío activa la escalera (reason=quality_gate_relaxed), nunca 429/502
- [ ] **Test 8**: Integration - catálogo sin campo coding_agent_index: gate inactivo, no filtra
- [ ] Run tests and confirm they fail (RED)

### GREEN Phase - Minimal Implementation
- [ ] `src/config.rs`: struct `QualityGate` con defaults y validación
- [ ] `src/discovery.rs`: parseo de `benchmarks.artificial_analysis.coding_agent_index`
- [ ] `src/classify.rs`: filtro del pool paid + recálculo periódico de percentiles + escalera
- [ ] `src/metrics.rs`: labels `reason` nuevos
- [ ] Run tests and confirm they pass (GREEN)
- [ ] Run `cargo clippy --all-targets -- -D warnings`
- [ ] Run `cargo fmt --all -- --check`

### REFACTOR Phase
- [ ] Review code for clarity and consistency
- [ ] Run full test suite: `cargo test --all-targets`
- [ ] Verify no regressions

### CONSOLIDATE
- [ ] Create `docs/quality-gate-paid-tier.md`
- [ ] Add `quality_gate` example to `gateway.yaml.example`
- [ ] Update `tasks.md` with completion status
- [ ] Run `openspec validate add-quality-gate-paid-tier --strict`
- [ ] Run `openspec archive add-quality-gate-paid-tier`
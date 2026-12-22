# Tasks: Quality Gate Data-Driven para el Tier Paid

## TDD Tasks

### RED Phase - Write Failing Tests
- [ ] **Test 1**: Unit - umbrales: clamp(P25, min_absolute, max_absolute) para idx y blend
- [ ] **Test 2**: Unit - bypass exime del suelo idx y de unscored, pero NO del techo blend
- [ ] **Test 2b**: Unit - entrada de `bypass` como glob: `qwen/qwen4-*` cubre `qwen/qwen4-35b-a3b`; un glob sin coincidencias no falla
- [ ] **Test 3**: Unit - escalera anti-desierto: orden ① idx→min_absolute, ② blend→max_absolute, ③ unscored; no resucita ids en `overrides.exclude`
- [ ] **Test 4**: Unit - config con `discovery.allow` presente: carga OK, patrones ignorados, aviso de deprecación
- [ ] **Test 5**: Integration - modelo con idx bajo el suelo se excluye (reason=quality_index)
- [ ] **Test 6**: Integration - modelo sobre el techo de blend se excluye (reason=blend_cap), incluso en bypass
- [ ] **Test 7**: Integration - modelo sin índice se excluye (reason=unscored); con bypass entra
- [ ] **Test 8**: Integration - id en `overrides.exclude` queda fuera aun con bypass y con la escalera activa (reason=exclude_override)
- [ ] **Test 9**: Integration - pool vacío activa la escalera (reason=quality_gate_relaxed), nunca 429/502
- [ ] **Test 10**: Integration - catálogo sin campo coding_agent_index: gate inactivo, no filtra
- [ ] Run tests and confirm they fail (RED)

### GREEN Phase - Minimal Implementation
- [ ] `src/config.rs`: struct `QualityGate` con defaults y validación; campo `allow` deprecado (se acepta e ignora con aviso); `bypass` como glob patterns
- [ ] `src/discovery.rs`: parseo de `benchmarks.artificial_analysis.coding_agent_index`; retirada de la lógica de allow en paid
- [ ] `src/classify.rs`: filtro del pool paid + recálculo periódico de percentiles + escalera + precedencia exclude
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
- [ ] Update `gateway.yaml.example`: quitar `allow`, añadir `quality_gate` (con comentario de migración)
- [ ] Update `tasks.md` with completion status
- [ ] Run `openspec validate add-quality-gate-paid-tier --strict`
- [ ] Run `openspec archive add-quality-gate-paid-tier`
# TDD Checklist for provider-cost-markup (PLAN-030)

## RED (Tests that must fail first)
- [x] Config: `openrouter_paid_without_cost_markup_defaults_to_20_percent`
- [x] Config: `openrouter_free_defaults_to_20_percent`
- [x] Config: `cheaperinference_defaults_to_zero_markup`
- [x] Config: `static_defaults_to_zero_markup`
- [x] Config: `explicit_cost_markup_overrides_kind_default`
- [x] Config: `negative_cost_markup_is_rejected` y `non_finite_cost_markup_is_rejected` (error de config)
- [x] Classify: `effective_blend_price_scales_raw_blend`
- [x] Classify: `effective_blend_price_with_zero_markup_equals_raw`
- [x] Classify: `classify_paid_applies_cost_markup_to_ordering` (verificar escenario b)
- [x] Classify: `classify_paid_free_model_keeps_zero_effective_blend`
- [x] Discovery: `blend_of_applies_markup_of_its_backend`
- [x] Discovery: `reselect_compares_effective_blends` (verificar escenario b)
- [x] Discovery: Regresión: `change_kind_of` sigue clasificando con blend crudo.
- [x] Providers: `arbitration_prefers_cheaper_effective_cost_across_providers` (verificar escenario b)
- [x] Providers: `arbitration_with_zero_markup_keeps_raw_order` (verificar escenario c/d)
- [x] Providers: Regresión: candidatos sin campo nuevo compilan con `cost_markup: 0.0`.

## GREEN (Minimal Implementation)
- [x] `src/config.rs`: Implementar `cost_markup`, `DEFAULT_OPENROUTER_COST_MARKUP`, `BackendKind::default_cost_markup()`, `Backend::effective_cost_markup()`, validación.
- [x] `src/classify.rs`: Implementar `effective_blend_price`, `PaidContext` con `cost_markup` (compatibilidad `new`), uso en `classify_paid`.
- [x] `src/discovery.rs`: Implementar `blend_of` con markup; construir `PaidContext` con markup del entry; comparación de reselección con blends efectivos.
- [x] `src/providers/mod.rs`: Implementar `cost_markup` en `ArbitrationCandidate`, `blend()` efectivo, rellenado desde `effective_cost_markup()`.
- [x] Verificación: `cargo test` en verde, `cargo check`, sin warnings nuevos.

## REFACTOR
- [x] `cargo fmt`, `cargo clippy -- -D warnings` en verde.
- [x] Auditoría: Revisar call sites con `rg` para asegurar que `blend_price` y `blend()` solo se usan en su forma cruda, y el factor se aplica una sola vez en cada punto de comparación (Discovery, Classify, Providers).
- [x] Actualizar documentación en `docs/provider-cost-markup.md`.

## Cierre
- [x] Crear `docs/provider-cost-markup.md` (qué es, ficheros implicados, cómo funciona, defaults, decisiones, follow-ups).
- [x] Auditoría: `@rust-reviewer` sobre el diff.
- [x] Archivar: `openspec archive provider-cost-markup`.
- [x] Actualizar plan: `plans/PLAN-030-ARCHIVED.md`.
- [x] Actualizar `HANDOFF.md` (issue #98 cerrado, #97 pendiente).
- [x] PR a `development` vía `gh` (gitflow).

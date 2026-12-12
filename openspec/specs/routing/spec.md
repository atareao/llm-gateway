# routing Specification

## Purpose
TBD - created by archiving change provider-cost-markup. Update Purpose after archive.

## Requirements

### Requirement: blend_price se mantiene cruda
The system SHALL keep `blend_price(pricing)` as a pure catalog function (`0.75*prompt + 0.25*completion`, missing/non-numeric = 0) with no markup applied.

#### Scenario: blend_price no depende del markup
- **WHEN** `blend_price` is computed for a pricing entry
- **THEN** the result depends only on catalog pricing, not on any provider markup

### Requirement: effective_blend_price escala por markup
The system SHALL provide `effective_blend_price(pricing, cost_markup) = blend_price(pricing) * (1.0 + cost_markup)` for routing/selection comparisons only (never for billing).

#### Scenario: Escalado con markup 20 percent
- **WHEN** raw blend is `0.4375` and `cost_markup` is `0.20`
- **THEN** effective blend is `0.525` (0.4375 * 1.2)

#### Scenario: Markup cero equivale a crudo
- **WHEN** `cost_markup` is `0.0`
- **THEN** effective blend equals raw `blend_price`

### Requirement: PaidContext transporta cost_markup
The system SHALL add a `cost_markup: f64` field to `PaidContext`; `PaidContext::new(min_context, allow)` SHALL default `cost_markup` to `0.0` to preserve existing callers, and a constructor accepting markup SHALL be provided.

#### Scenario: Compatibilidad de new
- **WHEN** `PaidContext::new(min_context, allow)` is used
- **THEN** `cost_markup` is `0.0`

### Requirement: classify_paid ordena por blend efectivo
The system SHALL order candidates in `classify_paid` by `effective_blend_price` (ascending), keeping tie-breakers `context_length` desc then `id` asc, and SHALL keep eligibility rules unchanged (price 0 remains ineligible for paid tier).

#### Scenario: Mismo backend mismo markup orden inalterado
- **WHEN** two eligible models from the same backend are compared
- **THEN** their relative order is identical to raw-blend ordering (both scaled by the same factor)

#### Scenario: Modelo free sigue con blend efectivo cero
- **WHEN** a model has raw price 0 and markup is 0.20
- **THEN** its effective blend is 0 and it remains ineligible for the paid tier

### Requirement: Selección cross-provider usa coste efectivo
The system SHALL apply the source backend markup when comparing candidates across providers in routing selection (discovery reselection and arbitration in `providers/mod.rs`), so real observed cost drives the decision.

#### Scenario: OpenRouter pierde frente a CheaperInference por sobrecoste
- **WHEN** an OpenRouter candidate has raw blend 1.0 (effective 1.2 with markup 0.20) and a CheaperInference candidate has raw blend 1.1 (effective 1.1 with markup 0.0) in the same comparable group
- **THEN** the CheaperInference candidate is ranked/selected ahead of the OpenRouter candidate

#### Scenario: Precios listados iguales gana el sin markup
- **WHEN** two candidates have identical raw blend but one is OpenRouter (markup 0.20) and the other is CheaperInference (markup 0.0)
- **THEN** the CheaperInference candidate is ranked ahead

#### Scenario: Markup explícito cero en OpenRouter restaura crudo
- **WHEN** an OpenRouter backend sets `cost_markup: 0.0` explicitly
- **THEN** its candidates compare using raw blend as before

### Requirement: Reselección en discovery compara blends efectivos por backend
The system SHALL compute reselection comparisons in `discovery.rs` (`blend_of` / `relative_price_improvement` vs `min_price_delta`) using the effective blend of each side with its own backend markup.

#### Scenario: Reselección cambia por coste efectivo
- **WHEN** current model is OpenRouter raw 1.0 (effective 1.2) and candidate is CheaperInference raw 1.1 (effective 1.1) and `min_price_delta` is the default
- **THEN** reselection treats the candidate as cheaper in effective terms and may select it (subject to normal reselection rules)

### Requirement: Sin cambios en billing métricas ni eventos de catálogo
The system SHALL NOT apply markup to budget accumulation (`src/budget.rs`), to `llm_gateway_cost_usd` / metrics / response-reported cost, nor to catalog price-change detection (`blend_parts`/`change_kind_of` in `src/discovery.rs`).

#### Scenario: Budget registra coste real sin markup
- **WHEN** a remote request completes with a known provider cost
- **THEN** `accumulate`/metrics record that real cost, not a marked-up value

#### Scenario: Eventos gateway_catalog usan blend crudo
- **WHEN** a catalog price change is detected
- **THEN** `change_kind_of` classifies it using raw `blend_parts`, unaffected by cost_markup

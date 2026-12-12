# config Specification

## Purpose
TBD - created by archiving change provider-cost-markup. Update Purpose after archive.

## Requirements

### Requirement: Contrato Backend.cost_markup
The system SHALL add `cost_markup: Option<f64>` (annotated `#[serde(default)]`) to `Backend` in `src/config.rs` to distinguish an absent value from an explicit `0.0`.

#### Scenario: Ausente usa el default del kind
- **WHEN** `cost_markup` is `None` (field absent in config)
- **THEN** the effective markup is the default of the backend `BackendKind`

#### Scenario: Cero explícito se respeta
- **WHEN** `cost_markup` is `Some(0.0)` on an `openrouter_paid` backend
- **THEN** the effective markup is `0.0` (not the OpenRouter default)

### Requirement: Contrato defaults por proveedor
The system SHALL define `DEFAULT_OPENROUTER_COST_MARKUP = 0.20` and `BackendKind::default_cost_markup()` returning `0.20` for `OpenrouterFree|OpenrouterPaid` and `0.0` for `CheaperInference|Static`.

#### Scenario: OpenRouter default 20 percent
- **WHEN** an `openrouter_paid` (or `openrouter_free`) backend has no `cost_markup`
- **THEN** `effective_cost_markup()` returns `0.20`

#### Scenario: CheaperInference default 0 percent
- **WHEN** a `cheaperinference` backend has no `cost_markup`
- **THEN** `effective_cost_markup()` returns `0.0`

#### Scenario: Static default 0 percent
- **WHEN** a `static` backend has no `cost_markup`
- **THEN** `effective_cost_markup()` returns `0.0`

### Requirement: Contrato Backend.effective_cost_markup
The system SHALL expose `Backend::effective_cost_markup()` that returns the explicit `cost_markup` when present, otherwise `kind.default_cost_markup()`.

#### Scenario: Explícito gana sobre el default
- **WHEN** `cost_markup` is `Some(0.35)` on an OpenRouter backend
- **THEN** `effective_cost_markup()` returns `0.35`

### Requirement: Validación de config de cost_markup
The system SHALL reject config load when a present `cost_markup` is not finite, is less than `0.0`, or is greater than `10.0`, producing a clear configuration error.

#### Scenario: Markup negativo rechazado
- **WHEN** `cost_markup` is `-0.1`
- **THEN** config loading fails with a configuration error naming the invalid field

#### Scenario: Markup no finito rechazado
- **WHEN** `cost_markup` is `NaN` or infinite
- **THEN** config loading fails with a configuration error

#### Scenario: Markup extremo rechazado
- **WHEN** `cost_markup` is greater than `10.0`
- **THEN** config loading fails with a configuration error naming the invalid field

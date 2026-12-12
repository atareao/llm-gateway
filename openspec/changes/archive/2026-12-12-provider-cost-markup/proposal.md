# Intent
Los costes reales de OpenRouter llevan un sobrecoste efectivo ~20% no reflejado en la selección de proveedor. Este markup debe aplicarse solo en la comparación/selección/routing para asegurar que el gateway elige el proveedor más económico en coste real, no solo en precio de catálogo.

# Scope
Implementar un markup de coste por proveedor en la lógica de selección y arbitraje:
- OpenRouter: +20% por defecto (factor 1.20).
- CheaperInference y Static: +0% por defecto (factor 1.0).
- El markup es configurable por backend en `config.yaml`, donde un valor explícito (incluido 0.0) anula el valor por defecto del `BackendKind`.

# Non-Goals
- Sin cambios en precios de catálogo (`blend_price` crudo).
- Sin cambios en presupuesto/billing (`src/budget.rs`, `src/metrics.rs`).
- Sin cambios en eventos de catálogo (`gateway_catalog`, `blend_parts`/`blend_parts`).
- Sin cambios en la API externa del gateway.

# Impact
- `src/config.rs`: Nuevo campo `cost_markup: Option<f64>` en `Backend` y lógica de defaults/validación.
- `src/classify.rs`: Nueva función `effective_blend_price` y `PaidContext` con `cost_markup`; `classify_paid` usa el blend efectivo.
- `src/discovery.rs`: Reselección compara blends efectivos de cada backend.
- `src/providers/mod.rs`: `ArbitrationCandidate` lleva `cost_markup`; `blend()` usa el blend efectivo.
- Archivos afectados: `config.rs`, `classify.rs`, `discovery.rs`, `providers/mod.rs`.

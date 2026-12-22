# Change Proposal: Quality Gate Data-Driven para el Tier Paid

## Why

El backend `openrouter_paid` elige modelo por una `discovery.allow` manual (lista curada de globs) que envejece sola: requiere edición humana cada vez que el mercado de modelos y precios cambia. OpenRouter publica desde finales de 2026 el índice `coding_agent_index` (benchmark de Artificial Analysis) en `benchmarks.artificial_analysis.coding_agent_index` de `GET /api/v1/models`, y una columna ordenable en su tabla de modelos. Con datos reales (2026-12-22: 36 modelos regulares puntuados; idx P25≈38, máx 60; blend 0.75·pin+0.25·pout P25=0.200 $/M) se acordó sustituir la lista manual por un gate data-driven recalculado del propio catálogo. Decisión adicional acordada con el usuario: **`discovery.allow` queda eliminada como criterio de elegibilidad** — el gate es el curador único del tier paid.

## What Changes

- **BREAKING (config)**: el requisito «Lista curada de modelos de pago (`discovery.allow`)» se ELIMINA. El campo `discovery.allow` queda **deprecado**: la config que lo contenga SHALL seguir cargando (compatibilidad hacia atrás) con los patrones ignorados y un aviso en logs (`allow deprecada: ignorada; el quality_gate curadorea el tier paid`). Ya no aporta candidatos ni errores de validación.
- **MODIFICADO** el requisito «Backend de pago dinámico `openrouter_paid`»: la elegibilidad ya no exige coincidir con `allow`; ahora pasa por el `quality_gate` (más las reglas vigentes de tool-calling, precio positivo, `min_context` y exclusión de `:batch`).
- Nuevo bloque de configuración `quality_gate` por backend `openrouter_paid`: `index.min_percentile`/`min_absolute`/`max_absolute`, `blend.max_percentile`/`min_absolute`/`max_absolute`, `recompute_interval_ms`, `exclude_unscored`, `bypass`.
- Suelo de idx = clamp(P25 del catálogo puntuado, min_absolute=30, max_absolute=55); techo de blend = clamp(P25, min_absolute=0.05, max_absolute=0.50). Recálculo cada `recompute_interval_ms` (default 24 h).
- `exclude_unscored: true` por defecto en paid: sin `coding_agent_index` no es elegible, salvo `bypass`.
- `bypass`:                        # patrones glob; exime SOLO de idx, nunca de blend
  - "qwen/qwen4-*"
  - "deepseek/deepseek-v4-flash*"
  - "inclusionai/ling-3.1-flash"
  - "tencent/hy4-flash"
  - "nvidia/nemotron-3.5-lightning"
  - "qwen/qwen3.7-flash"
  - "thinkingmachines/inkling-2-mini"
- Precedencia de descalificación: `discovery.overrides.exclude` vence a todo, incluido `bypass` y la escalera anti-desierto (la escalera jamás resucita un excluido).
- Escalera anti-desierto si el pool elegible queda vacío: ① suelo idx→min_absolute, ② techo blend→max_absolute, ③ admitir sin-puntuar más barato. Nunca 429/502 por gate.
- Degradación: si el catálogo no trae puntuaciones (campo ausente/retirado), el gate queda inactivo y no filtra.
- Métricas de exclusión con `reason`: `quality_index`, `blend_cap`, `unscored`, `quality_gate_bypass`, `quality_gate_relaxed`, `exclude_override`.
- No cambia la selección del tier free ni de backends estáticos/locales.
- Tests unit (clamps, escalera, bypass, allow deprecada) e integración (exclusiones, pool vacío, sin campo, exclude vence a bypass).
- Doc `docs/quality-gate-paid-tier.md` y ejemplo en `gateway.yaml.example` (sin `allow`, con `quality_gate`).
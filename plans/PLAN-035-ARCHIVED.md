# PLAN-035: Quality gate data-driven para el tier paid (idx AA + techo blend)

## Estado
**Pendiente** (2026-12-22).

## Issue de entrada
- GitHub: #108 (`✨ feat(routing): quality gate data-driven para el tier paid (idx AA + techo blend)`)

## Contexto
- El backend `openrouter_paid` elige hoy por `discovery.allow` manual (globs), que envejece sola.
- OpenRouter publica `benchmarks.artificial_analysis.coding_agent_index` en `GET /api/v1/models` (65/~230 modelos puntuados; 36 regulares con precio).
- Datos 2026-12-22: idx P25≈38, máx 60; blend (`0.75·pin+0.25·pout`, $/M) P25=0.200, mediana 2.710.
- Decisiones acordadas: umbrales percentil 25 recalculados con clamps; bypass que exime SOLO de idx (jamás de blend) y admite glob patterns; `discovery.allow` deprecada (gate = curador único); `overrides.exclude` vence a todo; escalera anti-desierto; degradación si falta el campo.

## Objetivos
1. [ ] Gate de calidad en la expansión/clasificación del backend `openrouter_paid`: `quality_gate` por backend en la config.
2. [ ] Suelo idx = clamp(P25 del catálogo, min_absolute=30, max_absolute=55); techo blend = clamp(P25, min_absolute=0.05, max_absolute=0.50); recálculo cada `recompute_interval_ms` (default 24h).
3. [ ] `exclude_unscored: true` (default en paid): sin índice = no elegible, salvo `bypass`.
4. [ ] `bypass`: lista de PATRONES GLOB (misma semántica que la antigua allow) que eximen del suelo idx y de la exclusión unscored; el techo de blend SIEMPRE aplica. Lista inicial: `qwen/qwen4-*`, `deepseek/deepseek-v4-flash*`, `inclusionai/ling-3.1-flash`, `tencent/hy4-flash`, `nvidia/nemotron-3.5-lightning`, `qwen/qwen3.7-flash`, `thinkingmachines/inkling-2-mini`.
5. [ ] Escalera anti-desierto si el pool elegible queda vacío: ① suelo idx→min_absolute, ② techo blend→max_absolute, ③ admitir sin-puntuar más barato. Nunca 429/502 por gate.
6. [ ] Precedencia: `discovery.overrides.exclude` vence a todo, incluido bypass y la escalera anti-desierto (reason=exclude_override).
7. [ ] Degradación: candidatos sin campo `coding_agent_index` y catálogo sin puntuaciones → gate inactivo (no filtrar), metricado.
8. [ ] Métricas de exclusión con `reason`: `quality_index`, `blend_cap`, `unscored`, `quality_gate_bypass`, `quality_gate_relaxed`, `exclude_override`.
9. [ ] `discovery.allow` DEPRECADO: se elimina como criterio de elegibilidad (el gate es el curador único); las configs que lo contengan siguen cargando con patrones ignorados + aviso de deprecación.
10. [ ] Doc `docs/quality-gate-paid-tier.md` + ejemplo en `gateway.yaml.example` (sin `allow`, con `quality_gate`).

## Alcance / No-objetivos
- **En alcance**: `src/discovery.rs` (parser del campo benchmark; retirada de la lógica de allow en paid), `src/classify.rs` (criterio de elegibilidad/orden paid + escalera + precedencia), `src/config.rs` (tipo `QualityGate`; deprecación de `allow`; `bypass` como glob patterns), `src/metrics.rs`, `src/proxy.rs` si la expansión toca ahí, tests nuevos, `gateway.yaml.example`, doc.
- **Fuera de alcance**: cambiar la selección del tier free o de backends estáticos/locales; cambiar `min_price_delta`/pegajosidad.

## Ficheros implicados
- `src/config.rs` — struct `QualityGate` (percentiles, clamps, intervalo, exclude_unscored, bypass) con defaults y validación; deprecación de `allow`; `bypass` como glob patterns.
- `src/discovery.rs` — parseo de `benchmarks.artificial_analysis.coding_agent_index` en `ModelEntry`; retirada de la lógica de `allow` en paid.
- `src/classify.rs` — filtro/orden del pool paid con el gate + escalera + precedencia.
- `src/metrics.rs` — labels `reason` nuevos.
- `tests/` — unit (clamp, escalera, bypass glob, exclude>bypass, allow deprecada) + integración (pool vacío, sin campo, blend-cap con bypass).
- `gateway.yaml.example`, `docs/quality-gate-paid-tier.md`.

## Tareas (TDD)
1. [ ] RED: tests de config (defaults/validación, allow deprecada), de umbrales (clamp P25), de bypass (idx sí / blend no; glob), de escalera anti-desierto, de exclude > bypass, de integración paid (excluye idx bajo, excluye sobre techo, bypass entra, pool vacío relaja, sin campo no filtra).
2. [ ] GREEN: implementación mínima hasta verde (`cargo test` + `cargo check`).
3. [ ] REFACTOR: `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`.
4. [ ] Docs + ejemplo de config.
5. [ ] Auditoría `@rust-reviewer`.
6. [ ] Archivar: `openspec archive` y renombrar a `plans/PLAN-035-ARCHIVED.md` al cerrar.

## Riesgos / Preguntas abiertas
- El índice es nuevo (AA lo puede renombrar/retirar) → degradación obligatoria si falta el campo.
- La P25 depende de la población puntuada; con pocos modelos el percentil es ruidoso → los clamps acotan.
- `:batch`/`:tee`/`:free` quedan fuera del gate (solo variantes regulares del catálogo paid).
- `thinkingmachines/inkling-2-mini` es una apuesta sin historial agéntico conocido: se retirará a `exclude` si no rinde. `minimax/minimax-m3.*-flash` queda fuera del bypass (blend 0.262 > techo efectivo).
- Los aliases `~modelo` del catálogo quedan fuera del gate/discovery paid para no duplicar familias.
# PLAN-036 — free-gate-lite: suelo de calidad y ordenación por idx en openrouter_free

- **Issue:** #111
- **Rama:** `feature/free-gate-lite` (desde `development`)
- **Change OpenSpec:** `add-free-gate-lite`
- **Fecha:** 2026-12-22

## Objetivo

La ruta `openrouter_free` hoy no filtra ni ordena candidatos por calidad. Añadir un gate lite data-driven:

1. **Suelo duro de `coding_agent_index`**: los puntuados con `idx < min_index` (default 30) se excluyen, salvo `bypass`.
2. **Ordenación por calidad**: candidatos puntuados primero, por `idx` descendente; los no puntuados al final; desempate con el `order_by_preference` existente (caching/salud/latencia) de `src/free_gate.rs`.

Diseño "lite" deliberado: suelo absoluto estático (sin P25 ni recálculo periódico, a diferencia del gate paid), y los modelos no puntuados NO se excluyen por defecto (el scoring free es escaso: hoy solo `z-ai/glm-5.3:free` está puntuado).

## Fuera de alcance

- Techo de coste/blend (no aplica a free).
- Bypass dinámico guiado por métricas.
- Limpieza de excludes zombie en la config viva (`particle-ai/particle-1:free`, `stealth/tinsel-alpha`): tarea operativa aparte, no parte de este PR.

## Diseño técnico

### Config (nuevo bloque opcional `free_quality_gate` en backends `openrouter_free`, hermano del `quality_gate` paid en `src/config.rs`)

| Campo | Tipo | Default | Validación |
|---|---|---|---|
| `min_index` | entero | 30 | 0..=100, fuera de rango = error de config |
| `exclude_unscored` | bool | false | — |
| `bypass` | lista de globs | [] | exime SOLO del suelo de idx |

Sin `recompute_interval_ms` ni percentiles: el suelo es estático.

### Semántica (tras los filtros vigentes de la ruta free: tool-calling, precio cero, `overrides.exclude`, blacklist persistente; antes de la selección)

1. Puntuado con `idx < min_index` y sin `bypass` → excluido; métrica `llm_gateway_candidate_exclusions_total{reason="quality_index"}` (se reutiliza el vocabulario de reasons del gate paid vía `record_candidate_exclusion`).
2. `exclude_unscored: true` → no puntuados excluidos con reason `unscored`. Default false: los no puntuados siempre pasan.
3. Ordenación: clave primaria `idx` descendente (no puntuados al final), clave secundaria el `order_by_preference` existente. Ordenación estable.
4. Escalera anti-desierto (paso único): si el gate vacía el pool (solo posible con `exclude_unscored: true` y todos los puntuados bajo el suelo), se admiten bajo-suelo + no puntuados ordenados por idx desc; warning en log; métrica reason `quality_gate_relaxed`. El gate NUNCA produce 429/502.
5. Degradación: si el catálogo no trae ningún `coding_agent_index`, el gate queda inactivo (sin exclusiones ni ordenación por idx; se aplica solo el `order_by_preference` actual).
6. `discovery.overrides.exclude` vence a todo (ya se registra aguas arriba como `config_exclude`).

### Ficheros implicados

- `src/config.rs`: struct `FreeQualityGate` + serde defaults + validación.
- `src/free_gate.rs`: función pura `apply_free_quality_gate` (evaluación + ordenación) reutilizando `ModelEntry::coding_agent_index()` de `src/discovery.rs`; constantes de reason nuevas solo si hiciera falta (reutilizar strings `quality_index`, `unscored`, `quality_gate_relaxed`).
- `src/proxy.rs`: cableado en la expansión/selección de la ruta `openrouter_free`.
- `gateway.yaml.example`: documentación del bloque.
- `docs/free-gate-lite.md`: doc de la feature.
- Tests: unitarios en `src/free_gate.rs` e integración nueva `tests/free_gate_lite.rs`.

## Tareas TDD (red → green → refactor)

### RED (tests que fallan primero)

- [ ] T1 Unit: puntuado bajo el suelo excluido; `idx >= min_index` conservado.
- [ ] T2 Unit: no puntuados pasan por defecto; excluidos con `exclude_unscored: true`.
- [ ] T3 Unit: glob en `bypass` exime del suelo (y solo del suelo).
- [ ] T4 Unit: ordenación idx desc, no puntuados al final, desempate por preferencia existente; estable.
- [ ] T5 Unit: escalera anti-desierto — pool vacío tras el gate → admite y emite `quality_gate_relaxed`.
- [ ] T6 Unit: degradación — catálogo sin idx → gate inactivo, cero exclusiones.
- [ ] T7 Config: parseo de `free_quality_gate`, defaults (30/false/[]) y error si `min_index` fuera de 0..=100.
- [ ] T8 Integración `tests/free_gate_lite.rs`: ruta free completa — el elegido es el puntuado de idx máximo; la métrica de exclusión se emite con reason correcta; failover respeta el orden.

### GREEN (implementación mínima)

- [ ] T9 `FreeQualityGate` en `src/config.rs` (struct, defaults, validación).
- [ ] T10 `apply_free_quality_gate` + ordenación en `src/free_gate.rs`.
- [ ] T11 Cableado en `src/proxy.rs` (ruta `openrouter_free`).
- [ ] T12 `gateway.yaml.example` + `docs/free-gate-lite.md`.

### REFACTOR

- [ ] T13 `cargo fmt`, `cargo clippy -- -D warnings`, suite completa verde (`cargo test --all-targets`), `openspec validate add-free-gate-lite --strict`.

## Cierre

- PR `feature/free-gate-lite` → `development` (gitflow + gitmoji: ✨ feat).
- Archivar change OpenSpec y renombrar este plan a `PLAN-036-ARCHIVED.md`.
- Actualizar `HANDOFF.md`.

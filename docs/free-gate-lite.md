# Gate de calidad lite del tier free (`free_quality_gate`)

**Issue:** #111 · **Change OpenSpec:** `add-free-gate-lite` · **Plan:** `plans/PLAN-036.md`

## Qué es

Suelo duro de `coding_agent_index` (benchmark Artificial Analysis, fuente de
verdad `benchmarks.artificial_analysis.coding_agent_index` del catálogo de
OpenRouter) aplicado a la expansión de candidatos del backend `openrouter_free`,
más ordenación del failover por índice descendente. A propósito **lite**: sin
percentiles, sin recálculo periódico y sin blend de precio (eso ya existe en el
gate paid `quality_gate` para `openrouter_paid`).

## Ficheros implicados

| Fichero | Rol |
|---|---|
| `src/config.rs` | `FreeQualityGate` + defaults; `validate_free_quality_gate` (0..=100) |
| `src/free_gate.rs` | `apply_free_quality_gate`, `QualityGateOutcome`, razones `quality_index`/`unscored`/`quality_gate_relaxed` |
| `src/discovery.rs` | Campo `DynamicBackend.free_quality_gate`; aplicación en `expand_free` tras `order_by_preference`; T8 |
| `src/classify.rs` | `glob_matches` pasa a `pub(crate)` (reuso para `bypass`) |
| `tests/free_gate_lite.rs` | Tests T1–T7 (integración) |
| `gateway.yaml.example` | Bloque comentado de ejemplo |

## Cómo funciona

Sobre los candidatos ya elegibles y ordenados por preferencia (gate free
existente, change `add-dynamic-free-gate`):

1. **Degradación:** si el catálogo no trae ningún `coding_agent_index`, el gate
   queda inactivo y la selección sigue el comportamiento free previo.
2. **Suelo:** modelos puntuados con `idx < min_index` se excluyen con reason
   `quality_index`, salvo que su id case con un glob de `bypass` (que exime SOLO
   del suelo, nunca de otra cosa).
3. **Sin puntuación:** con `exclude_unscored: true` se excluyen con reason
   `unscored`; por defecto (`false`) se conservan, porque el scoring free es
   escaso y excluirlos vaciaría el pool.
4. **Ordenación:** `kept` se ordena por idx descendente, **estable**: a igualdad
   de idx (y los no puntuados al final) se conserva el orden de entrada
   (= preferencias vigentes).
5. **Escalera anti-desierto:** si el pool resultante queda vacío (única forma:
   `exclude_unscored: true` sin elegibles), se admiten los excluidos ordenados
   por idx descendente y se registra una exclusión con reason
   `quality_gate_relaxed`. El gate nunca provoca 429/502 por sí solo (doble
   barrera: la escalera interna + guarda en `expand_free`).

Las exclusiones alimentan la métrica existente
`llm_gateway_candidate_exclusions_total{route=…, reason=…}`. `discovery.overrides.exclude`
(coincidencia exacta) tiene prioridad: se evalúa antes y no hay forma de
reentrar por `bypass`.

## Config

```yaml
route:
  - name: code
    backend:
      - kind: openrouter_free
        discovery:
          free_quality_gate:
            min_index: 30           # rango 0..=100, default 30
            exclude_unscored: false # default
            bypass: ["z-ai/*"]      # opcional
```

Sin el bloque se aplican los defaults (30 / false / []). `min_index` fuera de
0..=100 hace fallar la carga de la config con error `config:`.

## Cómo habilitarlo

Añadir el bloque `free_quality_gate` a la `discovery:` de un backend
`openrouter_free` y recargar. El resto de backends (paid, estáticos) ignoran el
bloque.

## Decisiones

- **Estático sobre dinámico:** el scoring free es escaso (casi todo el catálogo
  free va sin idx), así que un gate por percentiles (como el paid) vaciaría el
  pool; el suelo absoluto es predecible y reversible.
- **`exclude_unscored: false` por defecto:** coherente con lo anterior.
- **Solo `discovery.rs`:** la ruta CheaperInference de `proxy.rs` opera sobre
  `ProviderModel`, que no trae benchmarks; si algún día se cablea ahí, el gate
  degradaría a inactivo hasta que el catálogo aporte idx.

## Follow-ups

- Exponer `coding_agent_index` en `ProviderModel` si se quiere el gate en la
  ruta CheaperInference.
- Métrica de distribución de idx observados en producción para calibrar
  `min_index` (hoy, 30 por defecto sin datos).

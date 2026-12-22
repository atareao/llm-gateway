# Quality gate data-driven para el tier paid (`openrouter_paid`)

## Qué es

Gate de calidad **data-driven** que cura el pool de candidatos del backend dinámico de pago `openrouter_paid`. Sustituye la lista manual `discovery.allow` (patrones glob mantenidos a mano) por un filtro automático basado en señales del catálogo de OpenRouter: el índice `coding_agent_index` (Artificial Analysis) y el precio blend (`0.75·prompt + 0.25·completion`, USD/Mtokens).

El gate solo actúa sobre backends `kind: openrouter_paid`. Los backends `openrouter_free`, los estáticos y los locales no se ven afectados.

Change OpenSpec: `openspec/changes/add-quality-gate-paid-tier/` (spec: `openspec/changes/add-quality-gate-paid-tier/specs/gateway/spec.md`).

## Motivación

La lista `allow` envejecía sola: cada cambio de mercado (nuevos modelos, retiradas, cambios de precio/calidad) exigía editar `gateway.yaml` a mano. El gate calcula umbrales desde el propio catálogo y se recalcula periódicamente, manteniendo el pool paid curado sin intervención manual, con bypass explícito para familias nuevas aún sin puntuación.

## Ficheros implicados

- `src/classify.rs` — `classify_paid_detailed` / `classify_paid`, `PaidGateReason`, `PaidGateOutcome`, escalera anti-desierto, bypass y precedencia de `exclude`.
- `src/discovery.rs` — expansión del backend paid (`expand_paid`), parseo de `benchmarks.artificial_analysis.coding_agent_index` (`ModelEntry::coding_agent_index`), materialización de métricas de exclusión por `reason`.
- `src/config.rs` — bloque `QualityGate` (`index`, `blend`, `recompute_interval_ms`, `exclude_unscored`, `bypass`) y deprecación de `allow`.
- `src/metrics.rs` — `llm_gateway_candidate_exclusions_total{reason=...}`.
- `tests/quality_gate_paid.rs` — integración del gate (mix scored/unscored, blend cap, bypass, exclude>escalera, escalera, gate inactivo).
- `tests/classify.rs` (unit) y `src/classify.rs` (unit) — cobertura unitaria del clasificador.

## Configuración (`quality_gate`)

Bloque opcional dentro de `discovery` de un backend `openrouter_paid`. Todos los campos tienen default; si se omite el bloque se usan los defaults.

```yaml
discovery:
  refresh_interval_ms: 300000
  min_context: 32768
  quality_gate:
    index:
      min_percentile: 25      # percentil usado como suelo (informativo; el cálculo usa P25)
      min_absolute: 30        # clamp inferior del suelo efectivo
      max_absolute: 55        # clamp superior del suelo efectivo
    blend:
      max_percentile: 25      # percentil usado para el techo (informativo)
      min_absolute: 0.05      # clamp inferior del techo efectivo ($/Mtokens)
      max_absolute: 0.50      # clamp superior del techo efectivo ($/Mtokens)
    recompute_interval_ms: 86400000  # recálculo de percentiles (24 h)
    exclude_unscored: true    # sin coding_agent_index => excluido (salvo bypass)
    bypass:                   # globs que eximen de idx/unscored (NUNCA del blend cap)
      - "qwen/qwen4-*"
      - "deepseek/deepseek-v4-flash*"
      - "inclusionai/ling-3.1-flash"
      - "tencent/hy4-flash"
      - "nvidia/nemotron-3.5-lightning"
      - "qwen/qwen3.7-flash"
      - "thinkingmachines/inkling-2-mini"
```

Defaults (`QualityGate::default()`): `index.min_percentile=25`, `index.min_absolute=30`, `index.max_absolute=55`, `blend.max_percentile=25`, `blend.min_absolute=0.05`, `blend.max_absolute=0.50`, `recompute_interval_ms=86400000` (24 h), `exclude_unscored=true`, `bypass=[]`.

## Semántica

### Elegibilidad estructural (previa al gate)

Un modelo entra al pool base solo si: precio estrictamente positivo (`pricing.prompt > 0` o `pricing.completion > 0`), soporta tool-calling (`tools` + `tool_choice`), `context_length >= min_context`, no es `:batch`, su id no contiene `~`, y NO está en `discovery.overrides.exclude`. Los excluidos por override se registran como `exclude_override` (precedencia máxima).

### Suelo de índice (calidad)

- Se calcula el P25 de `coding_agent_index` sobre candidatos puntuados **regulares** (se excluyen ids terminados en `:free`, `:batch`, `:tee` o que contengan `~`) de la misma población base.
- Suelo efectivo = `clamp(P25_idx, index.min_absolute, index.max_absolute)`.
- Un modelo puntuado con `idx < suelo efectivo` se excluye con `reason="quality_index"`.

### Techo de blend (precio)

- `blend = 0.75·prompt + 0.25·completion` (USD/Mtokens). El blend efectivo de selección escala por `cost_markup` del backend: `blend_efectivo = blend * (1 + cost_markup)`.
- El techo se calcula como P25 de los blends efectivos de la **misma población** (candidatos regulares puntuados): `techo = clamp(P25_blend, blend.min_absolute, blend.max_absolute)`.
- Un modelo con blend efectivo > techo efectivo se excluye con `reason="blend_cap"`. El techo de blend se aplica **siempre**, incluso a modelos en bypass.

### Bypass

- Patrones glob (`*` = cero o más caracteres) sobre el id. Un id en `bypass` queda exento del suelo de índice y de la exclusión por `unscored`.
- **El techo de blend SIEMPRE aplica**, también a los bypass (un bypass caro se excluye por `blend_cap`).
- `exclude_override` vence a bypass (y a todo lo demás).

### Precedencia

`exclude_override` > bypass > escalera. Un id en `discovery.overrides.exclude` jamás se admite, ni por bypass ni por relajación de la escalera.

### Escalera anti-desierto

Si tras aplicar el gate el pool queda vacío (pero hay candidatos estructuralmente elegibles), se relaja en orden hasta obtener candidatos:

1. **Paso 1**: suelo de índice → `index.min_absolute` (techo de blend se mantiene).
2. **Paso 2**: techo de blend → `blend.max_absolute` (suelo ya en mínimo).
3. **Paso 3**: admitir modelos sin puntuar (`unscored`) que pasen el techo de blend. Interpretación: se admiten **todos** los unscored que cumplen el cap (no se selecciona uno solo); el orden final (blend ascendente) garantiza que el más barato de ellos se elija primero.

Cada relajación registra `reason="quality_gate_relaxed"`. Si aun así no hay candidatos (caso extremo, **StepNone**), se devuelve el pool base estructural completo como último recurso (todos los estructuralmente elegibles; nunca se vacía el pool). En StepNone no se cuentan como exclusiones los modelos admitidos por este resorte — solo las exclusiones reales (`exclude_override`, y las razones de gate de los pasos que sí excluyeron). El gate **nunca** vacía la ruta ni provoca 429/502 por sí mismo.

### Degradación (catálogo sin puntuaciones)

Si **ningún** candidato estructuralmente elegible tiene `coding_agent_index` (campo ausente/retirado en todo el catálogo), el gate queda **inactivo**: no filtra por idx/unscored ni por blend, admite todo lo estructuralmente elegible y lo ordena por blend (comportamiento equivalente al previo, sin curación por calidad). Se registra la degradación (log/métrica). No se aplican los pasos de escalera (`ladder_step=0`, `gate_inactive=true`).

### Orden final

Candidatos admitidos ordenados por blend efectivo ascendente, desempate por `context_length` descendente y luego `id` ascendente. La selección es pegajosa (no round-robin) según la lógica existente del backend paid.

## Métricas y razones (`reason`)

Contador: `llm_gateway_candidate_exclusions_total{reason=...}`.

| reason | Significado |
|---|---|
| `quality_index` | Índice `coding_agent_index` por debajo del suelo efectivo. |
| `blend_cap` | Blend efectivo por encima del techo efectivo. |
| `unscored` | Sin `coding_agent_index` y `exclude_unscored: true` (sin bypass). |
| `quality_gate_bypass` | Admitido por bypass (exime idx/unscored; el blend ya pasó). |
| `quality_gate_relaxed` | Admitido por relajación de la escalera anti-desierto. |
| `exclude_override` | Excluido por `discovery.overrides.exclude` (precedencia máxima). |

Los modelos admitidos sin circunstancia especial no generan serie de exclusión (solo se registran bypass/relajación/exclusiones).

## Migración desde `allow` (deprecada)

- `discovery.allow` queda **deprecada**: la config que aún la contenga **sigue cargando** (no es error), pero los patrones se **ignoran** y el gateway emite un aviso de deprecación en logs.
- La curación pasa a ser responsabilidad exclusiva de `quality_gate` (+ `discovery.overrides.exclude` para exclusiones puntuales).
- Para migrar: eliminar `allow` de cada backend `openrouter_paid` y declarar el bloque `quality_gate` (o confiar en los defaults). Ver `gateway.yaml.example`.

## Lo que NO afecta

- Tier free (`openrouter_free`), sus filtros, blacklist y gate de cuota.
- Backends estáticos y locales.
- Rutas/aliases y el orden de failover entre backends (solo cambia qué candidatos aporta el paid dinámico).

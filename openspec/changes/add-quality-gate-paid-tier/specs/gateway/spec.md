# Delta de Especificación: add-quality-gate-paid-tier

## ADDED Requirements

### Requirement: Gate de calidad data-driven del tier paid

El backend `openrouter_paid` SHALL filtrar sus candidatos con un gate de calidad configurado por `quality_gate`: un suelo de índice (`index`) y un techo de precio blend (`blend`), ambos calculados como el percentil indicado del catálogo de candidatos puntuados y acotados por sus valores absolutos (`clamp(P, min_absolute, max_absolute)`), recalculados cada `recompute_interval_ms` (por defecto 24 h). El blend SHALL calcularse como `0.75·precio_prompt + 0.25·precio_completion` por millón de tokens, con la misma fórmula que la clasificación existing. Con `exclude_unscored: true` (default), un candidato sin `coding_agent_index` SHALL ser no elegible salvo que su id esté en `bypass`.

**Scenarios:**

#### Scenario: Modelo elegible pasa el gate
- **GIVEN** un candidato `openrouter_paid` con idx ≥ suelo efectivo y blend ≤ techo efectivo
- **WHEN** se expande el backend dinámico
- **THEN** el candidato es elegible y compite por selección

#### Scenario: Índice por debajo del suelo
- **GIVEN** un candidato puntuado con idx por debajo del suelo efectivo (clamp(P25, 30, 55))
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="quality_index"`
- **AND** no se contacta con ese modelo

#### Scenario: Precio por encima del techo
- **GIVEN** un candidato con blend por encima del techo efectivo (clamp(P25, 0.05, 0.50) $/M)
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="blend_cap"`

#### Scenario: Bypass exime de idx pero nunca de blend
- **GIVEN** un id en `quality_gate.bypass` sin `coding_agent_index`
- **WHEN** su blend cumple el techo
- **THEN** el candidato es elegible con `reason="quality_gate_bypass"` registrado
- **AND** si su blend SUPERARA el techo, se excluiría igualmente con `reason="blend_cap"`

#### Scenario: Sin puntuación excluido
- **GIVEN** `exclude_unscored: true` y un candidato sin `coding_agent_index` fuera de `bypass`
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="unscored"`

#### Scenario: Escalera anti-desierto
- **GIVEN** que el filtro deja el pool de candidatos vacío
- **WHEN** se expande el backend
- **THEN** se relaja en orden: ① suelo idx→`min_absolute`, ② techo blend→`max_absolute`, ③ admitir sin-puntuar más barato
- **AND** cada paso registra `reason="quality_gate_relaxed"`
- **AND** el gateway NUNCA responde 429/502 por el gate

#### Scenario: Catálogo sin puntuaciones
- **GIVEN** que el catálogo OpenRouter no trae `coding_agent_index` para ningún candidato (campo ausente o retirado)
- **WHEN** se expande el backend
- **THEN** el gate queda inactivo y no filtra a nadie
- **AND** se registra la degradación en métricas/logs

#### Scenario: Recálculo periódico de umbrales
- **GIVEN** `recompute_interval_ms: 86400000`
- **WHEN** transcurre el intervalo
- **THEN** los percentiles (y por tanto los umbrales efectivos) se recalculan del catálogo vigente
- **AND** entre recalculos los umbrales son estables

#### Scenario: El gate solo afecta al tier paid
- **GIVEN** backends `openrouter_free`, estáticos o locales en la misma configuración
- **WHEN** se sirve una petición por esas rutas
- **THEN** el gate de calidad no los filtra ni los reordena
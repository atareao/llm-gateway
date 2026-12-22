# Delta de Especificación: add-quality-gate-paid-tier

## MODIFIED Requirements

### Requirement: Backend de pago dinámico `openrouter_paid`

El gateway SHALL soportar un backend dinámico de pago declarado con `kind: openrouter_paid`, que reutiliza el catálogo descubierto por `GET {base_url}/models` (con su TTL y su caché compartida por `base_url`) para proponer modelos de pago.

Para ser elegible, un modelo SHALL: pasar el `quality_gate` del backend (ver el requisito «Gate de calidad data-driven del tier paid»); soportar tool-calling (declarar `tools` y `tool_choice` en `supported_parameters`); tener precio estrictamente positivo (`pricing.prompt > 0` o `pricing.completion > 0`), lo que SHALL excluir el tier free; tener `context_length >= min_context`; no ser un modelo `:batch`; y no estar descalificado por `discovery.overrides.exclude` de su perfil.

La condición de elegibilidad que exigía coincidir con `discovery.allow` SHALL eliminarse: el gate de calidad es el único criterio de curación del catálogo paid.

El gateway SHALL ordenar los elegibles por precio ascendente usando `blend = 0.75 · pricing.prompt + 0.25 · pricing.completion`, con desempate por `context_length` descendente y `id` ascendente. El primer candidato SHALL ser el modelo elegido y el resto SHALL ser el orden de failover. El backend `openrouter_paid` SHALL NOT aplicar rotación round-robin en ningún caso.

**Scenarios:**

#### Scenario: Orden por precio ascendente
- **GIVEN** dos modelos elegibles con `blend` 0.0484 y 0.0872
- **WHEN** se expande el backend de pago
- **THEN** el primero de la lista es el de `blend` 0.0484
- **AND** el segundo es el de `blend` 0.0872

#### Scenario: Excluye el tier free
- **GIVEN** un modelo que pasa el `quality_gate` pero tiene `pricing.prompt = 0` y `pricing.completion = 0`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Exige tool-calling y contexto mínimo
- **GIVEN** un modelo que pasa el `quality_gate` pero no declara `tools` o cuyo `context_length` es inferior a `min_context`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Sin coincidencias con la lista curada
- **GIVEN** que ni el `quality_gate` ni `bypass` dejan ningún candidato elegible en el catálogo (p. ej. ningún modelo paid declara tool-calling), agotada la escalera anti-desierto
- **WHEN** se expande el backend de pago
- **THEN** aporta cero candidatos
- **AND** la ruta continúa con el siguiente backend declarado (el `static` final si existe)

#### Scenario: Sin rotación entre expansiones
- **GIVEN** un backend de pago con varios modelos elegibles
- **WHEN** se expande dos veces seguidas
- **THEN** el primer candidato es el mismo en ambas expansiones

#### Scenario: Config con `allow` presente sigue cargando
- **GIVEN** una configuración con `discovery.allow` y patrones glob
- **WHEN** se carga la configuración
- **THEN** la carga NO falla por `allow`
- **AND** los patrones se ignoran (el backend aporta candidatos curados por el `quality_gate`)
- **AND** se registra un aviso de deprecación

## REMOVED Requirements

### Requirement: Lista curada de modelos de pago (`discovery.allow`)

**Reason**: El `quality_gate` data-driven (percentiles recalculados del catálogo con `bypass` explícito) es ahora el único criterio de curación del tier paid; la lista manual de globs envejecía sola y exigía edición humana ante cada cambio de mercado.
**Migration**: Eliminar las claves `allow` de cada backend `openrouter_paid` en `gateway.yaml` y declarar el bloque `quality_gate`. Las configs existentes con `allow` siguen cargando (campo deprecado, ignorado con aviso) hasta su limpieza.

## ADDED Requirements

### Requirement: Gate de calidad data-driven del tier paid

El backend `openrouter_paid` SHALL filtrar sus candidatos con un gate de calidad configurado por `quality_gate`: un suelo de índice (`index`) y un techo de precio blend (`blend`), ambos calculados como el percentil indicado del catálogo de candidatos puntuados y acotados por sus valores absolutos (`clamp(P, min_absolute, max_absolute)`), recalculados cada `recompute_interval_ms` (por defecto 24 h). El blend SHALL calcularse como `0.75·precio_prompt + 0.25·precio_completion` por millón de tokens, con la misma fórmula que la clasificación existing. Con `exclude_unscored: true` (default), un candidato sin `coding_agent_index` SHALL ser no elegible salvo que su id esté en `bypass`.

Los ids listados en `discovery.overrides.exclude` del perfil SHALL quedar descalificados con precedence máxima: el `bypass` y la escalera anti-desierto SHALL NOT resucitarlos.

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

#### Scenario: Bypass por glob de familia
- **GIVEN** `quality_gate.bypass` con el patrón `qwen/qwen4-*`
- **WHEN** el catálogo contiene `qwen/qwen4-35b-a3b` sin `coding_agent_index` y con blend dentro del techo
- **THEN** el candidato es elegible con `reason="quality_gate_bypass"` registrado

#### Scenario: Sin puntuación excluido
- **GIVEN** `exclude_unscored: true` y un candidato sin `coding_agent_index` fuera de `bypass`
- **WHEN** se expande el backend
- **THEN** el candidato se excluye con `reason="unscored"`

#### Scenario: Exclude vence a bypass y a la escalera
- **GIVEN** un id en `quality_gate.bypass` y también en `discovery.overrides.exclude` del perfil
- **WHEN** se expande el backend, incluso con la escalera anti-desierto activa
- **THEN** el candidato queda excluido con `reason="exclude_override"`

#### Scenario: Escalera anti-desierto
- **GIVEN** que el filtro deja el pool de candidatos vacío
- **WHEN** se expande el backend
- **THEN** se relaja en orden: ① suelo idx→`min_absolute`, ② techo blend→`max_absolute`, ③ admitir sin-puntuar más barato
- **AND** cada paso registra `reason="quality_gate_relaxed"`
- **AND** el gateway NUNCA responde 429/502 por el gate

#### Scenario: StepNone - último recurso que admite a todos los estructurales
- **GIVEN** que la escalera anti-desierto ha agotado todos los pasos (0→1→2→3) y el pool sigue vacío
- **WHEN** se expande el backend
- **THEN** se devuelven todos los modelos estructuralmente elegibles (aunque no tengan `coding_agent_index`) con `reason=quality_gate_relaxed`
- **AND** el pool nunca queda vacío si hay candidatos estructurales (StepNone es el resorte final)
- **AND** los modelos admitidos vía StepNone NO se cuentan como exclusiones en `llm_gateway_candidate_exclusions_total`; solo los modelos realmente excluidos con su motivo `quality_index`, `blend_cap`, `unscored` o `exclude_override` se registran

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
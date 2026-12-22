# Delta de Especificación: add-free-gate-lite

## ADDED Requirements

### Requirement: Gate de calidad lite del tier free

El gateway SHALL aplicar a los candidatos del backend `openrouter_free` un gate de calidad lite configurable mediante el bloque opcional `free_quality_gate`, con campos `min_index` (entero, default 30, válido en 0..=100), `exclude_unscored` (booleano, default false) y `bypass` (lista de patrones glob, default vacía). Un valor de `min_index` fuera de 0..=100 SHALL producir un error de validación de configuración.

Tras los filtros vigentes de la ruta (tool-calling, precio cero, `discovery.overrides.exclude`, blacklist persistente), un candidato puntuado (con `coding_agent_index` del catálogo) cuyo índice sea menor que `min_index` SHALL excluirse salvo que su identificador coincida con un patrón de `bypass`; la exclusión SHALL registrarse en `llm_gateway_candidate_exclusions_total` con `reason="quality_index"`. Con `exclude_unscored: true`, un candidato sin `coding_agent_index` SHALL excluirse con `reason="unscored"`; con el default false los candidatos no puntuados SHALL conservarse siempre. `discovery.overrides.exclude` SHALL vencer a todo el gate.

Los candidatos elegibles SHALL ordenarse por `coding_agent_index` descendente —los no puntuados SHALL situarse al final— con desempate por las preferencias del gate free dinámico (implicit-caching, salud reciente, latencia), de forma estable. El primer candidato SHALL ser el modelo elegido y el resto el orden de failover.

Si el gate dejara el pool de candidatos vacío (única forma: `exclude_unscored: true` sin candidatos elegibles), el gateway SHALL admitir los candidatos excluidos ordenados por `coding_agent_index` descendente, con los no puntuados al final, registrando la exclusión relajada con `reason="quality_gate_relaxed"`. El gate SHALL NOT provocar 429/502 por sí solo.

Si el catálogo no contiene ningún `coding_agent_index`, el gate SHALL quedar inactivo: sin exclusiones por suelo y sin ordenación por índice, conservando la ruta free su comportamiento previo.

**Scenarios:**

#### Scenario: Suelo duro excluye puntuados bajos
- **GIVEN** un backend `openrouter_free` con `free_quality_gate.min_index: 40`
- **WHEN** el catálogo contiene un puntuado con `coding_agent_index: 25` y otro con `55`
- **THEN** el de índice 25 queda excluido con reason `quality_index` y el de índice 55 es elegible

#### Scenario: No puntuados pasan por defecto
- **GIVEN** un backend `openrouter_free` con `free_quality_gate` declarado y `exclude_unscored` ausente
- **WHEN** el catálogo contiene modelos sin `coding_agent_index`
- **THEN** esos modelos siguen siendo elegibles

#### Scenario: exclude_unscored excluye sin puntuación
- **GIVEN** un backend `openrouter_free` con `exclude_unscored: true`
- **WHEN** el catálogo contiene modelos sin `coding_agent_index`
- **THEN** esos modelos se excluyen con reason `unscored`

#### Scenario: Bypass exime del suelo
- **GIVEN** un backend `openrouter_free` con `min_index: 40` y `bypass: ["z-ai/*"]`
- **WHEN** `z-ai/glm-5.3:free` tiene `coding_agent_index: 10`
- **THEN** ese modelo es elegible pese a estar bajo el suelo

#### Scenario: Ordenación por índice descendente
- **GIVEN** un pool con puntuados de índices 70, 45 y 30 más modelos no puntuados
- **WHEN** se resuelve la ruta
- **THEN** el orden de failover es 70, 45, 30 y después los no puntuados según las preferencias vigentes

#### Scenario: Escalera anti-desierto
- **GIVEN** un backend `openrouter_free` con `exclude_unscored: true` y un catálogo donde todos los puntuados están bajo el suelo y no hay no puntuados elegibles
- **WHEN** se resuelve la ruta
- **THEN** el gateway admite los excluidos ordenados por índice descendente, emite `quality_gate_relaxed` y nunca devuelve 429/502 por el gate

#### Scenario: Degradación sin puntuaciones
- **GIVEN** un catálogo free sin ningún `coding_agent_index`
- **WHEN** se resuelve la ruta
- **THEN** el gate queda inactivo y la selección sigue el comportamiento free previo

#### Scenario: Defaults del bloque
- **GIVEN** un backend `openrouter_free` sin bloque `free_quality_gate`
- **WHEN** se valida la configuración
- **THEN** se aplican `min_index: 30`, `exclude_unscored: false` y `bypass` vacía

#### Scenario: min_index inválido
- **GIVEN** un backend `openrouter_free` con `min_index: 150`
- **WHEN** se valida la configuración
- **THEN** la validación falla con un error que nombra el campo y el rango válido

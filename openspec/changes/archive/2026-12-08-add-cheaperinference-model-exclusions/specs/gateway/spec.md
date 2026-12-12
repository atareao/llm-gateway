# Delta de Especificación: add-cheaperinference-model-exclusions

## ADDED Requirements

### Requirement: Exclusión manual de modelos en el backend CheaperInference

El backend `kind: cheaperinference` SHALL aplicar la lista
`discovery.overrides.exclude` al expandir su catálogo: todo modelo cuyo `id`
coincida **exactamente** con una entrada de la lista SHALL NOT ser candidato. Los
modelos excluidos SHALL contar con el motivo `config_exclude` en las métricas de
exclusión de candidatos.

#### Scenario: modelo excluido no es candidato
- Given un backend `cheaperinference` con `discovery.overrides.exclude: ["beam-contributor"]`
- When el catálogo de CI ofrece `beam-contributor` y otros modelos elegibles
- Then `beam-contributor` no aparece entre los candidatos del backend
- And se incrementa la métrica de exclusión con motivo `config_exclude`

#### Scenario: exclusión ausente o vacía no descarta nada
- Given un backend `cheaperinference` sin `discovery.overrides` (o con `exclude` vacío)
- When se expande su catálogo
- Then todos los modelos elegibles permanecen como candidatos

#### Scenario: la exclusión es por backend, no global
- Given un `exclude` con un id en el backend `cheaperinference`
- When el mismo id aparece en un backend OpenRouter
- Then el backend OpenRouter no se ve afectado por esa lista

#### Scenario: coincidencia exacta, no por patrón
- Given `discovery.overrides.exclude: ["beam"]`
- When el catálogo ofrece `beam-contributor`
- Then `beam-contributor` NO se excluye (la coincidencia es exacta)

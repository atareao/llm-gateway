# Delta de Especificación: dedup-openrouter-aliases

## ADDED Requirements

### Requirement: Deduplicación de alias de catálogo por identidad canónica

El gateway SHALL definir la identidad canónica de una entrada del catálogo dinámico como su campo `canonical_slug` cuando esté presente y no vacío, y como su propio `id` en caso contrario. Al expandir el catálogo (tier free, tier de pago y listado `/v1/models`), el gateway SHALL producir como mucho un candidato por identidad canónica, conservando un representante estable: la entrada cuyo `id` coincida con el `canonical_slug` si existe; en su defecto, la primera por orden de catálogo. Entradas con identidades canónicas distintas SHALL permanecer como candidatos independientes.

#### Scenario: Dos alias del mismo modelo producen un candidato
- Given un catálogo con `z-ai/glm-flash-latest` y `z-ai/glm-5.3-flash` que comparten el mismo `canonical_slug`
- When se expande el catálogo
- Then solo uno de los dos aparece como candidato
- And el representante es la entrada cuyo `id` coincide con el `canonical_slug`

#### Scenario: Modelos distintos no se deduplican
- Given un catálogo con dos modelos de `canonical_slug` distinto
- When se expande el catálogo
- Then ambos aparecen como candidatos

#### Scenario: Sin canonical_slug se usa el id
- Given una entrada del catálogo sin `canonical_slug`
- When se expande el catálogo
- Then su identidad canónica es su `id`
- And el comportamiento no cambia respecto a no deduplicar por equivalencia

#### Scenario: El dedup es determinista entre refrescos
- Given un catálogo con alias equivalentes
- When se expande varias veces con el mismo catálogo
- Then el representante elegido es siempre el mismo

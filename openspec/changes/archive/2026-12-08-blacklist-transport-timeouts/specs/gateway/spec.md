# Delta de Especificación: blacklist-transport-timeouts

## ADDED Requirements

### Requirement: Blacklist transitoria de modelos dinámicos ante fallos de transporte

Cuando un intento contra un candidato de backend dinámico (aquel con un cooldown de blacklist configurado) termina en un error de transporte o en un vencimiento del guard de primer byte, el gateway SHALL marcar el modelo en la blacklist transitoria global con el cooldown configurado del candidato. La marca SHALL ser transitoria: al expirar el cooldown el modelo vuelve a ser elegible. Los backends estáticos (sin cooldown dinámico) SHALL NOT verse afectados.

#### Scenario: first_byte_timeout marca el modelo dinámico
- Given un backend dinámico con `discovery.blacklist_cooldown_ms` configurado
- When un intento contra su modelo vence el guard de primer byte (`FirstByteTimeout`)
- Then el modelo se marca en la blacklist transitoria con el cooldown configurado
- And en la siguiente selección el modelo queda apartado

#### Scenario: error de transporte marca el modelo dinámico
- Given un backend dinámico con cooldown configurado
- When un intento contra su modelo falla con un error de transporte
- Then el modelo se marca en la blacklist transitoria con el cooldown configurado

#### Scenario: la blacklist es transitoria
- Given un modelo dinámico marcado por un fallo de transporte con cooldown C
- When transcurre el cooldown C
- Then el modelo vuelve a ser elegible en la selección

#### Scenario: un backend estático no se marca
- Given un backend estático (sin cooldown dinámico)
- When un intento contra él falla con un error de transporte o un timeout de primer byte
- Then no se marca ningún modelo en la blacklist transitoria por ese intento
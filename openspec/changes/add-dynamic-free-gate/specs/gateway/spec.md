# Delta de Especificación: add-dynamic-free-gate

## ADDED Requirements

### Requirement: Tier free por proveedor

Un candidato SHALL considerarse de tier free si su catálogo lo marca (`is_free`
en CheaperInference; precio `0` en ambos precios en OpenRouter). El tier SHALL
ser propiedad del candidato, no del backend. Un proveedor SHALL considerarse
«con free» si su catálogo expone al menos un modelo free elegible.

#### Scenario: candidato free del catálogo
- Given un catálogo con un modelo `is_free: true`
- When se expande ese backend
- Then el candidato resultante tiene tier free

#### Scenario: candidato paid
- Given un catálogo con un modelo de precio distinto de 0
- When se expande ese backend
- Then el candidato resultante tiene tier paid

### Requirement: Prioridad explícita de proveedores free

El gateway SHALL aceptar una config con una lista ordenada de proveedores
(`free_priority`) que fija el orden de consumo del tier free, independiente del
orden de los backends en la ruta. Un proveedor de la lista sin backend
configurado en la ruta SHALL ignorarse. Un backend free no listado SHALL
consumirse después de los listados (orden de config como desempate).

#### Scenario: orden por prioridad
- Given `free_priority: [openrouter, cheaperinference]`
- When ambos proveedores ofrecen el mismo modelo canónico en free
- Then el candidato free de openrouter se prefiere antes que el de cheaperinference

#### Scenario: proveedor no configurado
- Given `free_priority: [openrouter, cheaperinference]` y una ruta sin backend cheaperinference
- When se expande la ruta
- Then cheaperinference se ignora sin error

### Requirement: Gate de cuota por proveedor

El gateway SHALL mantener un gate de cuota free **por proveedor** (no global):
cada proveedor con endpoint de cuota expone su propio estado de agotamiento. Un
proveedor sin endpoint de cuota SHALL NOT agotarse por cuota. Al agotarse el free
de un proveedor, sus candidatos free SHALL excluirse y la selección SHALL
continuar con el siguiente proveedor de `free_priority`.

#### Scenario: agotamiento del primer proveedor
- Given `free_priority: [openrouter, cheaperinference]` y la cuota free de openrouter agotada
- When llega una petición
- Then se usan los candidatos free de cheaperinference

#### Scenario: proveedor sin endpoint de cuota
- Given cheaperinference sin endpoint de cuota free
- When llegan peticiones
- Then sus candidatos free nunca se excluyen por cuota

#### Scenario: varios proveedores agotados
- Given todos los proveedores de `free_priority` con cuota free agotada
- When llega una petición
- Then se usa el tier paid

### Requirement: Salto a pago solo con todo el free agotado

El gateway SHALL usar un candidato paid para un modelo canónico solo si ningún
proveedor de `free_priority` ofrece ese modelo en free con cuota disponible.

#### Scenario: free disponible en un proveedor posterior
- Given cuota free de openrouter agotada y cheaperinference ofrece el modelo en free
- When llega una petición para ese modelo
- Then se sirve desde el free de cheaperinference, no desde paid

#### Scenario: ningún free ofrece el modelo
- Given ningún proveedor free ofrece el modelo canónico pedido
- When llega la petición
- Then se usa el tier paid

### Requirement: Blacklist persistente por características

El gateway SHALL mantener una blacklist persistente en disco de modelos que no
cumplen las funcionalidades/características exigidas. La clave SHALL ser
`proveedor + modelo`. Un modelo en la blacklist persistente SHALL excluirse de
futuras selecciones hasta su limpieza manual. Esta blacklist SHALL ser
independiente de la blacklist transitoria por cooldown (429/5xx), que conserva su
comportamiento.

#### Scenario: modelo marcado por capacidad incumplida
- Given una petición que exige `tool_use` y un modelo que no lo cumple
- When se selecciona y falla esa capacidad
- Then el modelo se añade a la blacklist persistente con clave proveedor+modelo

#### Scenario: exclusión persistente tras reinicio
- Given un modelo en la blacklist persistente
- When el gateway se reinicia
- Then el modelo sigue excluido

#### Scenario: cooldown transitorio no persiste
- Given un modelo marcado por cooldown 429
- When el gateway se reinicia
- Then el modelo no está en la blacklist persistente

### Requirement: Observabilidad del gate y la blacklist

El gateway SHALL exponer métricas del estado del gate por proveedor (cuota
restante y saltos por agotamiento, etiquetadas por proveedor) y el tamaño de la
blacklist persistente. SHALL registrar el evento de salto de proveedor free.

#### Scenario: métrica de saltos por proveedor
- Given la cuota free de openrouter agotada
- When se atiende una petición saltando al siguiente proveedor
- Then se incrementa el contador de saltos etiquetado con openrouter

#### Scenario: tamaño de blacklist persistente
- Given N modelos en la blacklist persistente
- When se consulta /metrics
- Then el gauge de tamaño de blacklist persistente reporta N

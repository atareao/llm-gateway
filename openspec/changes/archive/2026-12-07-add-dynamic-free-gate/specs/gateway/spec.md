# Delta de Especificación: add-dynamic-free-gate

## ADDED Requirements

### Requirement: Elegibilidad por criterios globales

El gateway SHALL aplicar un conjunto de **criterios de elegibilidad
configurables a TODOS los candidatos** (free y paid, de todos los proveedores).
Un candidato que incumpla cualquier criterio de exclusión SHALL NOT
seleccionarse. Los criterios SHALL poder definirse a nivel global con override
por ruta.

Criterios de exclusión:
- `capabilities`: subconjunto de `{text, tool_use, streaming, structured_output,
  reasoning}`. El modelo SHALL declararlas todas. `text` SHALL ser implícito por
  defecto (excluye `speech`/`transcription`).
- `min_context`: tokens de contexto mínimo declarado; por defecto `128000`; el
  modelo SHALL declarar `context_length >= min_context`.
- `exclude_unstable`: por defecto `false`; si `true`, excluye ids inestables
  (`*-alpha`, `*-beta`, `*-preview`, `*-experimental`).
- Precio conocido obligatorio: un precio desconocido (`∞`) SHALL excluir al
  candidato. Un tier free SHALL exigir precio `0` estricto en ambos precios.

#### Scenario: solo texto
- Given `capabilities: [text]`
- When el catálogo ofrece un modelo `type: speech`
- Then el modelo se excluye de la selección

#### Scenario: exige tool_use
- Given `capabilities: [text, tool_use]`
- When un modelo free no declara `tool-use`
- Then el modelo se excluye

#### Scenario: min_context por defecto 128k
- Given un candidato con `context_length: 100000` y sin `min_context` configurado
- When se evalúa su elegibilidad
- Then se excluye (por debajo de 128000)

#### Scenario: contexto 1M configurable
- Given `min_context: 1000000` en la ruta
- When un modelo free declara solo `context-128k`
- Then se excluye

#### Scenario: modelos inestables
- Given `exclude_unstable: true`
- When un modelo se llama `tinsel-alpha`
- Then se excluye

### Requirement: Contexto suficiente para la petición

Cuando esté disponible la estimación de tokens de la petición, el gateway SHALL
excluir candidatos cuyo `context_length` sea inferior a esa estimación, además
del `min_context` estático.

#### Scenario: petición mayor que el contexto del modelo
- Given una petición estimada en 500k tokens
- When un candidato declara `context_length: 262144`
- Then el candidato se excluye para esa petición

### Requirement: Orden por criterios de preferencia

Entre los candidatos elegibles, el gateway SHALL ordenar/desempatar por
criterios de preferencia que **no excluyen**: preferir `implicit-caching`,
preferir mejor salud reciente (error-rate por debajo del umbral), preferir menor
latencia reciente, y a igualdad, mayor contexto y menor blend.

#### Scenario: preferir caché implícita
- Given dos candidatos free con idéntico contexto y salud
- When uno declara `implicit-caching` y el otro no
- Then el que cachea se prefiere

#### Scenario: preferir mejor salud
- Given dos candidatos elegibles equivalentes
- When uno tiene error-rate reciente por encima del umbral
- Then el de mejor salud se prefiere

### Requirement: Tier free por proveedor

Un candidato SHALL considerarse de tier free si su catálogo lo marca (`is_free`
en CheaperInference —el catálogo también lo marca por sufijo `:free`, aunque el
precio no sea `0`—; precio `0` estricto en ambos precios en OpenRouter) y cumple
los criterios de elegibilidad globales.

#### Scenario: candidato free del catálogo
- Given un catálogo con un modelo `is_free: true` que cumple los criterios
- When se expande ese backend
- Then el candidato resultante tiene tier free

### Requirement: Prioridad explícita de proveedores free

El gateway SHALL aceptar una lista ordenada de proveedores (`free_priority`) que
fija el orden de consumo del tier free, independiente del orden de los backends
en la ruta. Un proveedor de la lista sin backend configurado en la ruta SHALL
ignorarse.

#### Scenario: orden por prioridad
- Given `free_priority: [openrouter, cheaperinference]`
- When ambos proveedores ofrecen el mismo modelo canónico en free
- Then el candidato free de openrouter se prefiere antes que el de cheaperinference

#### Scenario: proveedor no configurado
- Given `free_priority: [openrouter, cheaperinference]` y una ruta sin backend cheaperinference
- When se expande la ruta
- Then cheaperinference se ignora sin error

### Requirement: Gate de cuota por proveedor

El gateway SHALL mantener un gate de cuota free **por proveedor** (no global).
Un proveedor sin endpoint de cuota SHALL NOT agotarse por cuota. Al agotarse el
free de un proveedor, sus candidatos free SHALL excluirse y la selección SHALL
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

### Requirement: Blacklist persistente (global)

El gateway SHALL mantener una blacklist persistente en disco de modelos que no
cumplen las funcionalidades/características exigidas, aplicable a los
**candidatos dinámicos** (free y paid) de todos los proveedores; los backends
estáticos quedan **fuera**: no se marcan ni se excluyen por ella (marcar un
backend estático dejaría la ruta sin salida). La clave SHALL ser
`proveedor + modelo`. Un modelo en la blacklist persistente SHALL excluirse de
futuras selecciones hasta su limpieza manual. SHALL ser independiente de la
blacklist transitoria por cooldown (429/5xx), que conserva su comportamiento.

#### Scenario: modelo marcado por capacidad incumplida
- Given una petición que exige `tool_use` y un modelo que declara cumplirla pero falla en runtime
- When se detecta el fallo de capacidad
- Then el modelo se añade a la blacklist persistente con clave proveedor+modelo

#### Scenario: un backend estático no se excluye
- Given una entrada de la blacklist persistente cuyo `(proveedor, modelo)` coincide con un backend estático de la ruta
- When se expande la ruta
- Then el backend estático no se excluye por la blacklist persistente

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
restante y saltos por agotamiento, etiquetadas por proveedor), de las
exclusiones por criterio (motivo) y el tamaño de la blacklist persistente. SHALL
registrar el evento de salto de proveedor free.

#### Scenario: métrica de saltos por proveedor
- Given la cuota free de openrouter agotada
- When se atiende una petición saltando al siguiente proveedor
- Then se incrementa el contador de saltos etiquetado con openrouter

#### Scenario: exclusión por criterio
- Given un modelo excluido por `min_context`
- When se expande la ruta
- Then se incrementa el contador de exclusiones con `reason="min_context"`

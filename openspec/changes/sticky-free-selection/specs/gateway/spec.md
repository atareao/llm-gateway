# Spec Delta

## MODIFIED Requirements

### Requirement: Expansión y rotación de backends dinámicos

En cada petición, el gateway SHALL expandir cada `Backend` de tipo `openrouter_free` a la lista de modelos concretos clasificados para su perfil, en la misma posición que ocupa dentro de la ruta, y SHALL excluir los modelos en blacklist. Por defecto (`discovery.rotation` ausente o `false`), el gateway SHALL aplicar selección pegajosa: SHALL mantener como primer candidato el modelo elegido en la expansión anterior de ese `(route, backend)` mientras siga siendo elegible (presente en el catálogo y no en blacklist); si no hay estado previo o el modelo pegajoso deja de ser elegible, SHALL elegir el primer modelo de la clasificación y SHALL mantenerlo. El resto de modelos elegibles SHALL seguir en el orden de la clasificación como cadena de failover. Con `discovery.rotation: true`, el gateway SHALL aplicar rotación round-robin entre peticiones sucesivas, de modo que el orden de expansión avance en cada petición. El candidato resultante SHALL ser una estructura ligera que contenga únicamente el índice de slot, `model`, `base_url`, `timeout_ms`, `api_key_env` y el cooldown de blacklist aplicable; la expansión no SHALL clonar el `Backend` completo (ni `discovery`, ni `overrides`, ni `warmup`). La resolución del modelo, la cabecera de autenticación, el timeout y el marcado en blacklist SHALL producir exactamente los mismos valores que antes del cambio.

**Scenarios:**

#### Scenario: Selección pegajosa por defecto
- **GIVEN** una ruta con un backend `openrouter_free`, varios modelos elegibles y `discovery.rotation` ausente o `false`
- **WHEN** llegan peticiones sucesivas sin que el modelo elegido deje de ser elegible
- **THEN** todas las expansiones devuelven el mismo primer candidato (el primero de la clasificación)
- **AND** el resto de elegibles sigue en el orden de la clasificación como failover

#### Scenario: Rotación round-robin
- **GIVEN** una ruta con un backend `openrouter_free`, varios modelos elegibles y `discovery.rotation: true` (rotación opt-in)
- **WHEN** llegan peticiones sucesivas
- **THEN** el primer modelo de la lista rota de forma round-robin entre peticiones

#### Scenario: Cambio de pegajoso por blacklist
- **GIVEN** un modelo pegajoso `A` que pasa a estar blacklisted
- **WHEN** se expande el backend dinámico
- **THEN** el primer candidato pasa a ser el primer elegible `B`
- **AND** las expansiones sucesivas mantienen `B` mientras siga elegible

#### Scenario: Cambio de pegajoso por baja del catálogo
- **GIVEN** un modelo pegajoso `A` que desaparece del catálogo tras un refresco
- **WHEN** se expande el backend dinámico
- **THEN** el primer candidato pasa a ser el primer elegible `B`
- **AND** las expansiones sucesivas mantienen `B` mientras siga elegible

#### Scenario: Expansión en posición
- **GIVEN** una ruta con un backend dinámico entre dos backends estáticos
- **WHEN** se resuelve la ruta
- **THEN** los modelos expandidos aparecen entre el primero y el último backend estático

#### Scenario: Exclusión de blacklist
- **GIVEN** un modelo marcado en blacklist
- **WHEN** se expande el backend dinámico
- **THEN** ese modelo no aparece entre los candidatos

#### Scenario: Perfil sin modelos elegibles
- **GIVEN** un perfil sin ningún modelo elegible tras el filtrado
- **WHEN** se resuelve la ruta
- **THEN** el backend dinámico no aporta candidatos y la ruta continúa con el siguiente backend

#### Scenario: Candidato ligero sin clon del backend
- **GIVEN** una ruta con un backend dinámico con `discovery.overrides` y `warmup` declarados
- **WHEN** se expande la ruta
- **THEN** cada candidato expone solo `model`, `base_url`, `timeout_ms` y `api_key_env` (más slot y cooldown) y la petición se envía con el `model` expandido y la `api_key_env` del backend original

#### Scenario: Blacklist compartida entre rutas
- **GIVEN** dos rutas con la misma `base_url` y perfiles distintos
- **WHEN** un modelo se marca en blacklist desde la primera ruta
- **THEN** la segunda ruta tampoco lo propone mientras dure el cooldown

#### Scenario: `/v1/models` deduplica sin duplicados
- **GIVEN** dos backends dinámicos con perfiles distintos que producen modelos solapados
- **WHEN** se consulta `GET /v1/models`
- **THEN** cada identificador aparece una sola vez

### Requirement: Backend de pago dinámico `openrouter_paid`

El gateway SHALL soportar un backend dinámico de pago declarado con `kind: openrouter_paid`, que reutiliza el catálogo descubierto por `GET {base_url}/models` (con su TTL y su caché compartida por `base_url`) para proponer modelos de pago.

Para ser elegible, un modelo SHALL: coincidir con al menos un patrón de `discovery.allow`; soportar tool-calling (declarar `tools` y `tool_choice` en `supported_parameters`); tener precio estrictamente positivo (`pricing.prompt > 0` o `pricing.completion > 0`), lo que SHALL excluir el tier free; tener `context_length >= min_context`; y no ser un modelo `:batch`.

El gateway SHALL ordenar los elegibles por precio ascendente usando `blend = 0.75 · pricing.prompt + 0.25 · pricing.completion`, con desempate por `context_length` descendente y `id` ascendente. El primer candidato SHALL ser el modelo elegido y el resto SHALL ser el orden de failover. El backend `openrouter_paid` SHALL NOT aplicar rotación round-robin en ningún caso.

**Scenarios:**

#### Scenario: Orden por precio ascendente
- **GIVEN** dos modelos elegibles con `blend` 0.0484 y 0.0872
- **WHEN** se expande el backend de pago
- **THEN** el primero de la lista es el de `blend` 0.0484
- **AND** el segundo es el de `blend` 0.0872

#### Scenario: Excluye el tier free
- **GIVEN** un modelo que coincide con un patrón de `discovery.allow` pero tiene `pricing.prompt = 0` y `pricing.completion = 0`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Exige tool-calling y contexto mínimo
- **GIVEN** un modelo con precio positivo que no declara `tools` o cuyo `context_length` es inferior a `min_context`
- **WHEN** se calculan los elegibles
- **THEN** el modelo queda excluido

#### Scenario: Sin coincidencias con la lista curada
- **GIVEN** `discovery.allow` con patrones que no coinciden con ningún modelo del catálogo
- **WHEN** se expande el backend de pago
- **THEN** aporta cero candidatos
- **AND** la ruta continúa con el siguiente backend declarado (el `static` final si existe)

#### Scenario: Sin rotación entre expansiones
- **GIVEN** un backend de pago con varios modelos elegibles
- **WHEN** se expande dos veces seguidas
- **THEN** el primer candidato es el mismo en ambas expansiones

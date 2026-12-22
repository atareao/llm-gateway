# Gate free dinámico por proveedor (free-first y blacklist persistente)

## Qué es

El change `add-dynamic-free-gate` (issue #83) generaliza el gate de cuota free —
antes **global y solo de OpenRouter** — en un sistema de consumo del **tier free
de todos los proveedores** en un orden de **prioridad explícita**, antes de dar
el salto al pago:

- **Criterios de elegibilidad globales**: filtros configurables (capacidades,
  contexto mínimo, ids inestables, precio conocido) aplicados a **todos** los
  candidatos dinámicos (free y paid, OpenRouter y CheaperInference). Un modelo
  que no los cumple deja de filtrarse por petición de forma efímera y pasa a una
  **blacklist persistente** si declara una capacidad y falla en runtime.
- **Tier free por candidato**: el free es una propiedad del candidato (precio 0
  o marca del catálogo), no del backend. Un mismo proveedor puede aportar
  candidatos free y paid del mismo modelo canónico.
- **Prioridad explícita** (`free_gate.free_priority`): lista ordenada de
  proveedores que fija el orden de consumo del free, independiente del orden de
  los backends en la ruta.
- **Gate de cuota por proveedor**: agotada la cuota free de un proveedor, se
  saltan solo sus candidatos free y la selección continúa con el siguiente de la
  lista. Un proveedor sin endpoint de cuota (CheaperInference) nunca se agota
  por cuota.
- **Salto a pago**: solo cuando ningún proveedor de `free_priority` ofrece el
  modelo canónico pedido en free con cuota disponible.

La blacklist transitoria por cooldown (429/5xx, en memoria, con caducidad)
conserva su comportamiento y sigue siendo independiente.

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/free_gate.rs` | Lógica pura: `CandidateFeatures` (features normalizadas por catálogo), `evaluate` (criterios → motivo de exclusión), `estimate_request_tokens`, `order_by_preference`, `is_unstable_id`, vocabulario `reasons`. |
| `src/persistent_blacklist.rs` | Blacklist persistente en disco (`persistent-model-blacklist.json`), clave `proveedor+modelo`, escritura atómica, gauge. |
| `src/config.rs` | Bloque `free_gate` (`FreeGate`, `Eligibility`, `Capability`) + override por backend (`discovery.eligibility`) + validación (`validate_free_gate`). |
| `src/discovery.rs` | `resolve_criteria`, `free_eligible_models` (filtros + métrica), `order_models_by_preference`, gate de cuota **por proveedor** (`open/close/quota_gate_open(provider)`), `free_quota_skip`. |
| `src/proxy.rs` | Enganche: expansión CI y OpenRouter con filtros, `retain_persistent_eligible`, `arbitrate_candidates` (free-first), `detect_daily_quota` (gate por proveedor), marca `no_tool_call` en la persistente, `record_free_quota_skip`. |
| `src/providers/mod.rs` | `arbitrate` con `free_priority`: orden de grupos por rank mínimo de free. |
| `src/metrics.rs` | `llm_gateway_candidate_exclusions` (etiquetado por `route` y `reason`), `llm_gateway_persistent_blacklist`, saltos `llm_gateway_free_quota_skips` etiquetados por `provider`. |
| `gateway.yaml.example` | Bloques comentados `free_gate:` y `eligibility:` por backend. |
| `tests/free_gate.rs`, `tests/providers.rs` | Tests e2e de criterios, prioridad, saltos, salto a pago y blacklist persistente; unitarios en los módulos. |

## Cómo funciona

### Criterios de elegibilidad globales

`free_gate.eligibility` se aplica a todos los candidatos dinámicos, free y paid.
Con override por backend (ver [Configuración](#variables--configuración)). Un
candidato que incumple cualquier criterio **no se selecciona** y su motivo se
contabiliza en `llm_gateway_candidate_exclusions_total{route, reason}`:

- `capabilities`: subconjunto de `text`, `tool_use`, `streaming`,
  `structured_output`, `reasoning`. El modelo SHALL declararlas **todas**;
  `text` es implícito (los catálogos de chat solo traen texto, lo que excluye
  `speech`/`transcription` por construcción). Default `[tool_use]`, que
  preserva el comportamiento previo (free y paid exigían tool-calling).
  - OpenRouter: `tool_use` = `tools`+`tool_choice` en `supported_parameters`;
    `structured_output` = `structured_outputs`|`response_format`; `reasoning` =
    `reasoning`|`reasoning_effort`; los modelos de chat emiten SSE por defecto
    (`streaming: true`).
  - CheaperInference: `tool_use`/`streaming` del modelo normalizado;
    `structured-output`, `reasoning` e `implicit-caching` de su lista cruda de
    `features`. Lo no declarado no es exigible.
- `min_context` (default **128000**): el contexto declarado debe alcanzarlo; un
  modelo sin `context_length` cuenta como 0 (no puede demostrar el mínimo).
- `exclude_unstable` (default `false`): si `true`, excluye ids con algún
  segmento exacto `alpha`, `beta`, `preview` o `experimental` (tras quitar
  `vendor/` y el sufijo `:tag`; `beta-alanine/large` o `alpine/model` no son
  inestables). Motivo `unstable`.
- **Precio conocido obligatorio**: un precio desconocido excluye al candidato
  (`unknown_price`). Antes se degradaba a `∞` para intentarlo el último; ya no.
- **Tool-use exigido por la petición**: si la petición declara `tools` con
  `tool_choice` estricto, un modelo que no declare `tool_use` se excluye en la
  expansión de CheaperInference (`request_tool_use`; requisito de la propia
  petición, no de la config).
- **Contexto de la petición**: con `estimate_request_tokens` (suma `chars / 4`
  del contenido textual de `messages` más la serialización JSON del bloque
  `tools`; `None` sin texto ⇒ nadie se excluye por
  este motivo), un candidato cuyo `context_length` declarado sea menor que la
  estimación se excluye para esa petición (`request_context`).

### Orden por preferencia (no excluye)

Entre los elegibles, `order_by_preference` reordena de forma **estable** (es una
permutación, nunca un filtro): primero el de mejor salud reciente (no esté en la
blacklist transitoria de cooldown), luego el que declara `implicit-caching`,
luego menor latencia medida (hoy no se mide: siempre sin medición) y a igualdad
se conserva el orden de entrada, que ya trae contexto desc y blend asc de la
clasificación. Se aplica a la expansión free de OpenRouter y a la de
CheaperInference.

### Tier free por candidato

- CheaperInference: la marca `is_free` de su catálogo (10 de 717 modelos), que
  puede venir del sufijo `:free` aunque el precio no sea `0`.
- OpenRouter: precio **0 estricto en ambos lados** (`prompt` y `completion`).

El arbitraje agrupa por identidad canónica (natural o vía `model_aliases`) y
fija el orden de consumo: **los grupos con candidatos free delante** —ordenados
por el rank mínimo de `free_priority` entre sus free— y detrás los de pago en su
orden de expansión. Dentro de grupo: free antes que pago, entre free el rank de
`free_priority`, después blend asc (`0.75·pin + 0.25·pout`) y desempate por
orden de config. Los candidatos **estáticos** no participan y quedan tras todo
el free.

### Prioridad explícita (`free_priority`)

- Solo se aceptan proveedores conocidos (`openrouter`, `cheaperinference`), sin
  duplicados; la validación rechaza la config al arrancar en caso contrario.
- Un proveedor de la lista **sin backend en la ruta se ignora** sin error (y sin
  serie de métricas).
- Lista vacía o bloque ausente ⇒ sin reordenación: manda el orden de expansión
  de siempre.
- Los proveedores no listados van después de todos los listados (empatados por
  orden de expansión).

### Gate de cuota por proveedor

- El deadline de cuota agotada vive en un mapa **por proveedor**
  (`free_quota_exhausted_until`); un proveedor agotado no bloquea al resto.
- **Apertura**: un `429` de cuota diaria free detectado (`limit_source` del
  cuerpo o cabeceras) abre el gate **del proveedor** hasta el reset (`reset
  epoch ms` o la próxima medianoche UTC, acotado a 24 h). Política de
  «conservar el deadline más lejano»: un segundo 429 con deadline anterior no
  acorta.
- **Cierre**: el sondeo proactivo (`GET /key` de OpenRouter, uno por `base_url`
  que respete la cuota) cierra el gate en cuanto observa `remaining > 0`
  (p. ej. justo tras el reset); el deadline también caduca solo.
- **Participación**: solo los proveedores con algún backend free cuyo
  `respect_daily_quota` sea `true` (default) pueden abrir gate.
  `respect_daily_quota: false` sigue desactivando gate y sondeo para ese
  backend.
- **Salto contabilizado**: si algún backend free de la ruta se salta por el gate
  abierto, se incrementa `llm_gateway_free_quota_skips_total{route, provider}`
  (**un** salto por petición, ruta y proveedor, aunque haya varios backends
  free) y se emite un evento INFO en el journal.
- **Proveedor sin endpoint de cuota** (CheaperInference): nunca se agota por
  cuota; su free se consume sin límite (fuera de alcance añadir sondeo).

### Salto a pago

La lista final de candidatos de una petición es: todo el free (orden de
`free_priority`) → estáticos y grupos de pago (orden de expansión). El pago se
usa solo si **ningún** proveedor de `free_priority` ofrece el modelo canónico
pedido en free con cuota disponible; dentro de un grupo canónico el free nunca
cede ante el pago del mismo grupo.

### Blacklist persistente global

- **Marca**: en no-stream, una respuesta `2xx` sin `tool_calls` cuando la
  petición los exigía añade `(proveedor, modelo)` con motivo `no_tool_call` e
  instante epoch, **siempre que el candidato declarara `tool_use` en el
  catálogo de su proveedor** (OpenRouter: `tools`+`tool_choice` en
  `supported_parameters`; CheaperInference: `tool-use` en su lista de
  features; se resuelve contra el snapshot de catálogo en runtime). Un modelo
  que nunca prometió `tool_use` (p. ej. con `capabilities: [text]`) responde
  texto legítimamente: se descarta el intento y se prueba el siguiente, pero
  no se marca. Sin entrada de catálogo demostrable tampoco se marca
  (conservador: la marca no tiene caducidad). Los estáticos nunca se marcan.
  Re-marcar actualiza motivo e instante sin duplicar.
- **Fichero**: `persistent-model-blacklist.json` en el directorio de estado
  (`GATEWAY_STATE_DIR` si está definida; si no `$XDG_STATE_HOME/llm-gateway`;
  si no `~/.local/state/llm-gateway`). Se crea con la primera marca; escritura
  atómica (`tmp` + `rename`) **bajo el lock de escritura** (renames
  serializados), entradas ordenadas por `(proveedor, modelo)` para que el
  fichero sea estable y editable a mano.
- **Robustez**: fichero ausente o ilegible ⇒ arranque vacío con WARN (nunca es
  error fatal); un fallo de E/S al escribir se registra y la exclusión sigue
  viva en memoria hasta que la siguiente marca repare el fichero.
- **Aplicación**: tras la expansión de cada backend dinámico, `retain_eligible`
  excluye los modelos marcados para ese proveedor (free y paid por igual),
  conservando el orden; cada exclusión cuenta con `reason="persistent_blacklist"`.
- **Sin caducidad**: la limpieza es manual (editar o borrar entradas del JSON)
  y requiere **reiniciar** el gateway para recargar. El gauge
  `llm_gateway_persistent_blacklist` refleja el tamaño cargado al arrancar y se
  actualiza con cada marca.

## Variables / configuración

```yaml
# Gate free dinámico (opcional). Ausente ⇒ defaults: sin free_priority
# (manda el orden de expansión), capabilities [tool_use], min_context 128000,
# exclude_unstable false.
free_gate:
  # Orden de consumo del tier free. Válidos: openrouter, cheaperinference.
  # Sin duplicados; un proveedor sin backend en la ruta se ignora.
  free_priority:
    - "openrouter"
    - "cheaperinference"
  # Criterios de elegibilidad GLOBALES (free y paid, todos los proveedores).
  eligibility:
    # Capacidades que el modelo debe declarar todas. `text` es implícito.
    capabilities: [text, tool_use]   # default: [tool_use]
    min_context: 128000              # default: 128000 (> 0)
    exclude_unstable: false          # default: false
```

Override por backend (en el bloque `discovery:` de un backend dinámico):

```yaml
discovery:
  # Override COMPLETO de los criterios globales para este backend.
  eligibility:
    capabilities: [text]
    min_context: 1000000
    exclude_unstable: true
  # Knob legacy: si no hay `eligibility` en el backend, `min_context` fija solo
  # el mínimo sobre los criterios globales (el resto se hereda).
  min_context: 32768
```

Notas:

- `respect_daily_quota` (default `true`) y `quota_poll_interval_ms` conservan su
  lugar en `discovery:`; ahora gobiernan el gate **del proveedor** del backend.
- Sin `free_gate` en el YAML todo sigue funcionando: los defaults aplican los
  criterios previos (`[tool_use]`, min_context del knob o 128000) y el orden de
  consumo es el de expansión.

## Migración del gate global → por proveedor

- **`respect_daily_quota` no cambia**: mismo nombre, misma ubicación
  (`discovery:` del backend), mismo default `true`. La única diferencia es que
  ahora inscribe al **proveedor** del backend en el conjunto de gates activos
  (`quota_providers`) en vez de alimentar un deadline único global.
- **Configs vivas**: ninguna clave nueva es obligatoria (`free_gate` tiene
  `#[serde(default)]`), así que un YAML anterior carga sin cambios. Con solo
  OpenRouter configurado, el comportamiento es equivalente al gate global
  anterior.
- **Métricas**: `llm_gateway_free_quota_skips_total` gana la etiqueta
  `provider` (antes solo `route`); las series se pre-registran a 0 por proveedor
  free de cada ruta. Son métricas nuevas
  `llm_gateway_candidate_exclusions_total` y `llm_gateway_persistent_blacklist`.
- **Knob legacy `discovery.min_context`**: sigue funcionando; si el backend no
  declara `discovery.eligibility`, se aplica como mínimo de contexto sobre los
  criterios globales (precedencia: `discovery.eligibility` completa >
  `discovery.min_context` > `free_gate.eligibility` global).

## Cómo habilitar / desplegar

1. Añadir el bloque `free_gate:` a `gateway.yaml` (o no ponerlo: los defaults ya
   aplican los criterios y sin `free_priority` manda el orden de expansión).
2. La ruta debe tener backends de los proveedores que se listan en
   `free_priority` para que el orden tenga efecto (p. ej. un backend
   `cheaperinference` para consumir su free tras agotar OpenRouter).
3. Reiniciar el gateway: la validación rechaza `free_priority` con proveedor
   desconocido o duplicado, y `min_context: 0`.
4. La blacklist persistente se activa sola: al primer `2xx` sin `tool_calls`
   exigidos aparece `persistent-model-blacklist.json` en el directorio de estado.

## Verificación

```bash
cargo test --no-fail-fast          # 565 tests: unit + integración, todos verdes
cargo clippy --all-targets -- -D warnings
cargo fmt --check

# Exclusiones por ruta y motivo (aparece con la primera exclusión):
curl -s localhost:8080/metrics | grep llm_gateway_candidate_exclusions

# Saltos del tier free por proveedor (series a 0 desde el arranque):
curl -s localhost:8080/metrics | grep llm_gateway_free_quota_skips

# Tamaño de la blacklist persistente:
curl -s localhost:8080/metrics | grep llm_gateway_persistent_blacklist

# Contenido de la blacklist en disco:
cat ~/.local/state/llm-gateway/persistent-model-blacklist.json
```

Los tests e2e de `tests/free_gate.rs` cubren los escenarios de la spec:
exclusión por `min_context` (default y configurado, 1M), `exclude_unstable`
(activado y por defecto), estimación de petición mayor que el contexto,
`implicit-caching` como preferencia, `free_priority` (orden entre proveedores,
desempate dentro del mismo canónico, proveedor sin backend), agotamiento de
OpenRouter con salto al free de CI, CI sin endpoint de cuota que nunca se
agota, pago solo tras agotar todo el free, y blacklist persistente (marca
`no_tool_call`, sin reintentos al modelo marcado, supervivencia al reinicio y
pre-carga de un fichero existente). Los unitarios de `src/free_gate.rs` y
`src/persistent_blacklist.rs` cubren criterios, estimación, preferencias y
persistencia.

## Decisiones

- **Criterios y blacklist GLOBALES** (confirmado por el usuario): se aplican a
  todos los candidatos, no solo al tier free. El default `capabilities:
  [tool_use]` preserva el filtrado previo por tool-calling.
- **Precio desconocido excluye**: sustituye al `∞` como último recurso; un
  candidato sin precio conocido ya no se intenta.
- **Free por candidato, no por backend**: `is_free` es del candidato (CI lo
  marca; OpenRouter se deduce del precio 0 en ambos lados), lo que permite que
  un mismo proveedor aporte free y paid del mismo canónico.
- **Gate por proveedor con deadline más lejano**: el mismo agotamiento puede
  llegar por varias rutas/`base_url` con resets ligeramente distintos; acortar
  por el primero cerraría el gate antes de que la cuota se recupere de verdad.
  El sondeo es quien puede cerrarlo antes.
- **Persistencia bajo lock de escritura**: igual que el snapshot del
  presupuesto, los `rename` concurrentes quedan serializados y el fichero
  temporal es de nombre fijo.
- **Blacklist persistente sin caducidad**: memoria de que un modelo declaró una
  capacidad y falló; la limpieza es manual y visible en el gauge (riesgo
  asumido: un modelo que vuelva a cumplir queda excluido hasta limpieza).
- **Un salto por petición, ruta y proveedor**: `free_quota_skip` se evalúa por
  backend pero la métrica solo cuenta una vez por proveedor afectado.
- **Estimación de tokens `chars / 4`**: heurística habitual para inglés/código;
  contenido textual de `messages` (cadenas y partes `type: "text"`) más la
  serialización JSON del bloque `tools` (las definiciones de herramientas
  consumen contexto); sin contar imágenes. Sin estimación no se excluye a
  nadie por contexto de petición.
- **Pago conserva su orden de expansión**: reordenación estable por primera
  aparición del grupo canónico; el failover entre grupos de pago no cambia.

## Follow-ups

Hallazgos de la auditoría de `@rust-reviewer` previa al merge (no bloqueantes;
quedan anotados para triaje posterior):

- **#3 — E/S bajo lock**: la escritura de la blacklist persistente hace el
  `rename` dentro del lock de escritura (serializa renames, patrón del
  snapshot del presupuesto); evaluar mover la E/S fuera del lock.
- **#4 — Índice O(entradas×modelos)**: los recorridos lineales sobre el
  catálogo en cada expansión (p. ej. `by_id`) crecen con entradas×modelos;
  considerar un índice/rejilla precalculada en el refresco.
- **#5 — Estimación síncrona en executor**: `estimate_request_tokens` corre
  en el runtime de axum; si el coste creciera, mover a `spawn_blocking`.
- **#8 — Hueco de observabilidad en paid**: las métricas del gate cubren el
  tier free; el camino de pago no publica el mismo detalle.
- **#9 — Nota destacada del cambio de orden**: el arbitraje puede alterar el
  orden de los estáticos respecto a versiones previas; añadir nota destacada
  en README/changelog al publicar.
- **Nits restantes de la auditoría (#10, #11, #12, #14)**: menores, pendientes
  de triaje sobre el informe del reviewer (el nit #13 — `min_context` legacy
  ignorado en silencio con `discovery.eligibility` — quedó resuelto con un
  `tracing::warn!` en la carga de config).
- El orden por preferencia (implicit-caching, salud, latencia) **no se aplica a
  `expand_paid`**: los candidatos de pago conservan el orden de expansión y el
  arbitraje por precio dentro del grupo.
- La limpieza de la blacklist persistente **requiere reinicio**: no hay recarga
  en caliente ni UI de gestión.
- La estimación de tokens es `chars / 4` (grosera para idiomas no latinos); el
  contexto declarado del modelo sigue siendo el filtro duro.
- CheaperInference no expone endpoint de cuota: su free no se agota nunca
  (añadir sondeo queda fuera de alcance).
- Despliegue y verificación en caliente (free de OR → free de CI → pago; task
  4.2) y `openspec archive add-dynamic-free-gate` tras el merge (task 4.3).

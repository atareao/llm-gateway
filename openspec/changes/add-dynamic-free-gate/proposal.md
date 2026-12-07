# Change Proposal: Gate free dinámico entre proveedores

## Why

El gate de cuota free es **global y solo de OpenRouter**: `Registry::quota_gate_open`
es un único deadline y `free_quota_remaining` se sondea solo de la API de
OpenRouter. CheaperInference tiene tier free real (10 de sus 717 modelos con
`is_free: true`, varios de texto con `tool-use`/`reasoning`/`context`) pero hoy
queda fuera del gate: sus modelos free solo participan como precio 0 en el
arbitraje, sin cuota. El resultado es que, agotada la cuota free de OpenRouter,
se puede acabar pagando en `openrouter_paid` mientras CI ofrece modelos free
equivalentes sin usar.

Además, los modelos que no cumplen las características exigidas se filtran por
petición (efímero); no hay memoria de que un modelo concreto no sirve.

## Objetivo

Consumir el **tier free de todos los proveedores** en un orden de **prioridad
explícita** antes de dar el salto al pago: usar el free de un proveedor, y al
agotarse su **cuota diaria** saltar al siguiente, y así sucesivamente. Solo
cuando todos los free estén agotados (o ninguno ofrezca el modelo) se usa el
tier paid. Los modelos que no cumplen las funcionalidades/características
exigidas pasan a una **blacklist persistente**.

## Alcance

- **Tier free por proveedor**: un candidato es free si su catálogo lo marca
  (`is_free`/precio 0). Es propiedad del candidato, no del backend.
- **Prioridad explícita**: nueva config (lista ordenada de proveedores) que fija
  el orden de consumo del tier free, independiente del orden de los backends en
  la ruta.
- **Gate de cuota por proveedor**: el gate actual (global, OpenRouter) se
  generaliza a un gate por proveedor. Un proveedor sin endpoint de cuota nunca
  se agota por cuota.
- **Salto a pago**: solo cuando todo el tier free (todos los proveedores de la
  lista) está agotado o no ofrece el modelo canónico pedido.
- **Blacklist persistente**: modelos que no cumplen las características exigidas
  se registran en disco (clave proveedor+modelo) y se excluyen en futuras
  selecciones. Distinta de la blacklist transitoria por cooldown (429/5xx), que
  no cambia.
- **Observabilidad**: métricas y eventos del gate por proveedor y del tamaño de
  la blacklist persistente.

## Decisiones confirmadas por el usuario

1. **Criterios y blacklist son GLOBALES**: se aplican a todos los candidatos
   (free y paid, todos los proveedores), no solo al tier free.
2. **Criterios de exclusión**: `capabilities` (subconjunto de text, tool_use,
   streaming, structured_output, reasoning; `text` implícito), `min_context`
   (default **128000**, configurable; se usará 1M donde haga falta),
   `exclude_unstable` (default false), precio conocido obligatorio.
3. **Criterios de orden** (no excluyen): implicit-caching, salud reciente,
   latencia, contexto desc / blend asc.
4. **Blacklist persistente**: clave `proveedor + modelo`, sin caducidad
   (limpieza manual), independiente de la blacklist transitoria por cooldown.
5. **Prioridad**: lista explícita `free_priority` a nivel global.
6. **Agotamiento**: cuota diaria por proveedor; un proveedor sin endpoint de
   cuota (CheaperInference) no se agota por cuota.

## Fuera de alcance

- Añadir sondeo de cuota a proveedores que no lo exponen (CI): si no hay
  endpoint, el proveedor no se agota por cuota (sus free se consumen sin límite).
- Cambiar el arbitraje por modelo canónico dentro de un mismo tier.
- UI de gestión de la blacklist persistente.

## Riesgos

- La blacklist persistente sin caducidad puede excluir un modelo que vuelve a
  estar disponible: se mitiga con limpieza manual y métrica visible.
- El gate por proveedor cambia el comportamiento actual (hoy global): hay que
  migrar la clave `respect_daily_quota` y las métricas sin romper configs vivas.

# Watchdog de presupuesto diario y notificaciones de escritorio

## Qué es

Dos piezas del change `add-budget-watchdog` (issue #80):

- **Watchdog de presupuesto**: acumula el coste (`cost_usd`) de las peticiones
  atendidas por proveedor **remoto** (`openrouter`, `cheaperinference`); la
  inferencia local (backends `static`) no gasta. Al superar el umbral diario
  reacciona según `on_exceed`: WARN coalescido en el journal (siempre),
  notificación de escritorio (`notify`) o HTTP 429 a las peticiones que enruten
  a proveedor remoto (`degrade`).
- **Canal de notificaciones de escritorio**: eventos configurables sobre el
  mismo mecanismo (`notify-send`): ciclo de vida (arranque/parada), cambio de
  modelo, de proveedor y de tier free/pago por ruta. Anti-spam: solo se
  notifica el cambio entre peticiones consecutivas exitosas, con ventana de
  coalescing de 60 s para ráfagas; el envío es en background y nunca añade
  latencia a la petición.

La ausencia de los bloques `budget` / `notificaciones` en el YAML desactiva el
watchdog / deja los defaults (canal activo, todos los eventos activos).

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/budget.rs` | Acumulador diario, umbral, snapshot persistente, reset a medianoche, reacciones. |
| `src/notify.rs` | Canal de escritorio: `NotifierSlot`, `DesktopNotifier`, `NotifySend` y `EventNotifier` (eventos + coalescing). |
| `src/config.rs` | Bloques `budget` (`Budget`, `OnExceed`) y `notificaciones` (`Notificaciones`, `Eventos`) + validación. |
| `src/metrics.rs` | Gauges `gateway_budget_spent_usd` / `gateway_budget_remaining_usd` (solo con `budget` en la config). |
| `src/proxy.rs` | Enganche: `AppState.{budget, notifier, event_notifier}`, acumulación y `on_served` en los caminos stream/no-stream. |
| `src/main.rs` | Instalación de `NotifySend::system()`, ticker de coalescing (60 s) y eventos `lifecycle`. |
| `gateway.yaml.example` | Bloques comentados `budget:` y `notificaciones:`. |
| `tests/budget.rs`, `tests/budget_metrics.rs`, `tests/notifications.rs` | Tests de integración (watchdog, gauges, eventos). Tests unitarios en `src/budget.rs` y `src/notify.rs`. |

## Cómo funciona

### Acumulación y umbral (`budget`)

- Tras cada petición **exitosa** (stream: al fin real del stream, junto con la
  emisión del evento `request`; no-stream: junto al evento), el coste del
  evento alimenta el acumulador si el proveedor es remoto y el coste es
  conocido. Sin `budget` en la config, todo es no-op.
- El acumulador se reinicia a **medianoche hora local**. Con `persist: true`
  escribe un snapshot atómico `{date, spent_usd}` (`budget-snapshot.json` en el
  directorio de estado) al registrar gasto; al arrancar, si la fecha del
  snapshot es hoy, el gasto se recupera (restart a mitad de día); si es de otro
  día se ignora.
- Al **cruzar** el umbral (`spent > daily_usd`, una vez por cruce, no en
  bucle):
  - WARN en el journal siempre, coalescido a uno cada 60 s.
  - `notify`: una notificación de escritorio con el gasto del día, el umbral y
    el coste de la última petición.
  - `degrade`: además, HTTP 429 (`code: budget_exhausted`) a las peticiones
    cuya resolución enrute a proveedor **remoto**; las locales se siguen
    atendiendo.

### Canal de escritorio (`notify.rs`)

- `NotifierSlot` es la ranura intercambiable: arranca vacía (todo se descarta
  en silencio); `main` instala `NotifySend::system()` tras el bind si
  `notificaciones.desktop` (default `true`), y los tests inyectan dobles.
- `NotifySend` lanza `notify-send -a llm-gateway <título> <cuerpo>` con
  `tokio::process` en background (fire-and-forget): `notify()` devuelve al
  instante y cualquier fallo —binario ausente, sin sesión D-Bus, headless—
  solo se registra (WARN/DEBUG en el journal), nunca se propaga.
- `EventNotifier` observa lo que el gateway **atiende con éxito** por ruta
  (`on_served` con ruta, modelo, proveedor y tier): el primer avistamiento de
  una ruta fija la línea base sin notificar; después, cada dimensión
  (modelo, proveedor, tier) notifica su cambio de forma independiente, gated
  por su toggle. La línea base se actualiza aunque el evento esté silenciado.
- **Coalescing**: el primer cambio de una ventana de 60 s sale como
  notificación individual; los siguientes se cuentan. Un ticker de `main`
  (60 s) emite al expirar la ventana un agregado («N cambios …; último: …»)
  si hubo más de uno. La lógica es pura (el tiempo entra como `Instant`), así
  que los tests la controlan sin esperas.
- **Ciclo de vida**: `main` emite `Started(<addr>)` tras el bind y `Stopped`
  tras el apagado ordenado, gated por `eventos.lifecycle`.

## Variables / configuración

```yaml
# Watchdog (opcional; ausente ⇒ desactivado)
budget:
  daily_usd: 5.0        # umbral diario en USD (> 0); su presencia activa el watchdog
  on_exceed: log        # log (default) | notify | degrade (aditivos con el WARN)
  persist: true         # snapshot {date, spent_usd} a disco; default true

# Notificaciones (opcional; ausente ⇒ canal activo, todos los eventos activos)
notificaciones:
  desktop: true         # false no instala el canal y silencia los eventos
  eventos:
    lifecycle: true     # arranque y parada ordenada
    model_change: true  # cambio de modelo atendido por ruta
    provider_change: true
    tier_change: true   # openrouter_free ↔ resto
```

- Estado expuesto en `/metrics` (solo con `budget` activo): `spent` arranca en
  `0` y `remaining` en el umbral; el restante se satura a `0`
  (`max(0, daily_usd - spent)`).
- Directorio de estado del snapshot: `GATEWAY_STATE_DIR` si está definida; si
  no, `$XDG_STATE_HOME/llm-gateway`; si no, `~/.local/state/llm-gateway`.

## Cómo habilitar / desplegar

1. Descomentar y ajustar el bloque `budget:` (y `notificaciones:` si aplica) en
   `gateway.yaml`.
2. Reiniciar el gateway: la validación rechaza un `daily_usd` no finito o ≤ 0,
   y arrancar sin el bloque equivale a watchdog desactivado.
3. Para `on_exceed: notify` (o eventos activos) hace falta un binario
   `notify-send` y una sesión D-Bus en el host; sin ella todo degrada a log
   sin error. En un despliegue headless tiene sentido solo `on_exceed: log` +
   los gauges de `/metrics`.

## Verificación

```bash
cargo test --no-fail-fast          # 513 tests: unit + integración, todos verdes
cargo clippy --all-targets -- -D warnings
cargo fmt --check

# Gauges en /metrics (con budget activo):
curl -s localhost:8080/metrics | grep -E 'gateway_budget_(spent|remaining)_usd'

# E2E del watchdog con degradación (umbral mínimo + backend remoto):
# agotar el umbral con peticiones al mock y comprobar el 429 en rutas remotas.
```

Los tests de `tests/notifications.rs` cubren: cambio de modelo notificado a
través del gateway completo, petición fallida que no notifica y toggle
`model_change: false` silencioso; el canal se verifica con un doble inyectado
(ningún test ejecuta `notify-send` de verdad).

## Decisiones

- **`notify-send` (libnotify) en vez de una crate D-Bus nativa** (`notify-rust`
  arrastra `zbus` completo para un fork+exec): menos dependencias y el envío es
  un `spawn` desacoplado del runtime.
- **Fire-and-forget estricto**: ni el budget ni los eventos bloquean ni
  propagan errores de notificación; la ausencia de D-Bus nunca es un error.
- **Dimensiones de evento independientes**: modelo, proveedor y tier se
  notifican por separado según sus toggles (la línea base por ruta se actualiza
  igualmente). El fixture de
  `provider_change_notifies_individual` mantenía el modelo constante: el
  escenario «cambio de modelo» de la spec exige notificar siempre que los
  modelos difieran, así que un cambio simultáneo modelo+proveedor produce dos
  notificaciones (una por dimensión), no una sola.
- **Coalescing por tracker, no global**: cada dimensión lleva su ventana de
  60 s, con autocuración (una ventana vencida sin tick se sustituye al
  registrar el siguiente cambio).
- **Snapshot atómico y de un solo fichero**: `{date, spent_usd}` basta para
  recuperar el día; la escritura atómica evita snapshots truncados.
- **Degrade solo a remoto**: cortar la inferencia local (gratis) por agotar el
  presupuesto de remoto sería un falso positivo.
- **Gauges pre-registrados** (`spent: 0`, `remaining: umbral`) al arrancar para
  que las series existan desde el primer scrape.

## Follow-ups

- Despliegue en el gateway local con `daily_usd: 5.0` y verificación en
  caliente (task 4.2 del change).
- `openspec archive add-budget-watchdog` tras el review/merge (task 4.3).
- Posible extensión: presupuesto semanal/mensual (hoy solo diario).
- El corte a mitad de stream (aborto del cliente) no emite evento ni acumula:
  el coste de ese stream parcial no se contabiliza (limitación documentada del
  ledger, heredada por el watchdog).
- El snapshot se escribe de forma **síncrona** en el worker que completa la
  petición (I/O de ~40 bytes bajo el mutex del estado; nits de review de la
  auditoría). Aceptable por tamaño y cadencia; si se moviera a una tarea
  dedicada, habría que conservar la serialización de escritores que hoy
  garantiza ese mutex.

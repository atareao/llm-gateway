# Delta de Especificación: add-budget-watchdog

## ADDED Requirements

### Requirement: Acumulación diaria de gasto
El gateway SHALL acumular el `cost_usd` de cada petición atendida por proveedor
remoto en un acumulador diario. Las peticiones atendidas por inferencia local
SHALL NO contabilizarse. El acumulador SHALL reiniciarse a medianoche hora local.

#### Scenario: petición remota suma al acumulador
- Given watchdog activo con `daily_usd: 5.0`
- When se completa una petición remota con `cost_usd=0.0009`
- Then `gateway_budget_spent_usd` incrementa en 0.0009

#### Scenario: reset a medianoche
- Given acumulador con gasto del día anterior
- When el reloj cruza la medianoche local y llega una nueva petición
- Then el acumulador empieza desde 0

### Requirement: Configuración
El gateway SHALL aceptar la clave `budget` con `daily_usd` (f64 > 0),
`on_exceed` ∈ {log, notify, degrade} (default `log`) y `persist` (bool, default true).
Si `budget` no está presente, el watchdog SHALL estar desactivado.

#### Scenario: config ausente
- Given `gateway.yaml` sin clave `budget`
- When el gateway arranca
- Then no hay gauges de budget ni límites de comportamiento
### Requirement: Notificación de escritorio
Con `on_exceed: notify`, al superar el umbral el gateway SHALL emitir una
notificación de escritorio (notify-send vía D-Bus) con el gasto del día y el
umbral, **ademáis del WARN en el journal** (notify es aditivo, nunca sustituye
el log). Si D-Bus no está disponible (arranque headless/SSH), el WARN del
journal se emite igualmente y la ausencia de notificación no es error. La
notificación se envía una vez por cruce del umbral, no en bucle.

#### Scenario: umbral excedido con notify
- Given `daily_usd: 5.0` superado y `on_exceed: notify`
- When una petición remota hace que spent >= daily_usd
- Then se registra WARN en el journal y se emite una única notificación
  de escritorio con gasto y umbral

#### Scenario: gateway headless sin D-Bus
- Given `on_exceed: notify` y sin sesión D-Bus disponible
- When se supera el umbral
- Then el gateway registra WARN en el journal y sigue sirviendo sin error


### Requirement: Degradación opcional
Con `on_exceed: degrade`, al superar el umbral el gateway SHALL responder
HTTP 429 a las peticiones cuya resolución enrute a proveedor remoto, y SHALL
seguir atendiendo las que resuelvan a inferencia local.

#### Scenario: umbral excedido con degrade
- Given `daily_usd: 5.0` superado y `on_exceed: degrade`
- When llega una petición a una ruta cuyo primer backend es remoto
- Then el gateway responde 429 sin llamar al proveedor

#### Scenario: ruta local tras umbral
- Given umbral excedido y `on_exceed: degrade`
- When llega una petición que resuelve a backend local
- Then la petición se atiende con normalidad

### Requirement: Persistencia del acumulador
Con `persist: true`, el gateway SHALL escribir un snapshot `{date, spent_usd}`
tras cada actualización (write-through barato: fichero único atómico) y SHALL
recuperarlo al arrancar si la fecha coincide con hoy.

#### Scenario: restart a mitad de día
- Given gasto acumulado 3.2 USD hoy y persist activo
- When el gateway se reinicia
- Then `gateway_budget_spent_usd` vuelve a reportar 3.2

### Requirement: Métricas
El gateway SHALL exponer `gateway_budget_spent_usd` y
`gateway_budget_remaining_usd` (negativo o 0 tras el umbral, según sea más útil:
remaining = max(0, daily_usd - spent)) cuando el watchdog esté activo.

#### Scenario: gauges visibles
- Given watchdog activo
- When se consulta `/metrics`
- Then ambas series existen con el valor actual

### Requirement: Notificaciones de eventos del gateway
El gateway SHALL exponer un canal de notificaciones de escritorio (el mismo
mecanismo notify-send/D-Bus del budget) configurable en `gateway.yaml`:

```yaml
notificaciones:
  desktop: true            # false => sin notificaciones de eventos (default true)
  eventos:
    lifecycle: true        # arranque y parada graceful
    model_change: true     # el modelo seleccionado cambia entre peticiones
    provider_change: true  # el proveedor seleccionado cambia entre peticiones
    tier_change: true      # cambia entre proveedor free y paid
```

Si la clave `notificaciones` no está presente, `desktop` SHALL ser true y todos
los `eventos` SHALL estar activos. Sin D-Bus disponible, las notificaciones
SHALL degradar a INFO/WARN en el journal sin error. Ninguna notificación de
evento SHALL bloquear ni retrasar la petición que la origina (se envía en
background tras completarla).

#### Scenario: arranque y parada
- Given `eventos.lifecycle: true` y sesión D-Bus disponible
- When el gateway arranca y luego se detiene de forma graceful
- Then se emiten las notificaciones "gateway iniciado" y "gateway detenido"

#### Scenario: cambio de modelo entre peticiones
- Given `eventos.model_change: true`
- When dos peticiones consecutivas resuelven a modelos distintos
- Then se emite una notificación indicando el modelo anterior y el nuevo

#### Scenario: sin cambio, sin notificación
- Given `eventos.tier_change: true`
- When N peticiones consecutivas usan el mismo tier (free o paid)
- Then solo la primera genera notificación; las demás, ninguna

#### Scenario: ráfaga de cambios con debounce
- Given cambios de modelo en más de 5 peticiones dentro de 60 s
- When el debounce de 60 s está activo
- Then se agrupan en una única notificación "N cambios de modelo en 60 s"

#### Scenario: petición no se retrasa
- Given cualquier notificación de evento pendiente
- When se completa una petición
- Then la latencia de la petición no incluye el tiempo de envío de la notificación

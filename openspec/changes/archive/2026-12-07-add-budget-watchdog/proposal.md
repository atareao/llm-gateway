# Proposal: add-budget-watchdog

## Why

El 2026-12-07 una sesión de OpenCode en bucle de tool-calls gastó ~7 USD en ~2 h
via OpenRouter (ruta `code`, modelo `z-ai/glm-5.3-flash`) sin que nadie lo notara.
El gateway ya registra `cost_usd` por petición en el evento `gateway_requests`,
pero nadie agrega ese gasto ni alerta. El watchdog debe vivir **integrado en el
llm-gateway**, que es quien tiene la contabilidad exacta.

## Objetivo

Vigilar el gasto acumulado del día en proveedores remotos y reaccionar de forma
gradual: WARN en log, gauge en `/metrics` y (opcional) degradación de rutas remotas.

## Alcance

- Nuevo módulo `budget` en el gateway: acumulador diario de `cost_usd` de las
  peticiones atendidas por proveedores remotos (no cuenta inferencia local).
- Config en `gateway.yaml`:

```yaml
budget:
  daily_usd: 5.0        # umbral; si falta la clave, watchdog desactivado
  on_exceed: log        # log | metric | degrade
  persist: true         # snapshot del acumulador a disco (sobrevive restarts)
```

- Métricas nuevas en `/metrics`: `gateway_budget_spent_usd` (gauge) y
  `gateway_budget_remaining_usd`.
- Al superar `daily_usd`:
  - `log` (default): WARN en journal cada 60 s (no por petición).
  - `notify`: notificación de escritorio (notify-send vía D-Bus), una vez por
    cruce del umbral, **ademáis del WARN del log** (aditivo, nunca exclusivo);
    sin D-Bus el WARN del journal se emite igual.
  - `degrade`: responder HTTP 429 a peticiones que enruten a proveedor remoto;
    las rutas que resuelven a inferencia local siguen atendiendo (failover
    hacia lo barato).
- Reset del acumulador a medianoche hora local.
- Snapshot ligero (`{date, spent_usd}`) en el directorio de datos del gateway;
  al arrancar, si `date` es hoy, se recupera el gasto.
- Canal general de notificaciones de escritorio reutilizando el mismo mecanismo
  D-Bus, con eventos configurables: lifecycle (arranque/parada), cambio de
  modelo, cambio de proveedor y cambio de tier free/paid. Anti-spam: solo se
  notifica el cambio entre peticiones consecutivas y con debounce de 60 s para
  ráfagas; el envío es en background y no añade latencia a la petición.

## Fuera de alcance

- Notificar pausa del proceso (SIGSTOP): el proceso no puede detectarla; lo
  cubriría un unit de systemd aparte si se necesita.
- Cortar proveedor por API key / cuota externa.
- Dashboard o UI; el consumo se observa por `/metrics` y journal.
- Límites por ruta o por cliente (posible follow-up).

## Riesgos

- Falsos positivos si el precio del modelo es desconocido (hoy `∞`): esas
  peticiones se contabilizan con su coste real conocido; si es desconocido, se
  ignora y se registra WARN puntual la primera vez por (proveedor, modelo).
- `degrade` puede romper flujos del usuario: solo se activa si se pide
  explícitamente en config.

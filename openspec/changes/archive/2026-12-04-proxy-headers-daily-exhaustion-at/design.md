# Design: Heurística de agotamiento diario con reloj inyectado

## Contexto

`headers_show_daily_exhaustion` (`src/proxy.rs`) decide si unas cabeceras indican agotamiento diario. Hoy lee el reloj dos veces: dentro de `epoch_ms_to_system_time` y de nuevo con `SystemTime::now()` al comparar contra `QUOTA_RESET_HORIZON` (5 min). En el borde del horizonte las dos lecturas pueden discrepar. Además, `next_utc_midnight_system_time()` (`src/discovery.rs`) quedó sin uso interno tras #49.

## Decisión

- Añadir `headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` puro, que usa `epoch_ms_to_system_time_at(now, ...)` y compara `deadline.duration_since(now) > QUOTA_RESET_HORIZON`.
- `headers_show_daily_exhaustion(headers, reset_ms)` queda como envoltorio de una sola lectura `SystemTime::now()`.
- Retirar `next_utc_midnight_system_time()`: no tiene consumidores fuera de su test y `next_utc_midnight_at(now)` cubre el cálculo. Es un **BREAKING** de API interna, no de API HTTP.
- Mantener `quota_deadline(...)` y `epoch_ms_to_system_time(...)` con sus firmas actuales.

## Alternativas descartadas

- **Inyectar un trait de reloj**: sobreingeniería; el helper puro ya da determinismo.
- **Conservar `next_utc_midnight_system_time()` documentándola**: mantiene API muerta y un test que solo prueba el envoltorio; se retira.

## Consecuencias

- Tests deterministas con `now` fijo, sin `sleep` ni reloj real.
- Sin cambio de comportamiento del gate ni de `MAX_QUOTA_GATE`.
- El comentario NTP existente se conserva y se traslada al helper puro.

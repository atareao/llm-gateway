# Gate de cuota free — suspend/resume (Issue #47)

## Qué es
El gate de cuota free es un mecanismo global que, cuando la cuota diaria de OpenRouter free se agota (HTTP 429 con `limit_source: openrouter_free_tier_daily`), marca el tier free como no disponible hasta el reset (00:00 UTC o el `X-RateLimit-Reset` que llegue). Mientras el gate está abierto, las rutas `code`/`architect`/`writer` se sirven por el tier de pago.

## Problema (Issue #47)
El deadline del gate se almacenaba en `std::time::Instant`, que es un reloj **monotónico** que **no avanza durante suspend/resume** (sleep/hibernate). Al despertar el equipo, `Instant::now()` seguía mostrando el mismo instante que antes del sueño, por lo que el deadline (calculado antes del sueño) seguía "en el futuro" y el gate permanecía abierto incorrectamente —aunque en tiempo real ya hubieran pasado horas y la cuota se hubiera reseteado.

Observado en producción: tras un suspend/resume, el gate quedó 5h abierto aunque la cuota se reseteaba a las 00:00 UTC.

## Solución
Reemplazar `Instant` por `SystemTime` (reloj de pared) en:
- `Registry::free_quota_exhausted_until: RwLock<Option<SystemTime>>`
- `quota_deadline(reset_epoch_ms) -> Option<SystemTime>`
- `epoch_ms_to_system_time(epoch_ms) -> Option<SystemTime>`
- `next_utc_midnight_system_time() -> SystemTime`
- `Registry::open_quota_gate(deadline: SystemTime)`
- `Registry::quota_gate_open()` — compara contra `SystemTime::now()`

`SystemTime` avanza durante suspend/resume (refleja el tiempo real transcurrido), por lo que al despertar el deadline ya vencido se detecta correctamente y el gate se cierra.

## Ficheros implicados
- `src/discovery.rs` — tipo del campo, funciones de deadline, métodos del gate, tests.
- `src/proxy.rs` — `headers_show_daily_exhaustion` usa `epoch_ms_to_system_time`.

## Config
Sin cambios de configuración. El comportamiento es automático.

## Tests
- `quota_gate_survives_suspend_resume` — gate abierto con deadline corto expira tras sleep (SystemTime avanza).
- `quota_gate_expires_in_real_time` — expiración en tiempo real.
- `quota_deadline_returns_system_time` — devuelve SystemTime, acota a 24h, None si reset pasado.
- `epoch_ms_to_system_time_handles_past_future` — conversión epoch→SystemTime.
- `next_utc_midnight_system_time_is_future` — próxima medianoche futura.
- `open_quota_gate_accepts_system_time`, `close_quota_gate_closes_immediately`.

## Nota operativa
Mientras el gate esté abierto, `code`/`architect`/`writer` van por pago. Para forzar el comportamiento antiguo de reparto: `discovery.rotation: true` en el backend free (sin recompilar).

## Follow-ups
- Considerar si `SystemTime` puede ir hacia atrás (NTP, ajuste manual) — el peor caso es que el gate cierre antes de tiempo (servir free con cuota agotada), lo cual es el modo de fallo seguro (el sondeo periódico lo reabriría con el siguiente 429).

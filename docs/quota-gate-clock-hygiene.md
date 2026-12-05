# Higiene temporal del gate de cuota free

## Qué es

Refactor interno del cálculo del deadline del gate de cuota free (Issue #49, continuación del fix #47). No cambia el comportamiento del gate: elimina lecturas múltiples de `SystemTime::now()` dentro del mismo cálculo y documenta el riesgo residual de salto de reloj.

## Ficheros implicados

- `src/discovery.rs` — helpers puros y envoltorios públicos de cuota.
- `src/proxy.rs` — comentario NTP en `headers_show_daily_exhaustion`.
- `openspec/changes/quota-gate-clock-hygiene/` — proposal, design, delta de spec y tareas.
- `plans/PLAN-018.md` — plan de la sesión.

## Cómo funciona

El deadline se calcula ahora en funciones puras que reciben el instante de referencia:

| Función | Rol |
|---|---|
| `next_utc_midnight_at(now)` | siguiente `00:00 UTC` a partir de `now` |
| `epoch_ms_to_system_time_at(now, epoch_ms)` | `Some(target)` si es futuro respecto a `now`; si no, `None` |
| `quota_deadline_at(now, reset_epoch_ms)` | valida el reset, aplica fallback de medianoche y acota a `MAX_QUOTA_GATE` |

Los envoltorios públicos conservan su firma y leen el reloj **una sola vez** *(estado tras #49; `next_utc_midnight_system_time` se retiró en #51 — ver [proxy-headers-daily-exhaustion-at](proxy-headers-daily-exhaustion-at.md))*:

```rust
pub fn epoch_ms_to_system_time(epoch_ms: u64) -> Option<SystemTime> {
    epoch_ms_to_system_time_at(SystemTime::now(), epoch_ms)
}

pub fn next_utc_midnight_system_time() -> SystemTime {
    next_utc_midnight_at(SystemTime::now())
}

pub fn quota_deadline(reset_epoch_ms: Option<u64>) -> Option<SystemTime> {
    quota_deadline_at(SystemTime::now(), reset_epoch_ms)
}
```

Antes, `next_utc_midnight_system_time` leía el reloj dos veces y `quota_deadline` volvía a leerlo al delegar; en el borde exacto de medianoche las lecturas podían caer en días distintos y desplazar el deadline hasta ~24 h.

## Variables y configuración

Ninguna. Sin cambios en `gateway.yaml`, variables de entorno ni API.

## Cómo habilitar / desplegar

Nada especial: `cargo build --release` y copiar el binario a `~/.local/bin/llm-gateway` (parar antes el servicio para evitar `ETXTBSY`), luego `systemctl --user restart llm-gateway`.

## Decisiones

- Helpers puros en lugar de un trait de reloj: determinismo en tests sin sobreingeniería.
- Se mantiene `epoch_ms_to_system_time` pública porque `src/proxy.rs` la usa.
- Se elimina la comprobación redundante `deadline <= now` de `quota_deadline`: `epoch_ms_to_system_time_at` ya rechaza el pasado y `next_utc_midnight_at` siempre devuelve un instante futuro.

## Follow-ups

- ~~`next_utc_midnight_system_time()` queda sin uso interno (solo lo referencia su test); se mantiene como API pública. Evaluar su retirada en un change futuro.~~ ✅ RESUELTO (#51, [proxy-headers-daily-exhaustion-at](proxy-headers-daily-exhaustion-at.md)): API retirada.
- ~~`headers_show_daily_exhaustion` sigue haciendo dos lecturas de reloj separadas por microsegundos; extraer un `_at(now, …)` determinista queda como mejora futura.~~ ✅ RESUELTO (#51, [proxy-headers-daily-exhaustion-at](proxy-headers-daily-exhaustion-at.md)): helper `_at` con reloj inyectado.

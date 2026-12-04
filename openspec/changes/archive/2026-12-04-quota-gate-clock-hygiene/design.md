# Design: Higiene temporal del gate de cuota free

## Contexto

`src/discovery.rs` calcula el deadline del gate con `SystemTime`. Hoy `next_utc_midnight_system_time()` llama a `SystemTime::now()` dos veces (una para los segundos epoch y otra para el valor devuelto) y `quota_deadline()` vuelve a leer el reloj al delegar. En el borde exacto de medianoche las dos lecturas pueden caer en días distintos y desplazar el deadline hasta ~24 h.

## Decisión

Separar cálculo y lectura de reloj:

- `fn next_utc_midnight_at(now: SystemTime) -> SystemTime`
- `fn quota_deadline_at(now: SystemTime, reset_epoch_ms: Option<u64>) -> Option<SystemTime>`
- `fn epoch_ms_to_system_time_at(now: SystemTime, epoch_ms: u64) -> Option<SystemTime>`

Las funciones públicas quedan como envoltorios de una sola lectura: `next_utc_midnight_system_time()`, `quota_deadline()`, `epoch_ms_to_system_time()`.

`epoch_ms_to_system_time` se mantiene pública porque `src/proxy.rs` la usa en `headers_show_daily_exhaustion`.

## Alternativas descartadas

- **Inyectar un trait de reloj**: sobreingeniería para cuatro funciones; los helpers puros ya dan determinismo en tests.
- **Leer `now` una vez y pasarlo por parámetro a las funciones públicas**: rompe la API usada por `proxy.rs` y por los tests existentes.

## Consecuencias

- Tests deterministas con `UNIX_EPOCH + Duration` fijos, sin `sleep`.
- Sin cambios de comportamiento observable.
- El comentario NTP en `proxy.rs` documenta el único riesgo residual (saltos de reloj), que ya existía con `SystemTime`.
- Riesgo: ninguno funcional; solo refactor interno. Cobertura: los tests existentes de #47 deben seguir verdes sin modificarse.

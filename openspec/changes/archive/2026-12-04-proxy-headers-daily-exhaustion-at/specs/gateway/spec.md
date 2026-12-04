# Delta de Especificación: proxy-headers-daily-exhaustion-at

## ADDED Requirements

### Requirement: Heurística de agotamiento diario determinista mediante reloj inyectado

`headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` SHALL ser una función pura en `src/proxy.rs` que decida si las cabeceras indican agotamiento **diario** usando únicamente el instante `now` recibido. La función MUST devolver `true` solo cuando se cumplan ambas condiciones:

- `x-ratelimit-remaining` está presente, se puede interpretar como `f64` tras `trim()` y vale exactamente `0.0`.
- `reset_ms` está presente y representa un instante estrictamente futuro respecto a `now`, cuya distancia a `now` es estrictamente mayor que `QUOTA_RESET_HORIZON`.

En cualquier otro caso (cabecera ausente o no numérica, `remaining` distinto de cero, `reset_ms` ausente, `reset_ms` en el pasado o en el horizonte exacto) MUST devolver `false`.

`headers_show_daily_exhaustion(headers: &HeaderMap, reset_ms: Option<u64>) -> bool` SHALL conservar su firma pública y SHALL obtener `SystemTime::now()` exactamente una vez antes de delegar en `headers_show_daily_exhaustion_at`.

#### Scenario: `remaining` ausente
- **GIVEN** un `now` fijo y cabeceras sin `x-ratelimit-remaining`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset futuro lejano
- **THEN** devuelve `false`

#### Scenario: `remaining=0` sin `reset_ms`
- **GIVEN** un `now` fijo y cabeceras con `x-ratelimit-remaining: 0` pero `reset_ms = None`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, None)`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` en el pasado
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` anterior a `now`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` futuro dentro de `QUOTA_RESET_HORIZON`
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` posterior a `now` pero a menos de `QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`

#### Scenario: `reset_ms` futuro más allá de `QUOTA_RESET_HORIZON`
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` posterior a `now` y a más de `QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `true`

#### Scenario: `reset_ms` exactamente en el horizonte
- **GIVEN** un `now` fijo, `x-ratelimit-remaining: 0` y un `reset_ms` igual a `now + QUOTA_RESET_HORIZON`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))`
- **THEN** devuelve `false`, porque la comparación es estricta (`>`)

#### Scenario: `remaining=0.0` con espacios
- **GIVEN** un `now` fijo y la cabecera `x-ratelimit-remaining: " 0.0 "`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset a más de `QUOTA_RESET_HORIZON`
- **THEN** devuelve `true`

#### Scenario: `remaining` no numérico
- **GIVEN** un `now` fijo y la cabecera `x-ratelimit-remaining: "n/a"`
- **WHEN** se llama `headers_show_daily_exhaustion_at(now, headers, Some(reset_ms))` con un reset a más de `QUOTA_RESET_HORIZON`
- **THEN** devuelve `false`

#### Scenario: El envoltorio público lee el reloj una sola vez y delega
- **GIVEN** unas cabeceras y un `reset_ms` dados
- **WHEN** se llama `headers_show_daily_exhaustion(headers, reset_ms)`
- **THEN** obtiene `SystemTime::now()` exactamente una vez
- **AND** el resultado coincide con `headers_show_daily_exhaustion_at(now, headers, reset_ms)` para ese `now`

## MODIFIED Requirements

### Requirement: Referencia temporal única en el cálculo del deadline de cuota

El cálculo del deadline del gate de cuota free MUST usar una única lectura de reloj por invocación pública. Para ello:

- `next_utc_midnight_at(now: SystemTime) -> SystemTime` SHALL ser una función pura que derive el siguiente `00:00 UTC` a partir de `now`.
- `quota_deadline_at(now: SystemTime, reset_epoch_ms: Option<u64>) -> Option<SystemTime>` SHALL ser una función pura que valide `reset_epoch_ms`, aplique el fallback de medianoche y acote a `MAX_QUOTA_GATE`, todo con el mismo `now`.
- `epoch_ms_to_system_time_at(now: SystemTime, epoch_ms: u64) -> Option<SystemTime>` SHALL ser una función pura que devuelva `None` si el instante no es futuro respecto a `now`.
- `quota_deadline(...)` y `epoch_ms_to_system_time(...)` SHALL conservar sus firmas públicas y SHALL obtener `SystemTime::now()` exactamente una vez antes de delegar en el helper puro correspondiente.
- `next_utc_midnight_system_time()` SHALL eliminarse; `next_utc_midnight_at(now)` es la única fuente de la próxima medianoche UTC.
- El comportamiento del gate MUST NOT cambiar: reset en el pasado sigue devolviendo `None` y `MAX_QUOTA_GATE` (24 h) sigue acotando el resultado.

#### Scenario: Fallback de medianoche acotado a 24 horas
- **GIVEN** un instante de referencia `now` fijo
- **WHEN** se llama `next_utc_midnight_at(now)`
- **THEN** el resultado es estrictamente posterior a `now`
- **AND** la diferencia es menor o igual a 24 horas

#### Scenario: Reset futuro se respeta y se acota
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` a 2 horas de `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** el deadline devuelto es exactamente `now + 2h`

#### Scenario: Reset a más de 24 horas se acota a MAX_QUOTA_GATE
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` a 30 horas de `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** el deadline devuelto es `now + 24h`

#### Scenario: Reset en el pasado no abre el gate
- **GIVEN** un instante de referencia `now` fijo y un `reset_epoch_ms` 1 hora anterior a `now`
- **WHEN** se llama `quota_deadline_at(now, Some(reset_epoch_ms))`
- **THEN** devuelve `None`

#### Scenario: Ausencia de reset usa la medianoche UTC
- **GIVEN** un instante de referencia `now` fijo
- **WHEN** se llama `quota_deadline_at(now, None)`
- **THEN** devuelve `Some(next_utc_midnight_at(now))`

#### Scenario: Retirada de `next_utc_midnight_system_time`
- **GIVEN** el código de `src/discovery.rs`
- **WHEN** se busca `next_utc_midnight_system_time`
- **THEN** la función ya no existe
- **AND** `next_utc_midnight_at(now)` sigue siendo la fuente de la próxima medianoche UTC

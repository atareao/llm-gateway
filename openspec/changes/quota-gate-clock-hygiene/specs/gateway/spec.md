# Delta de Especificación: quota-gate-clock-hygiene

## ADDED Requirements

### Requirement: Referencia temporal única en el cálculo del deadline de cuota

El cálculo del deadline del gate de cuota free MUST usar una única lectura de reloj por invocación pública. Para ello:

- `next_utc_midnight_at(now: SystemTime) -> SystemTime` SHALL ser una función pura que derive el siguiente `00:00 UTC` a partir de `now`.
- `quota_deadline_at(now: SystemTime, reset_epoch_ms: Option<u64>) -> Option<SystemTime>` SHALL ser una función pura que valide `reset_epoch_ms`, aplique el fallback de medianoche y acote a `MAX_QUOTA_GATE`, todo con el mismo `now`.
- `epoch_ms_to_system_time_at(now: SystemTime, epoch_ms: u64) -> Option<SystemTime>` SHALL ser una función pura que devuelva `None` si el instante no es futuro respecto a `now`.
- `next_utc_midnight_system_time()`, `quota_deadline(...)` y `epoch_ms_to_system_time(...)` SHALL conservar sus firmas públicas y SHALL obtener `SystemTime::now()` exactamente una vez antes de delegar en el helper puro correspondiente.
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

### Requirement: La heurística de agotamiento diario documenta el efecto de un salto de reloj

`headers_show_daily_exhaustion` en `src/proxy.rs` MUST incluir un comentario que indique que `SystemTime` es reloj de pared y puede saltar (ajuste NTP o cambio manual), y que la heurística compara un instante absoluto contra el horizonte, no un intervalo, por lo que un salto no invalida la decisión más allá de ese umbral.

#### Scenario: Documentación presente en el código
- **GIVEN** la función `headers_show_daily_exhaustion`
- **WHEN** se revisa su documentación
- **THEN** el comentario menciona NTP y la razón por la que la comparación absoluta es segura

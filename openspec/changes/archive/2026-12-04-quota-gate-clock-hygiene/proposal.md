# Change: Higiene temporal del gate de cuota free

## Why

El fix #47 (PR #48) migró el gate de cuota free de `Instant` a `SystemTime`. La auditoría de `@rust-reviewer` aprobó el cambio, pero dejó hallazgos INFO no bloqueantes: varias funciones leen el reloj más de una vez en el mismo cálculo, lo que introduce micro-races de borde de medianoche, y falta documentar el efecto de un salto NTP en la heurística de cabeceras.

## What Changes

- Introducir helpers puros que reciben el instante de referencia como parámetro (`next_utc_midnight_at`, `quota_deadline_at`, `epoch_ms_to_system_time_at`) y hacer que las funciones públicas actuales lean `SystemTime::now()` una sola vez y deleguen en ellos.
- Mantener sin cambios las firmas públicas: `next_utc_midnight_system_time() -> SystemTime`, `quota_deadline(Option<u64>) -> Option<SystemTime>`, `epoch_ms_to_system_time(u64) -> Option<SystemTime>`.
- Documentar en `headers_show_daily_exhaustion` (src/proxy.rs) que `SystemTime` puede saltar por NTP y por qué la heurística no depende de una medida de intervalo.
- Confirmar (sin cambios esperados) que los imports `Instant` siguen en uso; no eliminar ninguno si se usa.

## Impact

- Affected specs: `gateway` (sin cambio de comportamiento observable).
- Affected code: `src/discovery.rs` (helpers + tests), `src/proxy.rs` (solo comentario).
- Issue: #49. Antecedente: #47 / PR #48 / commit `93e3ff3`.
- Sin cambios de configuración, sin migraciones, sin cambios de API.

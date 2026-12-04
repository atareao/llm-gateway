# Proposal

## Why

La auditoría de #49 (PR #50) dejó dos follow-ups INFO sin cerrar, recogidos en #51: `headers_show_daily_exhaustion` en `src/proxy.rs` hace dos lecturas de reloj en la misma decisión (micro-race de borde) y `next_utc_midnight_system_time()` en `src/discovery.rs` quedó sin uso interno tras #49. Cerrarlos ahora elimina deuda técnica y deja la heurística determinista y testeable.

## What Changes

- Extraer el helper puro `headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` en `src/proxy.rs`, con la lógica actual y comparación estricta contra `QUOTA_RESET_HORIZON`.
- Convertir `headers_show_daily_exhaustion(headers, reset_ms)` en envoltorio que lee `SystemTime::now()` exactamente una vez y delega en el helper puro.
- **BREAKING** (API interna): retirar `next_utc_midnight_system_time()` de `src/discovery.rs`; `next_utc_midnight_at(now)` sigue siendo la única fuente de la próxima medianoche UTC. `quota_deadline(...)` y `epoch_ms_to_system_time(...)` conservan sus firmas públicas.
- Añadir tests deterministas para el helper y el envoltorio, sin `sleep` ni reloj real.
- Actualizar el delta de la spec `gateway` (requisito nuevo + requisito de referencia temporal única modificado).

## Capabilities

### New Capabilities

Ninguna.

### Modified Capabilities

- `gateway`: se añade el requisito de la heurística de agotamiento diario determinista con reloj inyectado y se modifica el requisito de referencia temporal única para retirar `next_utc_midnight_system_time`.

## Impact

- Affected specs: `gateway` (cambio de API interna observable en tests; sin cambio de comportamiento del gate).
- Affected code: `src/proxy.rs` (helper + envoltorio + tests), `src/discovery.rs` (retirada de función y su test).
- Sin cambios de configuración, migraciones ni API HTTP.
- Issue: #51. Antecedentes: #47, #49, PR #48, PR #50.

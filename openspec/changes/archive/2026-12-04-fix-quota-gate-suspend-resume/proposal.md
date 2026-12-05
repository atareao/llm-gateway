# Propuesta de Cambio: fix-quota-gate-suspend-resume

## Why
El gate de cuota free usa `std::time::Instant` para almacenar el deadline hasta el cual el tier free debe saltarse. `Instant` **no avanza durante la suspensión del sistema** (sleep/hibernate). Cuando el equipo despierta, el deadline calculado antes del sueño sigue "en el futuro" según `Instant::now()`, aunque en tiempo real (wall-clock) ya haya pasado (ej. 5 horas después). Resultado: el gate permanece abierto incorrectamente, bloqueando el tier free hasta que el sondeo periódico lo cierre (o hasta que pase el `MAX_QUOTA_GATE` de 24h).

Este es un bug de corrección observado en producción (Issue #47): tras suspend/resume, el gate quedó 5h abierto aunque la cuota se hubiera reseteado a medianoche UTC.

## What
Cambiar el almacenamiento y comparación de deadlines del gate de cuota free de `Instant` a `SystemTime` (reloj de pared), que sí avanza durante suspend/resume.

## Scope
- `src/discovery.rs`: cambiar el tipo de `free_quota_exhausted_until` de `Option<Instant>` a `Option<SystemTime>`.
- Funciones afectadas: `quota_deadline`, `epoch_ms_to_instant` → `epoch_ms_to_system_time`, `next_utc_midnight` → `next_utc_midnight_system_time`, `open_quota_gate`, `quota_gate_open`, `close_quota_gate`.
- Tests en `discovery.rs` y `proxy.rs` que usan `Instant` para el gate.

## Impact
- **BREAKING**: Firma pública de `quota_deadline` cambia de `Option<Instant>` a `Option<SystemTime>`.
- Callers en `proxy.rs` (`refresh_free_quota` / `poll_free_quota`) deben adaptarse.
- No hay cambios en config, API pública, ni base de datos.

## Contracts
- `pub fn quota_deadline(reset_epoch_ms: Option<u64>) -> Option<SystemTime>`
- `pub fn epoch_ms_to_system_time(epoch_ms: u64) -> Option<SystemTime>`
- `pub fn next_utc_midnight_system_time() -> SystemTime`
- `Registry::open_quota_gate(&self, deadline: SystemTime)`
- `Registry::quota_gate_open(&self) -> bool` (sin cambios en firma)
- `Registry::close_quota_gate(&self)` (sin cambios en firma)

## Scenarios (BDD)

### Scenario 1: Gate se abre y cierra correctamente en tiempo real
**Given** el gate está cerrado
**When** se abre con deadline = ahora + 100ms (SystemTime)
**Then** `quota_gate_open()` devuelve `true`
**When** pasan 150ms en reloj real
**Then** `quota_gate_open()` devuelve `false`

### Scenario 2: Gate sobrevive a suspend/resume simulado
**Given** el gate está abierto con deadline = ahora + 1 hora (SystemTime)
**When** el sistema "duerme" 2 horas (simulado avanzando `SystemTime` manualmente o mockeando)
**When** el sistema "despierta"
**Then** `quota_gate_open()` devuelve `false` (el deadline real ya pasó)

### Scenario 3: Gate no se abre si reset_epoch_ms es pasado
**Given** `reset_epoch_ms` = epoch de hace 1 hora
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `None` (no abre gate por reset en el pasado)

### Scenario 4: Gate respeta MAX_QUOTA_GATE (24h)
**Given** `reset_epoch_ms` = epoch de dentro de 30 horas
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** deadline devuelto = ahora + 24h (acotado por MAX_QUOTA_GATE)

### Scenario 5: close_quota_gate cierra el gate inmediatamente
**Given** el gate está abierto
**When** se llama `close_quota_gate()`
**Then** `quota_gate_open()` devuelve `false`

## Risks
- Tests existentes usan `Instant` y `thread::sleep`; deben migrarse a `SystemTime` + mock de reloj o `tokio::time::pause`.
- `proxy.rs` llama a `open_quota_gate` con `Instant`; debe convertirse a `SystemTime`.
- Compatibilidad: si hay código externo que use `quota_deadline`, romperá (pero es `pub` solo dentro del crate).

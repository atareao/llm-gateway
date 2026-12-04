# Delta de Especificación: fix-quota-gate-suspend-resume

## ADDED Requirements

### Requirement: El gate de cuota free DEBE usar tiempo de reloj real (SystemTime) para sobrevivir a suspend/resume
El gate de cuota free MUST almacenar y comparar deadlines usando `SystemTime` (reloj de pared) en lugar de `Instant` (monotónico), porque `Instant` no avanza durante suspend/resume del sistema.

#### Scenario: Gate se abre y cierra correctamente en tiempo real
**Given** el gate está cerrado
**When** se abre con deadline = ahora + 100ms (SystemTime)
**Then** `quota_gate_open()` devuelve `true`
**When** pasan 150ms en reloj real
**Then** `quota_gate_open()` devuelve `false`

#### Scenario: Gate sobrevive a suspend/resume simulado
**Given** el gate está abierto con deadline = ahora + 1 hora (SystemTime)
**When** el sistema "duerme" 2 horas (simulado avanzando `SystemTime` manualmente o mockeando)
**When** el sistema "despierta"
**Then** `quota_gate_open()` devuelve `false` (el deadline real ya pasó)

#### Scenario: Gate no se abre si reset_epoch_ms es pasado
**Given** `reset_epoch_ms` = epoch de hace 1 hora
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `None` (no abre gate por reset en el pasado)

#### Scenario: Gate respeta MAX_QUOTA_GATE (24h)
**Given** `reset_epoch_ms` = epoch de dentro de 30 horas
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** deadline devuelto = ahora + 24h (acotado por MAX_QUOTA_GATE)

#### Scenario: close_quota_gate cierra el gate inmediatamente
**Given** el gate está abierto
**When** se llama `close_quota_gate()`
**Then** `quota_gate_open()` devuelve `false`

## ADDED Requirements

### Requirement: `epoch_ms_to_instant` DEBE renombrarse a `epoch_ms_to_system_time` con retorno `Option<SystemTime>`
La función de conversión de epoch milliseconds MUST devolver `SystemTime` en lugar de `Instant`.

#### Scenario: Conversión de epoch ms a SystemTime
**Given** `epoch_ms` en el futuro
**When** se llama `epoch_ms_to_system_time(epoch_ms)`
**Then** devuelve `Some(SystemTime)` correspondiente
**Given** `epoch_ms` en el pasado
**When** se llama `epoch_ms_to_system_time(epoch_ms)`
**Then** devuelve `None`

### Requirement: `next_utc_midnight` DEBE renombrarse a `next_utc_midnight_system_time` con retorno `SystemTime`
La función que calcula la próxima medianoche UTC MUST devolver `SystemTime`.

#### Scenario: Próxima medianoche UTC como SystemTime
**When** se llama `next_utc_midnight_system_time()`
**Then** devuelve `SystemTime` > `SystemTime::now()`
**Then** el valor corresponde a 00:00 UTC del próximo día

## ADDED Requirements

### Requirement: `quota_deadline` DEBE devolver `Option<SystemTime>` en lugar de `Option<Instant>`
La función pública `quota_deadline` MUST cambiar su tipo de retorno para usar tiempo de reloj real.

#### Scenario: Deadline calculado con SystemTime
**Given** `reset_epoch_ms` válido en futuro
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `Some(SystemTime)` ≤ ahora + MAX_QUOTA_GATE
**Given** `reset_epoch_ms` en pasado
**When** se llama `quota_deadline(Some(reset_epoch_ms))`
**Then** devuelve `None`

### Requirement: `Registry::open_quota_gate` DEBE aceptar `SystemTime` en lugar de `Instant`
El método para abrir el gate de cuota MUST recibir `SystemTime`.

#### Scenario: Abrir gate con SystemTime
**Given** registry con `respect_daily_quota = true`
**When** se llama `open_quota_gate(deadline)` con `deadline = SystemTime::now() + 1h`
**Then** `quota_gate_open()` devuelve `true`

### Requirement: `Registry::quota_gate_open` DEBE comparar contra `SystemTime::now()`
La verificación de si el gate está abierto MUST usar tiempo de reloj real.

#### Scenario: Gate expira en tiempo real
**Given** gate abierto con deadline = ahora + 50ms
**When** pasan 100ms en reloj real
**Then** `quota_gate_open()` devuelve `false`

## ADDED Requirements

### Requirement: Tipo interno `free_quota_exhausted_until` DEBE cambiar a `RwLock<Option<SystemTime>>`
El campo que almacena el deadline del gate de cuota free MUST usar `SystemTime`.

#### Scenario: Almacenamiento de deadline en SystemTime
**Given** registry nuevo
**When** se inspecciona el tipo de `free_quota_exhausted_until`
**Then** es `RwLock<Option<SystemTime>>`

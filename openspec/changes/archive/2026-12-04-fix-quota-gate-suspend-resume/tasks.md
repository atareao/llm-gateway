# Tasks: fix-quota-gate-suspend-resume

## TDD Checklist

### 1. RED — Tests que fallan (nuevos/actualizados)

- [ ] **Test 1.1**: `quota_deadline_returns_system_time` — verifica que `quota_deadline` devuelve `Option<SystemTime>` y acota a MAX_QUOTA_GATE.
- [ ] **Test 1.2**: `quota_gate_survives_suspend_resume` — simula suspend/resume avanzando `SystemTime` (con `tokio::time::pause` o mock); gate debe cerrarse si deadline real pasó.
- [ ] **Test 1.3**: `epoch_ms_to_system_time_handles_past_future` — reset en pasado → `None`; reset en futuro → `Some(SystemTime)`.
- [ ] **Test 1.4**: `next_utc_midnight_system_time_is_future` — devuelve `SystemTime` > ahora.
- [ ] **Test 1.5**: `open_quota_gate_accepts_system_time` — abre gate con `SystemTime`; `quota_gate_open` true.
- [ ] **Test 1.6**: `quota_gate_open_compares_system_time` — gate abierto expira correctamente en tiempo real.
- [ ] **Test 1.7**: `close_quota_gate_closes_immediately` — gate abierto → `close_quota_gate` → `quota_gate_open` false.
- [ ] **Test 1.8**: `quota_gate_respects_max_quota_gate` — deadline > 24h se acota a 24h.

### 2. GREEN — Implementación mínima

- [ ] **Impl 2.1**: Cambiar `free_quota_exhausted_until` a `RwLock<Option<SystemTime>>` en `Registry`.
- [ ] **Impl 2.2**: Renombrar `epoch_ms_to_instant` → `epoch_ms_to_system_time`, devolver `Option<SystemTime>`.
- [ ] **Impl 2.3**: Renombrar `next_utc_midnight` → `next_utc_midnight_system_time`, devolver `SystemTime`.
- [ ] **Impl 2.4**: Cambiar `quota_deadline` para devolver `Option<SystemTime>`.
- [ ] **Impl 2.5**: Cambiar `open_quota_gate(&self, deadline: SystemTime)`.
- [ ] **Impl 2.6**: Cambiar `quota_gate_open` para comparar contra `SystemTime::now()`.
- [ ] **Impl 2.7**: Actualizar `proxy.rs` callers (`refresh_free_quota`, `poll_free_quota`) — ya compatibles si `quota_deadline` devuelve `SystemTime`.
- [ ] **Impl 2.8**: Ejecutar `cargo test` — todos los tests (nuevos + existentes) en verde.
- [ ] **Impl 2.9**: Ejecutar `cargo check` y `cargo clippy --all-targets -- -D warnings` — 0 warnings.

### 3. REFACTOR — Limpieza

- [ ] **Refactor 3.1**: Eliminar imports de `Instant` ya no usados en `discovery.rs` (si aplica).
- [ ] **Refactor 3.2**: Añadir doc comments explicando por qué `SystemTime` (suspend/resume).
- [ ] **Refactor 3.3**: Verificar que tests usan `tokio::time::pause` para control determinista del tiempo.
- [ ] **Refactor 3.4**: `cargo fmt --all -- --check`.

### 4. CONSOLIDATE & ARCHIVE

- [ ] **Archive 4.1**: `openspec validate fix-quota-gate-suspend-resume --strict`
- [ ] **Archive 4.2**: `openspec archive fix-quota-gate-suspend-resume`
- [ ] **Archive 4.3**: Renombrar `plans/PLAN-XXX.md` → `plans/PLAN-XXX-ARCHIVED.md` (si hay plan asociado)
- [ ] **Archive 4.4**: Commit + PR gitflow (feature/fix-quota-gate-suspend-resume → development)

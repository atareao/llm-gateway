# Tasks: quota-gate-clock-hygiene

## TDD Checklist

### 1. RED — Tests que fallan (nuevos, deterministas)

- [x] **Test 1.1**: `next_utc_midnight_at_is_future_and_within_24h` — con `now` fijo, el resultado es > `now` y <= `now + 24h`.
- [x] **Test 1.2**: `next_utc_midnight_at_matches_utc_boundary` — con `now = 2026-12-04T23:59:30Z`, el resultado es `2026-12-05T00:00:00Z`.
- [x] **Test 1.3**: `quota_deadline_at_respects_future_reset` — `now` fijo + reset a 2 h → `now + 2h`.
- [x] **Test 1.4**: `quota_deadline_at_caps_at_max` — reset a 30 h → `now + 24h`.
- [x] **Test 1.5**: `quota_deadline_at_rejects_past_reset` — reset 1 h antes → `None`.
- [x] **Test 1.6**: `quota_deadline_at_none_uses_midnight` — `None` → `Some(next_utc_midnight_at(now))`.
- [x] **Test 1.7**: `epoch_ms_to_system_time_at_handles_past_future` — pasado → `None`, futuro → `Some`.
- [x] **Test 1.8**: ejecutar `cargo test --all-targets` y confirmar que los 7 tests nuevos fallan por ausencia de los helpers (no por error de sintaxis).

### 2. GREEN — Implementación mínima

- [x] **Impl 2.1**: añadir `next_utc_midnight_at(now: SystemTime) -> SystemTime` en `src/discovery.rs`.
- [x] **Impl 2.2**: añadir `epoch_ms_to_system_time_at(now: SystemTime, epoch_ms: u64) -> Option<SystemTime>`.
- [x] **Impl 2.3**: añadir `quota_deadline_at(now: SystemTime, reset_epoch_ms: Option<u64>) -> Option<SystemTime>`.
- [x] **Impl 2.4**: reescribir `next_utc_midnight_system_time`, `quota_deadline` y `epoch_ms_to_system_time` como envoltorios de una sola lectura de `SystemTime::now()`.
- [x] **Impl 2.5**: `cargo test --all-targets` en verde, incluidos los 210 tests previos sin modificarlos.

### 3. REFACTOR / DOCS

- [x] **Docs 3.1**: comentario NTP en `headers_show_daily_exhaustion` (`src/proxy.rs`), sin tocar la lógica.
- [x] **Refactor 3.2**: revisar imports `Instant` en `src/discovery.rs` y `src/proxy.rs`; no eliminar ninguno que siga en uso (verificado: ambos se usan).
- [x] **Refactor 3.3**: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` (0 warnings).
- [x] **Docs 3.4**: crear `docs/quota-gate-clock-hygiene.md` con el resumen del cambio y las funciones nuevas.

### 4. CIERRE

- [ ] **Cierre 4.1**: `openspec validate quota-gate-clock-hygiene --strict`.
- [ ] **Cierre 4.2**: auditoría `@rust-reviewer`.
- [ ] **Cierre 4.3**: rama `feature/quota-gate-clock-hygiene` desde `development`, commits gitmoji, PR a `development` con `Refs: #49`.
- [ ] **Cierre 4.4**: tras merge, `openspec archive quota-gate-clock-hygiene` y `plans/PLAN-018.md` → `plans/PLAN-018-ARCHIVED.md`.

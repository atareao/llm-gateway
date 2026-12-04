# PLAN-019: `headers_show_daily_exhaustion_at` determinista y retirada de API pública sin uso (Issue #51)

Issue: #51 · Change OpenSpec: `proxy-headers-daily-exhaustion-at` · Rama: `feature/proxy-headers-daily-exhaustion-at` (desde `development`) · Precede: PLAN-018-ARCHIVED (#49, PR #50)

## Contexto

La auditoría de #49 dejó dos follow-ups INFO no bloqueantes:

1. `src/proxy.rs:485` `headers_show_daily_exhaustion(headers, reset_ms)` hace dos lecturas de reloj: una dentro de `crate::discovery::epoch_ms_to_system_time` (proxy.rs:495) y otra en `SystemTime::now()` (proxy.rs:498). En el borde de medianoche/NTP la decisión puede usar dos instantes distintos y no es testeable sin reloj real.
2. `src/discovery.rs:283` `pub fn next_utc_midnight_system_time()` quedó sin uso interno tras #49 (solo lo referencia su test `next_utc_midnight_system_time_is_future`, discovery.rs:2596). Es superficie pública del crate lib (`src/lib.rs:8-15`) sin consumidores en `src/`, `tests/` ni binarios.

El patrón ya existe y está probado en `discovery`: helpers puros `*_at(now, …)` (`next_utc_midnight_at` 244, `epoch_ms_to_system_time_at` 256, `quota_deadline_at` 266) con envoltorios que leen el reloj una sola vez (`epoch_ms_to_system_time` 278, `quota_deadline` 292).

## Objetivo

- Aplicar el mismo patrón a `proxy`: función pura con `now` inyectado y envoltorio con una única lectura de reloj.
- Dejar la API pública del crate sin funciones muertas: retirar `next_utc_midnight_system_time()` y su test, actualizando el spec (el requisito actual exige conservar firmas; el delta lo modifica explícitamente).
- Cobertura determinista sin `sleep` ni reloj real.

## Alcance

Dentro:
- `src/proxy.rs`: nueva `fn headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` (privada, pura); `headers_show_daily_exhaustion` pasa a envoltorio de una sola lectura (`let now = SystemTime::now();`).
- `src/discovery.rs`: eliminar `pub fn next_utc_midnight_system_time()` (283-285) y su test (2596); `next_utc_midnight_at` se mantiene.
- Tests nuevos en `src/proxy.rs` (`#[cfg(test)]`, instantes fijos derivados de `UNIX_EPOCH + Duration`, sin `sleep`).
- OpenSpec: delta en `openspec/specs/gateway/spec.md` (requisito 1152/1202: modificado para permitir la retirada).
- Docs: `docs/proxy-headers-daily-exhaustion-at.md` (nuevo) y actualización de § Follow-ups en `docs/quota-gate-clock-hygiene.md:56-59`.
- `plans/PLAN-019.md` → archivar a `plans/PLAN-019-ARCHIVED.md` al cerrar.

Fuera:
- Comportamiento del gate, `MAX_QUOTA_GATE`, `QUOTA_RESET_HORIZON`, configuración, semántica de failover.
- Renombrar o retirar `epoch_ms_to_system_time` (sí tiene uso: proxy.rs:495).

## Decisiones

- **Escenarios del helper**: `remaining` ausente → `false`; `remaining=0` sin `reset_ms` → `false`; `reset` en el pasado → `false`; `reset` futuro pero ≤ `QUOTA_RESET_HORIZON` → `false`; `reset` futuro > horizonte → `true`; `reset` exactamente en el horizonte → `false` (comparación estricta `>`); `remaining=0.0` con espacios → `true`; `remaining` no numérico o distinto de 0 → `false`; wrapper: con reloj real devuelve lo mismo que `_at(SystemTime::now(), …)`.
- **Retirada de `next_utc_midnight_system_time`**: se retira. Es un crate de aplicación no publicado, sin consumidores externos; mantenerla solo para su test contradice el criterio de superficie mínima. El requisito del spec que obligaba a conservar la firma se modifica en el mismo delta, de forma que spec y código no divergen.
- **Nombre del change**: `proxy-headers-daily-exhaustion-at` (un change por PR, como #49).

## Tareas (TDD)

1. [ ] Crear rama `feature/proxy-headers-daily-exhaustion-at` desde `development` actualizado.
2. [ ] RED: añadir en `src/proxy.rs` los tests del helper `_at` y del envoltorio (9 escenarios de arriba) con instantes fijos; `cargo test --all-targets` falla por símbolo inexistente.
3. [ ] GREEN: implementar `headers_show_daily_exhaustion_at` pura y convertir `headers_show_daily_exhaustion` en envoltorio de una sola lectura; tests pasan.
4. [ ] GREEN: retirar `next_utc_midnight_system_time()` y su test; `cargo test --all-targets` verde sin referencias residuales (`rg next_utc_midnight_system_time`).
5. [ ] REFACTOR: actualizar rustdoc (nota NTP: una sola lectura, el `_at` es puro) y el comentario de cabecera; `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings` a 0 warnings.
6. [ ] OpenSpec: `openspec validate proxy-headers-daily-exhaustion-at --strict` y, tras aprobación, `openspec archive proxy-headers-daily-exhaustion-at`.
7. [ ] Docs: `docs/proxy-headers-daily-exhaustion-at.md` (qué, ficheros, cómo funciona, decisión sobre la API retirada, follow-ups) + cerrar los 2 puntos de `docs/quota-gate-clock-hygiene.md` § Follow-ups.
8. [ ] Auditoría `@rust-reviewer`; corregir hallazgos; re-ejecutar suites.
9. [ ] Commit gitmoji (`♻️ refactor(proxy): …` y `✅ test(proxy): …`), push, PR a `development` vía `gh`, verificar CI Rust, fusionar en squash, borrar rama, archivar plan, cerrar #51.

## Verificación

- `cargo fmt --all -- --check` OK.
- `cargo clippy --all-targets -- -D warnings` → 0 warnings.
- `cargo test --all-targets` → 0 fallos (baseline actual: 394 tests).
- `rg -n 'next_utc_midnight_system_time' src/` → sin resultados.
- `rg -n 'sleep|thread::sleep' src/proxy.rs` → sin resultados en los tests nuevos.
- `openspec validate proxy-headers-daily-exhaustion-at --strict` OK; `openspec archive` aplicado.
- E2E: `cargo build --release`; parar servicio, copiar a `~/.local/bin/llm-gateway`, `systemctl --user restart llm-gateway`; una petición `route=code` con `outcome=success` en `gateway_requests`.

## Riesgos

- Retirar un `pub fn` puede romper consumidores fuera del repo: no hay obras ni uso en `tests/`; si el usuario prefiere conservarla, la alternativa es mantenerla con rustdoc de «API pública mantenida» (una tarea, sin cambio de spec).
- Reloj real en el envoltorio: el test del envoltorio solo comprueba coherencia con `_at(SystemTime::now(), …)`, sin asumir valores absolutos.

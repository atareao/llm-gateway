# Tasks: proxy-headers-daily-exhaustion-at

## 1. RED — Tests que fallan (deterministas, sin `sleep`)

- [x] 1.1 Añadir `headers_show_daily_exhaustion_at` tests en `src/proxy.rs` para `remaining` ausente, `remaining=0` sin `reset_ms`, `reset_ms` pasado, `reset_ms` dentro/fuera del horizonte y horizonte exacto; verificar con `cargo test --all-targets proxy::` que fallan por ausencia del helper.
- [x] 1.2 Añadir tests de parsing (`remaining=0.0` con espacios → `true`, `remaining` no numérico → `false`); verificar que fallan por ausencia del helper.
- [x] 1.3 Añadir test del envoltorio (una lectura de reloj y misma decisión que el helper con un `now` fijo); verificar que falla hasta que el envoltorio delegue.
- [x] 1.4 Eliminar el test de `next_utc_midnight_system_time` en `src/discovery.rs` y confirmar que `cargo test --all-targets` solo falla por el helper pendiente.

## 2. GREEN — Implementación mínima

- [x] 2.1 Implementar `fn headers_show_daily_exhaustion_at(now: SystemTime, headers: &HeaderMap, reset_ms: Option<u64>) -> bool` reutilizando `epoch_ms_to_system_time_at(now, ...)` y comparación estricta `> QUOTA_RESET_HORIZON`; verificar que los tests del grupo 1 pasan.
- [x] 2.2 Reescribir `headers_show_daily_exhaustion` como envoltorio de una sola lectura `SystemTime::now()` que delega en el helper; verificar test del envoltorio y que los tests de `header_heuristic_*` siguen verdes.
- [x] 2.3 Retirar `next_utc_midnight_system_time()` de `src/discovery.rs` y cualquier referencia restante; verificar con `rg -n "next_utc_midnight_system_time" src/` (sin resultados) y `cargo test --all-targets` en verde.
- [x] 2.4 Confirmar que `quota_deadline` y `epoch_ms_to_system_time` conservan firma y lectura única; verificar con sus tests existentes sin modificarlos.

## 3. REFACTOR — Limpieza y documentación en código

- [x] 3.1 Actualizar el doc comment de `headers_show_daily_exhaustion_at`/envoltorio (reloj inyectado, comparación estricta, horizonte); verificar con `cargo doc` o revisión de `rg -n "QUOTA_RESET_HORIZON" src/proxy.rs`.
- [x] 3.2 Revisar imports y `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -- -D warnings` (0 warnings).
- [x] 3.3 Crear `docs/proxy-headers-daily-exhaustion-at.md` con qué es, ficheros, comportamiento, decisión sobre la retirada y follow-ups; verificar que las rutas y comandos citados existen.

## 4. OpenSpec — Validación y archivo

- [x] 4.1 Ejecutar `openspec validate proxy-headers-daily-exhaustion-at --strict` y corregir hasta que pase.
- [x] 4.2 Tras merge, ejecutar `openspec archive proxy-headers-daily-exhaustion-at` y confirmar que el delta se integra en `openspec/specs/gateway/spec.md`.

## 5. Auditoría y cierre gitflow

- [x] 5.1 Auditoría `@rust-reviewer` sobre el diff; corregir hallazgos bloqueantes y re-ejecutar `cargo test --all-targets`.
- [x] 5.2 Crear rama `feature/proxy-headers-daily-exhaustion-at` desde `development`, commits gitmoji y PR a `development` con `Refs: #51`.
- [x] 5.3 Verificar CI verde y, tras merge, sincronizar `development`.

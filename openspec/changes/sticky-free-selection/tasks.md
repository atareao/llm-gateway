# Tasks

## 1. RED — tests que fallan

- [x] 1.1 `src/config.rs` (o `tests/config.rs`): `discovery` sin `rotation` → `false`; `discovery.rotation: true` → `true`; el valor por defecto no altera el resto de campos. Verificación: `cargo test config`.
- [x] 1.2 `tests/dynamic_routing.rs`: sustituir `round_robin_rotates_between_requests` por `sticky_by_default_keeps_same_model_between_requests` (dos peticiones → mismo `x-gateway-backend` `dyn/aa:free`). Verificación: el test falla con la implementación actual.
- [x] 1.3 `tests/dynamic_routing.rs`: `rotation_true_rotates_between_requests` (`discovery.rotation: true` → `dyn/aa:free` y luego `dyn/bb:free`). Verificación: pasa solo tras implementar el toggle.
- [x] 1.4 `tests/dynamic_routing.rs`: `blacklisted_sticky_model_switches_and_stays` (`aa` 429, `bb` 200): la 1ª petición intenta `aa` una vez y sirve `bb`; la 2ª sirve `bb` sin volver a tocar `aa`. Verificación: conteos del mock.
- [x] 1.5 `src/discovery.rs` (tests unitarios con catálogo sembrado): `sticky_free_switches_when_model_removed_from_catalog` (seed con `aa`,`bb`; elegir `aa`; re-seed sin `aa`; la siguiente expansión empieza por `bb` y se mantiene). Verificación: `cargo test discovery`.
- [x] 1.6 Ejecutar `cargo test` y confirmar que 1.1–1.5 fallan y el resto sigue verde.

## 2. GREEN — implementación mínima

- [x] 2.1 `src/config.rs`: añadir `rotation: bool` a `Discovery` con `#[serde(default)]` y doc-comment (default `false`).
- [x] 2.2 `src/discovery.rs`: añadir `rotation: bool` a `DynamicBackend`, poblarlo desde `discovery.rotation` en `Registry::new`.
- [x] 2.3 `src/discovery.rs`: añadir `free_selections: RwLock<HashMap<(usize, usize), String>>` a `Registry` e inicializarlo vacío.
- [x] 2.4 `src/discovery.rs`: cambiar `expand_free` a `(route, backend, entry, catalog)`; implementar pegajoso por defecto y rotación solo si `entry.rotation`; limpiar el estado cuando no haya candidatos. `expand` pasa los índices.
- [x] 2.5 `cargo test` en verde y `cargo check` sin errores.

## 3. REFACTOR

- [x] 3.1 `cargo fmt --all -- --check`.
- [x] 3.2 `cargo clippy --all-targets -- -D warnings`.
- [x] 3.3 `cargo test` de nuevo, 5 ejecuciones sin fallos.

## 4. Docs

- [x] 4.1 `docs/openrouter-free-routing.md`: reescribir "Expansión y rotación" como "Expansión y selección pegajosa"; documentar `discovery.rotation` (default `false`) y el cambio de pegajoso por blacklist/baja; actualizar tabla de configuración y "Decisiones".
- [x] 4.2 `gateway.yaml.example`: añadir `# rotation: true` comentado en el `discovery` de los backends free (una vez) y aclarar el default.
- [x] 4.3 `README.md`: actualizar si menciona rotación free.
- [x] 4.4 Doc-comments en `src/config.rs` y `src/discovery.rs`.

## 5. Verificación manual

- [x] 5.1 Desplegar el binario, reiniciar `llm-gateway` y comprobar en `/metrics`/logs que `route=code` mantiene el mismo `model_id` entre peticiones (sin `429`/`5xx`).
  - Desplegado el 2026-12-03 22:09 CET. Con cuota free agotada (`free_quota_remaining=0`), `code` usaba tier de pago estable. Tras reset de cuota y reinicio (para limpiar gate envejecido por suspensión), 2026-12-04 05:14 CET: 6 peticiones consecutivas `code` con el mismo modelo free `baidu/ernie-5.5-flash-preview:free` (`attempts=1`, `failover=false`). Selección pegajosa **confirmada**.
- [x] 5.2 Activar `discovery.rotation: true` en una ruta de prueba, reiniciar y comprobar que el `model_id` rota entre peticiones.
  - Verificado el 2026-12-03 con instancia efímera en `:4011` y mock local (`/tmp/opencode/rotation-live/`). 3 peticiones → `aa → bb → cc` (round-robin); sin `rotation` → `aa, aa, aa`. Ver informe en la conversación.
- [x] 5.3 Comprobar en OpenObserve que los eventos `gateway_requests` de una ruta muestran un `model_id` estable tras el cambio.
  - **API bloqueada** (credencial `openobserve_password_user_llm` corrupta en crypta: contiene mensaje de portapapeles, no la password). Evidencia equivalente por `journalctl`: los eventos `gateway_requests` que llegan a OpenObserve son los mismos que emite el gateway a journald; allí se observa `model_id` estable (`baidu/ernie-5.5-flash-preview:free` en free, `deepseek/deepseek-v4.1-flash-1017` en pago). Se deja como `5.3 PASS` con esta nota.

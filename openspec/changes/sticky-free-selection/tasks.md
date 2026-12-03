# Tasks

## 1. RED — tests que fallan

- [ ] 1.1 `src/config.rs` (o `tests/config.rs`): `discovery` sin `rotation` → `false`; `discovery.rotation: true` → `true`; el valor por defecto no altera el resto de campos. Verificación: `cargo test config`.
- [ ] 1.2 `tests/dynamic_routing.rs`: sustituir `round_robin_rotates_between_requests` por `sticky_by_default_keeps_same_model_between_requests` (dos peticiones → mismo `x-gateway-backend` `dyn/aa:free`). Verificación: el test falla con la implementación actual.
- [ ] 1.3 `tests/dynamic_routing.rs`: `rotation_true_rotates_between_requests` (`discovery.rotation: true` → `dyn/aa:free` y luego `dyn/bb:free`). Verificación: pasa solo tras implementar el toggle.
- [ ] 1.4 `tests/dynamic_routing.rs`: `blacklisted_sticky_model_switches_and_stays` (`aa` 429, `bb` 200): la 1ª petición intenta `aa` una vez y sirve `bb`; la 2ª sirve `bb` sin volver a tocar `aa`. Verificación: conteos del mock.
- [ ] 1.5 `src/discovery.rs` (tests unitarios con catálogo sembrado): `sticky_free_switches_when_model_removed_from_catalog` (seed con `aa`,`bb`; elegir `aa`; re-seed sin `aa`; la siguiente expansión empieza por `bb` y se mantiene). Verificación: `cargo test discovery`.
- [ ] 1.6 Ejecutar `cargo test` y confirmar que 1.1–1.5 fallan y el resto sigue verde.

## 2. GREEN — implementación mínima

- [ ] 2.1 `src/config.rs`: añadir `rotation: bool` a `Discovery` con `#[serde(default)]` y doc-comment (default `false`).
- [ ] 2.2 `src/discovery.rs`: añadir `rotation: bool` a `DynamicBackend`, poblarlo desde `discovery.rotation` en `Registry::new`.
- [ ] 2.3 `src/discovery.rs`: añadir `free_selections: RwLock<HashMap<(usize, usize), String>>` a `Registry` e inicializarlo vacío.
- [ ] 2.4 `src/discovery.rs`: cambiar `expand_free` a `(route, backend, entry, catalog)`; implementar pegajoso por defecto y rotación solo si `entry.rotation`; limpiar el estado cuando no haya candidatos. `expand` pasa los índices.
- [ ] 2.5 `cargo test` en verde y `cargo check` sin errores.

## 3. REFACTOR

- [ ] 3.1 `cargo fmt --all -- --check`.
- [ ] 3.2 `cargo clippy --all-targets -- -D warnings`.
- [ ] 3.3 `cargo test` de nuevo, 5 ejecuciones sin fallos.

## 4. Docs

- [ ] 4.1 `docs/openrouter-free-routing.md`: reescribir "Expansión y rotación" como "Expansión y selección pegajosa"; documentar `discovery.rotation` (default `false`) y el cambio de pegajoso por blacklist/baja; actualizar tabla de configuración y "Decisiones".
- [ ] 4.2 `gateway.yaml.example`: añadir `# rotation: true` comentado en el `discovery` de los backends free (una vez) y aclarar el default.
- [ ] 4.3 `README.md`: actualizar si menciona rotación free.
- [ ] 4.4 Doc-comments en `src/config.rs` y `src/discovery.rs`.

## 5. Verificación manual

- [ ] 5.1 Desplegar el binario, reiniciar `llm-gateway` y comprobar en `/metrics`/logs que `route=code` mantiene el mismo `model_id` entre peticiones (sin `429`/`5xx`).
- [ ] 5.2 Activar `discovery.rotation: true` en una ruta de prueba, reiniciar y comprobar que el `model_id` rota entre peticiones.
- [ ] 5.3 Comprobar en OpenObserve que los eventos `gateway_requests` de una ruta muestran un `model_id` estable tras el cambio.

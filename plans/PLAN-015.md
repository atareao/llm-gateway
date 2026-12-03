# PLAN-015 — Selección pegajosa del tier `openrouter_free`

- **Issue:** [#43](https://github.com/atareao/llm-gateway/issues/43)
- **Change OpenSpec:** `openspec/changes/sticky-free-selection/`
- **Rama:** `feature/sticky-free-selection` (desde `development`)
- **Estado:** implementado en `feature/sticky-free-selection` — pendiente de verificación manual (tareas 5.1–5.3)

## Objetivo

Eliminar la rotación round-robin por defecto del tier `openrouter_free` y sustituirla por una selección pegajosa best-first, manteniendo la rotación como opt-in (`discovery.rotation: true`).

## Contexto

`expand_free` (`src/discovery.rs`) rota la lista de candidatos con un `AtomicUsize` por `DynamicBackend`; cada petición avanza el primer modelo. En los logs de 24 h, `code` usó 9 modelos free distintos. El tier de pago ya es pegajoso (`paid_selections`), pero el free no. La cuota free es por clave, no por modelo, así que la rotación no amplía la cuota.

## Mapa de cambios

| Archivo | Cambio |
|---|---|
| `src/config.rs` | `Discovery.rotation: bool` (default `false`) |
| `src/discovery.rs` | `DynamicBackend.rotation`, `Registry.free_selections`, `expand_free(route, backend, …)` |
| `src/proxy.rs` | Sin cambios funcionales (consume la expansión) |
| `tests/dynamic_routing.rs` | Sticky por defecto, rotación opt-in, failover pegajoso |
| `src/discovery.rs` (tests) | Cambio por baja del catálogo |
| `src/config.rs` / `tests/config.rs` | Parseo de `rotation` |
| `docs/openrouter-free-routing.md` | Documentar el nuevo comportamiento |
| `gateway.yaml.example` | Comentario de `rotation` |

## Tareas (TDD)

1. **RED** — tests de config, sticky por defecto, rotación opt-in, failover por blacklist, baja de catálogo. `cargo test` → fallan los nuevos, resto verde.
2. **GREEN** — campo de config, estado `free_selections`, lógica sticky/rotación, limpieza sin candidatos. `cargo test` + `cargo check`.
3. **REFACTOR** — `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, 5× `cargo test`.
4. **Docs** — `docs/openrouter-free-routing.md`, `gateway.yaml.example`, `README.md` si aplica.
5. **Manual** — desplegar, reiniciar, verificar `model_id` estable en `/metrics`/OpenObserve; probar `rotation: true`.

## Criterios de aceptación

- [x] Dos peticiones free sin `rotation` → mismo `model_id`.
- [x] `rotation: true` → `model_id` rota.
- [x] `429` del pegajoso → siguiente elegible y se mantiene.
- [x] Baja del catálogo → siguiente elegible y se mantiene.
- [x] `cargo test`, `clippy -D warnings`, `fmt --check` en verde.
- [x] Docs actualizadas.
- [ ] Desplegar el binario y verificar `model_id` estable en `/metrics` y OpenObserve.

## Riesgos

- Un solo modelo free puede agotar su rate limit de proveedor → la blacklist + failover lo cubren.
- Cambio de comportamiento por defecto (BREAKING) → documentado; rollback con `rotation: true`.
- El estado no persiste entre reinicios → primera elección determinista (mejor de la clasificación).

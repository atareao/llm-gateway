# Tareas: dedup-openrouter-aliases

## Implementación (TDD)
- [ ] 1.1 RED: catálogo con dos ids que comparten `canonical_slug` → expansión devuelve un solo candidato.
- [ ] 1.2 RED: dos ids con distinto `canonical_slug` → dos candidatos.
- [ ] 1.3 RED: sin `canonical_slug` → se usa `id` (comportamiento actual).
- [ ] 1.4 GREEN: `canonical_slug` en `ModelEntry` + helper de identidad + dedup estable en expansión free/pago y `/v1/models`.
- [ ] 1.5 REFACTOR: limpieza sin cambio de comportamiento.

## Verificación
- [ ] 2.1 `cargo test`
- [ ] 2.2 `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` limpios.

## Cierre
- [ ] 3.1 PR a `development` (gitmoji ✨) y CI verde.
- [ ] 3.2 `openspec archive dedup-openrouter-aliases`.
- [ ] 3.3 Archivar `plans/PLAN-029.md` → `-ARCHIVED`.

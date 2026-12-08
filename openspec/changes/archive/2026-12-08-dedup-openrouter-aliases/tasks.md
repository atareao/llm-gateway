# Tareas: dedup-openrouter-aliases

## Implementación (TDD)
- [x] 1.1 RED: catálogo con dos ids que comparten `canonical_slug` → expansión devuelve un solo candidato.
- [x] 1.2 RED: dos ids con distinto `canonical_slug` → dos candidatos.
- [x] 1.3 RED: sin `canonical_slug` → se usa `id` (comportamiento actual).
- [x] 1.4 GREEN: `canonical_slug` en `ModelEntry` + helper de identidad + dedup estable en expansión free/pago y `/v1/models`.
- [x] 1.5 REFACTOR: limpieza sin cambio de comportamiento.

## Verificación
- [x] 2.1 `cargo test`
- [x] 2.2 `cargo fmt --check` y `cargo clippy --all-targets -- -D warnings` limpios.

## Cierre
- [x] 3.1 PR a `development` (gitmoji ✨) y CI verde.
- [x] 3.2 `openspec archive dedup-openrouter-aliases`.
- [x] 3.3 Archivar `plans/PLAN-029.md` → `-ARCHIVED`.

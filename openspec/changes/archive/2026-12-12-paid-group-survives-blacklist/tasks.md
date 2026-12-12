# Tasks — paid-group-survives-blacklist (issue #97)

## RED
- [x] Test: representante canónico en blacklist, alias sano => el grupo sobrevive con el alias (`paid_group_survives_when_canonical_representative_blacklisted`)
- [x] Test: sticky en blacklist, canónico sano => sobrevive el grupo con el canónico (`paid_group_survives_when_sticky_blacklisted`)
- [x] Test: representante excluido por gate, alias pasa => sobrevive el grupo (`paid_group_survives_when_representative_excluded_by_gate`)
- [x] Test: todos los alias bloqueados => grupo ausente (`paid_group_absent_when_all_aliases_blocked`)
- [x] Confirmar RED por CLI: los tests nuevos fallan y el resto de la suite sigue en verde; tests de dedup/sticky de #94 sin modificar (salvo conteos de exclusión justificados)

## GREEN
- [x] En `expand_paid` (src/discovery.rs): aplicar `blacklist.retain_eligible` y el retain del gate sobre `eligible_entries` antes de `dedup_by_canonical`; `candidates` desde entries supervivientes deduplicadas conservando el orden de `classify_paid`
- [x] Actualizar comentarios de orden dedup/elegibilidad en `expand_paid` y, si procede, el doc de `dedup_by_canonical`
- [x] `cargo test` verde y `cargo check` sin warnings nuevos

## REFACTOR
- [x] `cargo fmt` + `cargo clippy -- -D warnings` + re-correr tests
- [x] Auditar con rg que solo quedan los consumidores esperados de `dedup_by_canonical(`/`retain_eligible(` (pago reordenado, free intacto)
- [x] Auditoría @rust-reviewer del diff

## Cierre
- [x] Actualizar docs/dedup-openrouter-aliases.md (follow-up #94 resuelto, nuevo orden de filtros)
- [x] `openspec archive paid-group-survives-blacklist`
- [x] Renombrar plans/PLAN-031.md a plans/PLAN-031-ARCHIVED.md
- [x] Actualizar HANDOFF.md
- [x] Commits gitmoji (fix + docs), push y PR a development con Refs #97

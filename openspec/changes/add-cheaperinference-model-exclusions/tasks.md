# Tareas: add-cheaperinference-model-exclusions

## Spec
- [ ] 1.1 Completar `proposal.md`, `specs/gateway/spec.md` y `tasks.md`
- [ ] 1.2 `openspec validate add-cheaperinference-model-exclusions` = valid

## TDD
- [ ] 2.1 RED: test de exclusión por id (helper puro) que descarta un modelo y no a otro
- [ ] 2.2 RED: test que verifica que la expansión del catálogo CI omite el id excluido y contabiliza `config_exclude`
- [ ] 2.3 GREEN: motivo `config_exclude` en `free_gate::reasons`
- [ ] 2.4 GREEN: aplicar `discovery.overrides.exclude` en `expand_cheaperinference`
- [ ] 2.5 GREEN: `cargo test` verde (tests previos + nuevos)
- [ ] 2.6 REFACTOR: `cargo fmt --check` y `cargo clippy -- -D warnings` limpios

## Despliegue
- [ ] 3.1 `cargo build --release` e instalar en `~/.local/bin/llm-gateway`
- [ ] 3.2 Añadir `beam-contributor` a `discovery.overrides.exclude` de los 3 backends CI en `~/.config/opencode/gateway.yaml`
- [ ] 3.3 Reiniciar `llm-gateway.service` y verificar que `gateway/code` ya no elige `beam-contributor` y sirve 200 con historial de tool-calls

## Cierre
- [ ] 4.1 PR a `development` (gitmoji) y CI verde
- [ ] 4.2 `docs/cheaperinference-model-exclusions.md`
- [ ] 4.3 `openspec archive add-cheaperinference-model-exclusions`
- [ ] 4.4 Archivar `plans/PLAN-026.md` → `-ARCHIVED`

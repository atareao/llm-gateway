# PLAN-042 — Eliminación de la ruta huérfana `localai` (issue #124)

- **Issue:** atareao/llm-gateway#124
- **Rama:** `feature/remove-localai-route` (base `development`)
- **Tipo:** chore con config runtime + consumers + docs. Sin cambios de código del gateway; no requiere delta OpenSpec (no cambia el comportamiento del proxy: se retira una ruta huérfana que siempre hacía failover).

## Objetivo

Eliminar por completo la ruta `localai` de todos los sitios donde todavía figura como activa: config viva, consumers externos, ejemplo versionado y documentación de la feature. LocalAI (`:9090`) no existe en este host.

## Antecedentes (forense 2026-12-26)

- La ruta `localai` era LocalAI `http://127.0.0.1:9090/v1` (`qwen3-1.7b`) + fallback OpenRouter. LocalAI fue retirada del host (sin binario, contenedor, unidad systemd ni listener): cada petición fallaba el upstream muerto y caía al fallback.
- El warmup residual de esta ruta ya se retiró en issue #122 / PR #123; esto completa la eliminación por decisión del usuario.
- Consumidores: `~/.config/opencode/opencode.jsonc` (entrada `"localai"` en el mapa de modelos), `~/.config/opencode/docs/ollama-local.md` (fila de la tabla de rutas). Repo: `gateway.yaml.example` (bloque + comentario previo), `docs/localai-upstream.md` (fichero completo), `docs/strata-local-stack.md` (fila de la tabla de rutas). Cero refs en `src/` y `tests/`.

## Alcance

1. **Config viva** (`~/.config/opencode/gateway.yaml`): backup previo `gateway.yaml.bak-20261226`; retirar el bloque `- name: localai` (los dos backends); rutas de 14 → 13; `systemctl --user restart llm-gateway`; verificar `/healthz` y `/v1/models` sin `localai` y con `local-qwen4` presente.
2. **Consumers fuera del repo**: quitar el objeto completo `"localai": {…},` de `opencode.jsonc` (JSONC válido); retirar la fila `localai` de la tabla de `docs/ollama-local.md` y ajustar cualquier recuento de rutas.
3. **Repo**: retirar de `gateway.yaml.example` el bloque `localai` y su comentario previo («Upstream OpenAI-compatible de terceros…»); eliminar `docs/localai-upstream.md`; quitar la fila `localai` de `docs/strata-local-stack.md` añadiendo nota de retirada (fecha + issue #124).
4. **Verificación**: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` verdes (los tests parsean el example); sanity `rg -n 'localai'` → solo histórico (CHANGELOG.md, plans/, openspec/changes/archive/).

## No-objetivos

- Reescribir histórico (CHANGELOG generado, planes y specs archivados conservan sus referencias).
- Tocar otras rutas, Strata, Ollama-embed o el binario/código del gateway.
- Borrar `docs/llama-swap-local-stack.md` (precedente histórico conservado).

## Tareas (checklist)

- [x] 1. Config viva: backup + retirada del bloque + reinicio + verificación `/v1/models` (13 rutas).
- [x] 2. Consumers: limpieza de `opencode.jsonc` y `docs/ollama-local.md`.
- [x] 3. Repo: `gateway.yaml.example`, borrado de `docs/localai-upstream.md`, `docs/strata-local-stack.md`.
- [x] 4. GREEN: fmt + clippy + `cargo test`; sanity rg.
- [x] 5. Commits gitmoji en la rama, push y PR a `development`. Cierre del issue #124 MANUAL (la rama por defecto es `main`; el keyword `Closes` no actúa en merges a `development`).
- [x] 6. Cierre: actualizar HANDOFF.md; renombrar el plan a `plans/PLAN-042-ARCHIVED.md` (incluir el rename en el mismo PR si es posible).

## Riesgos

- Repo: bajo (tests parsean el example; nada depende de `localai`).
- Vivo: edición manual de YAML/JSONC → backup exacto y verificación tras reinicio; rollback = restaurar `gateway.yaml.bak-20261226` + reinicio.
- Algún cliente con `gateway/localai` hardcodeado fuera de los dos consumers mapeados rompería con «modelo desconocido»; el forense no encontró ninguno.

## Follow-ups

- Externo: Niko1221/Strata#11648 (benchmark Strata vs llama.cpp, a mantenedores).

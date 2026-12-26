# PLAN-041 — Retirar warmup residual de la ruta `localai` (issue #122)

- **Issue:** atareao/llm-gateway#122
- **Rama:** `feature/remove-localai-warmup-residual` (base `development`)
- **Tipo:** chore (config de ejemplo + docs). Sin cambios de comportamiento en runtime; no requiere delta OpenSpec.

## Objetivo

Eliminar el `warmup` residual que sobrevive en la ruta `localai` de `gateway.yaml.example` y alinear `docs/localai-upstream.md` con la realidad del host, donde LocalAI ya no está instalado.

## Antecedentes (forense 2026-12-26)

- `gateway.yaml.example` declara `warmup: { interval_ms: 240000, timeout_ms: 300000 }` en el backend `http://127.0.0.1:9090/v1` (LocalAI, modelo `qwen3-1.7b`) de la ruta `localai`.
- LocalAI no existe en el host: sin binario, sin contenedor podman, sin unidad systemd, sin listener en `:9090`.
- La config viva `~/.config/opencode/gateway.yaml` y su backup `gateway.yaml.bak-20261225` no tienen ningún `warmup` (el único que hubo pertenecía al antiguo `local-qwen4` sobre llama-swap `:9292`, retirado en el change archivado `switch-local-backend-to-strata`).
- `docs/localai-upstream.md` documenta un warmup inexistente en producción → obsoleta.
- `tests/config.rs` y `tests/strata_route.rs` parsean `gateway.yaml.example` pero no asertan sobre el warmup de `localai`; deben seguir verdes.

## Alcance

1. `gateway.yaml.example`: retirar el bloque `warmup:` (con sus claves `interval_ms` y `timeout_ms`) del primer backend de la ruta `localai`. No tocar ninguna otra ruta ni el resto del fichero.
2. `docs/localai-upstream.md`:
   - Eliminar/corregir el párrafo que describe el warmup («La ruta incorpora `warmup` (interval 240 s, timeout 300 s)…»).
   - Añadir nota: LocalAI no está instalado en el host actual; la ruta `localai` depende siempre del fallback OpenRouter. Marcar la feature como retirada del host si procede.
3. Verificación completa (below).

## No-objetivos

- NO eliminar ni repuntar la ruta `localai` completa (decisión separada del usuario; los consumidores en `~/.config/opencode/opencode.jsonc` siguen mapeando el nombre).
- NO tocar la config viva `~/.config/opencode/gateway.yaml` (ya está limpia de warmups).
- NO modificar código Rust ni tests existentes salvo que fallen.

## Tareas (checklist TDD/verificación)

- [x] 1. Baseline GREEN: `cargo test` verde ANTES de editar (characterization: `tests/config.rs::backend_without_warmup_has_none`, `tests/strata_route.rs` sobre el example).
- [x] 2. Editar `gateway.yaml.example`: fuera el bloque `warmup:` de `localai`.
- [x] 3. Actualizar `docs/localai-upstream.md` (quitar descripción del warmup, añadir nota de estado real).
- [x] 4. GREEN: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` de nuevo → todo verde.
- [x] 5. Sanity: `rg -n 'warmup:' gateway.yaml.example` → ningún match dentro de la ruta `localai` (solo bloques de ejemplo de otras rutas si los hubiera).
- [x] 6. Rama `feature/remove-localai-warmup-residual` desde `development`, commits gitmoji (`🔥 chore(routing): …` / `📝 docs: …`), push y PR a `development` con `gh`.
- [ ] 7. Cierre: renombrar a `plans/PLAN-041-ARCHIVED.md`, actualizar HANDOFF.md, cerrar issue #122 con comentario de verificación.

## Riesgos

- Bajo: solo ficheros de ejemplo/docs; los tests que parsean el example deben seguir pasando (validación en tarea 4).
- El follow-up «ruta `localai` huérfana» queda registrado aquí y en HANDOFF para decisión del usuario.

## Follow-ups

- Decidir destino de la ruta `localai` huérfana (eliminar vs mantener con fallback cloud-only) y limpieza de consumidores en `opencode.jsonc`.
- Niko1221/Strata#11648 (externo, pendiente de mantenedores).

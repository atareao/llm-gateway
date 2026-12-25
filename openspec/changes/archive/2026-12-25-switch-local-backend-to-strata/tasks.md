# Tasks

> Checklist TDD (red → green → refactor). Alineado con `plans/PLAN-040.md` e issue [#120](https://github.com/atareao/llm-gateway/issues/120).

## 1. Preparación (Fase 0)

- [x] 1.1 Crear rama `feature/switch-local-backend-to-strata` desde `development`. (Verificación: `git status` muestra la rama).
- [x] 1.2 Verificar el nombre de modelo servido: `curl -s http://127.0.0.1:8082/v1/models`. (Verificación: aparece `qwen4-35b-a3b-ud-q4_k_xl`). ✔ verificado 2026-12-25 (`/health` ok, `max_context 262144`).

## 2. Contratos y config (RED)

- [x] 2.1 Escribir test que carga un `gateway.yaml` con `local-qwen4` → backend estático `http://127.0.0.1:8082/v1`, `model: qwen4-35b-a3b-ud-q4_k_xl`. (Verificación: `cargo test` en ROJO). ✔ `tests/strata_route.rs::fixture_local_qwen4_resolves_against_strata` (contrato) + `example_local_qwen4_uses_strata_with_cloud_fallback` (ROJO→VERDE).
- [x] 2.2 Escribir test que valida que `gateway.yaml.example` no contiene `127.0.0.1:9292`. (Verificación: `rg 9292 gateway.yaml.example` sin resultados). ✔ `tests/strata_route.rs::example_declares_no_llama_swap_backend` + `example_local_routes_are_cloud_only`.
- [x] 2.3 Escribir test que valida la cobertura de `nemotron-local` (ausente, o con backend cloud). (Verificación: ROJO→VERDE). ✔ `tests/strata_route.rs::example_nemotron_local_has_cloud_backend`.

## 3. Implementación de config (GREEN)

- [x] 3.1 Reapuntar `local-qwen4` a Strata en `gateway.yaml.example` y en la config viva `~/.config/opencode/gateway.yaml`. (Verificación: test 2.1 VERDE).
- [x] 3.2 Retirar o convertir a solo-cloud las rutas `local-*` que apuntan a `:9292` (`local-fast`, `local-nemotron`, `local-writer`, `local-coder`, `local-deepseek`, `local-agent`, `local-dime`, `local-oneshot`). (Verificación: `rg 9292 gateway.yaml.example` sin resultados).
- [x] 3.3 Cubrir `nemotron-local` (eliminar o añadir backend cloud). Convertida a solo-cloud (decisión 0.3). (Verificación: test 2.3 VERDE).
- [x] 3.4 Comprobar que la ruta `localai` (`:9090`) permanece intacta. (Verificación: `rg 9090 gateway.yaml.example`).
- [x] 3.5 `cargo check` y `cargo clippy -- -D warnings` sin errores.

## 4. Refactor y verificación (REFACTOR)

- [x] 4.1 `cargo fmt --check` y `cargo clippy -- -D warnings` limpios.
- [x] 4.2 Petición real por `:4010` a la ruta `local-qwen4`. ✔ verificado 2026-12-25 21:50–21:51 CET tras reiniciar el gateway (`systemctl --user restart llm-gateway.service`, nuevo PID 1175881). Respuesta `'hola'` vía Strata: log del gateway `route=local-qwen4 model_id="qwen4-35b-a3b-ud-q4_k_xl" provider="static" failover=false outcome="success"` y log de Strata `[strata] done: 16 tokens ... [request 52544cb18de5]`. Nota: con `max_tokens=16` el reasoning agota el límite (respuesta vacía, `finish_reason=length`); con `max_tokens=256` devuelve `'hola'` (`finish_reason=stop`).
- [x] 4.3 Simular Strata caído y confirmar failover a OpenRouter. ✔ verificado 2026-12-25 21:51 CET con `strata-qwen4.service` detenido (8082 rechazando conexión, `curl` exit 7). Respuesta `'hola'` del backend cloud `deepseek/deepseek-v4.1-flash`; log del gateway `route=local-qwen4 ... transport_error ... attempts=2 failover=true outcome="success" upstream_status=200`. Strata relanzado y health OK a los 120s (VRAM 15.5GB/16.4GB).

## 5. Documentación

- [x] 5.1 Crear `docs/strata-local-stack.md` (motor Strata, `:8082`, `strata-qwen4.service`, diff de la config viva).
- [x] 5.2 Actualizar `docs/llama-swap-local-stack.md` (marcar obsoleto/reescribir hacia Strata).
- [x] 5.3 Actualizar `docs/qwen4-concurrency.md` (pila local: `llama-swap` → Strata).
- [x] 5.4 Añadir nota de continuidad en `docs/retirar-ollama-fase2.md`.

## 6. Cierre

- [x] 6.1 Ejecutado 2026-12-25: archivado como `2026-12-25-switch-local-backend-to-strata`, deltas fusionados en `openspec/specs/gateway` y `openspec/specs/local-inference/strata` (+5 requisitos).
- [x] 6.2 Abrir PR (draft) a `development` (conventional commit + gitmoji, `gh pr create`).
- [x] 6.3 Renombrado 2026-12-25: `git mv plans/PLAN-040.md plans/PLAN-040-ARCHIVED.md`.

# PLAN-037 — Concurrencia de qwen4 y backpressure local→cloud

- **Issue:** atareao/llm-gateway#115
- **Rama:** `feature/qwen4-concurrency` (desde `development`)
- **PR:** #116 (a `development`); release v0.11.0 (#117)
- **Estado:** Archivado
- **Fecha:** 2026-12-22
- **Alcance:** documentación + verificación (sin cambios de código del gateway)

## Contexto

Síntoma: los subagentes de opencode que usaban el modelo local se sentían lentos y algunas peticiones morían a >120 s. El diagnóstico descartó el modelo (decode ~30 t/s en solitario) y el *thinking*; la causa real era **contención**: llama-server corría con `--parallel 1` (un único slot) mientras había 4+ sesiones concurrentes con contextos de ~62 000 tokens. Las peticiones se serializaban en la cola interna de llama-server y agotaban los timeouts de cliente.

## Objetivo

1. Restaurar concurrencia local (`--parallel 2`) y acotar la saturación con backpressure (`concurrencyLimit`).
2. Documentar la interacción llama-swap ↔ gateway (429 → failover a OpenRouter).

## Cambios en repos adyacentes (referencia)

- **podman-quadlets PR #14** (`llama/config.yaml`, modelo `qwen4`): `-c 262144`, `--n-cpu-moe 28`, `--moe-cache-mib 1024`, `--parallel 2`; `concurrencyLimit: 2`; `disableKeepAlives: true`.
- **opencode PR #33**: subagentes a `gateway/local-qwen4` (256K, `enable_thinking=false`); gateway `min_context` 256000 y warmup de qwen4.

## Tareas

- [x] Diagnóstico: contención de slots, no el modelo.
- [x] `--parallel 2` en qwen4 (2 slots × 131 072).
- [x] `concurrencyLimit: 2` → HTTP 429 inmediato al superar 2 peticiones simultáneas.
- [x] `disableKeepAlives: true` (evita el `transport_error` de ~54 s tras un stream).
- [x] Verificación E2E: 429 (≤6 ms) → failover OpenRouter (~0.5 s, `attempts=2`).
- [x] Redactar `docs/qwen4-concurrency.md`.
- [x] Revisar/mergear los PRs adyacentes (#14, #33, #116).
- [x] Archivar el plan como `PLAN-037-ARCHIVED.md`.

## Decisiones

- El backpressure se implementa con `concurrencyLimit` (429), **no** con un gestor de colas externo: llama-swap ya encola FIFO durante el swap y rechaza rápido al saturarse; el gateway convierte el 429 en failover. Un gestor por delante solo reordena, no añade capacidad.
- No subir `--parallel` a 3/4: el contexto se reparte (87K/64K por slot) y los contextos reales de ~62K no caben en 64K.
- `concurrencyLimit: 2` y no `globalConcurrencyLimit`, porque solo interesa acotar qwen4.
- El failover ya existía en el gateway (`route_with_failover` reintenta ante conexión, timeout, 429 o 5xx **antes del primer byte**); este plan solo documenta y verifica.

## Follow-ups

- Vigilar coste: con 4 sesiones simultáneas ~2 peticiones desbordan a OpenRouter.
- Considerar `scheduler.settings.fifo.priority` si se añaden más modelos locales.
- Opcional: medir la tasa de 429 (`llm_gateway_failover_total`) durante una semana.

## Cierre

- PR `feature/qwen4-concurrency` → `development` (#116) mergeado.
- Release `development` → `main` (#117): **v0.11.0** (tag + GitHub Release con binarios).
- PRs adyacentes mergeados: `podman-quadlets` #14, `opencode` #33 (+ release #34).
- Plan renombrado a `PLAN-037-ARCHIVED.md`.

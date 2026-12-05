# PLAN-021: Backend local del gateway sobre llama-swap (fase 1) — Issue #56

## Estado

**Completado** el 2026-12-05.

## Contexto
Las 8 rutas `local-*` del gateway apuntaban a Ollama (`:11434`). Ollama va un paso por detrás de llama.cpp en arquitecturas nuevas (Qwen4 no está soportado en 0.40.18) y añade una capa de gestión innecesaria para servir modelos que ya están en disco.

## Objetivo
Servir las rutas `local-*` con **llama-swap** en `127.0.0.1:9292`, que arranca/para `llama-server` bajo demanda y reutiliza los GGUF del store de Ollama (montado read-only, sin duplicar disco). Ollama se mantiene vivo para los consumidores de su API nativa (scripts fish, dms/sathiAi, graphrag).

## Alcance
- Quadlet `llama-swap` + `config.yaml` en `atareao/podman-quadlets` (directorio `llama/`), imagen `ghcr.io/mostlygeek/llama-swap:unified-cuda13`.
- Modelos: `llama3.2:3b`, `qwen3:8b-nothink`, `qwen2.5-coder:7b`, `gemma3:4b`, `nemotron-3.5-bolt:e4b`, `qwen4`.
- `gateway.yaml`: `base_url` de las rutas `local-*` → `http://127.0.0.1:9292/v1`; retirar el `warmup` de `local-nemotron`; nueva ruta `local-qwen4`.
- `docs/` con la arquitectura y el procedimiento.

## Tareas
- [x] 1. Issue de entrada (#56) creado en `atareao/llm-gateway`.
- [x] 2. Verificado que la imagen `unified-cuda13` trae `llama-server` `1.1.1-dev` con soporte Qwen4 (`--ple`, `-lzm`).
- [x] 3. Quadlet `llama-swap` (GPU CDI, volumen de Ollama RO, `/data/models` RO, puerto 9292).
- [x] 4. `config.yaml` con los 6 modelos y sus flags (mmproj, draft, reasoning off, ctx).
- [x] 5. `base_url` de las 8 rutas `local-*` → `:9292` y `warmup` de `local-nemotron` eliminado.
- [x] 6. Verificación: 9 rutas 200, streaming, tool_calls, failover con llama-swap caído.
- [x] 7. `qwen4` disponible con 32K de contexto y ruta `local-qwen4` en el gateway.
- [x] 8. Doc `docs/llama-swap-local-stack.md`.
- [x] 9. PR a `podman-quadlets` (#1) + PR a `llm-gateway`.

## Verificación (resultados)

| Prueba | Resultado |
|---|---|
| 9 rutas `local-*` por el gateway (`:4010`) | 200, `x-gateway-backend` = `http://127.0.0.1:9292/v1#<modelo>` |
| Streaming SSE | chunks correctos |
| `tool_calls` (`get_weather`, Madrid) | `finish_reason=tool_calls`, argumentos válidos |
| Failover con llama-swap parado | cae a `deepseek/deepseek-v4.1-flash` (OpenRouter) |
| `local-qwen4` en frío | ~44 s de carga, VRAM 13,4 GB, código Rust correcto |
| Convivencia con Ollama | `/api/chat` nativo OK y rutas `local-*` OK |
| `/v1/models` de llama-swap | los 6 modelos, con estado `loaded`/`unloaded` |

## Hallazgo: convivencia de VRAM

Ollama con `OLLAMA_CONTEXT_LENGTH=64000` ocupa **9.456 MiB** con `llama3.2:3b` cargado. Con ese modelo en `keep_alive`, Qwen4 (13,4 GB) no arranca: llama-swap devuelve 500 y el gateway cae al backend de pago (failover correcto, pero deja de ser local). Medidas:

- Corto plazo: no usar modelos grandes de Ollama y de llama-swap a la vez; `ttl: 600` en llama-swap.
- Recomendado (follow-up): `OLLAMA_KEEP_ALIVE=0` o reducirlo en el quadlet de Ollama, o bajar `OLLAMA_CONTEXT_LENGTH`.
- Definitivo: fase 2 (retirar Ollama).

## Fuera de alcance (fase 2)
Migrar scripts fish, dms/sathiAi y graphrag a `/v1` y retirar Ollama.
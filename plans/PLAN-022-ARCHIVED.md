# PLAN-022: Fase 2 — retirar Ollama y migrar los consumidores nativos a `/v1` — Issue #58

## Estado

**Completado** el 2026-12-05. Issue: `atareao/llm-gateway#58` · PR: #59 · Quadlet `llama-embed`: `atareao/podman-quadlets#2`.

## Contexto

La fase 1 (#56, PLAN-021) movió las rutas `local-*` del gateway a **llama-swap** (`127.0.0.1:9292`). Ollama (`:11434`) sigue vivo únicamente por los consumidores de su **API nativa**:

| Consumidor | Uso nativo | Estado del código |
|---|---|---|
| `scrape-llm.fish`, `scrape-watch.fish`, `scrape-compare.fish` | `/api/chat` | no versionado; usan `qwen2.5:7b`, que no existe |
| `dms/sathiAi` (`ollama.js`) | `/api/tags`, `/api/chat` | no versionado |
| `graphrag` (`/data/rust/graphrag`) | `/api/embeddings`, `/api/chat` | Rust, repo `atareao/graphrag` |

Esa convivencia compite por la VRAM: con `OLLAMA_CONTEXT_LENGTH=64000`, `llama3.2:3b` ocupa ~9,5 GB e impide cargar Qwen4 (13,4 GB).

## Objetivo

Eliminar el quadlet de Ollama sin romper ningún consumidor, sirviendo embeddings y chat con llama.cpp.

## Decisión: embeddings (opción A)

llama-swap sirve **un modelo a la vez**, y `graphrag ask` necesita embeddings (`bge-m3`) y generación (`llama3.2:3b`) en la misma operación. Se monta un **servidor de embeddings dedicado y siempre residente**: `llama-server --embeddings` en `127.0.0.1:9093` con `bge-m3` (~1,2 GB de VRAM). Descartadas la opción B (swaps embed↔chat en llama-swap, lento) y la C (mantener Ollama solo para `bge-m3`, incumple el objetivo).

Hechos verificados para el quadlet:

- El GGUF de `bge-m3` ya está en el volumen `ollama-data`: `models/blobs/sha256-daec91ffb5dd0c27411bd71f29932917c49cf529a641d0168496c3a501e3062c` (1.157.671.200 bytes, cabecera `GGUF`, arquitectura `bert`, `embedding_length` 1024, `context_length` 8192, `pooling_type` 2 = CLS).
- La imagen `ghcr.io/mostlygeek/llama-swap:unified-cuda13` trae `llama-server` `1.1.1-dev` en `/usr/local/bin/llama-server`.
- Puerto libre: `9093`. llama-swap se queda en `9292` sin cambios.

## Alcance

- Quadlet `llama-embed` en `atareao/podman-quadlets` (`llama/`): misma imagen, GPU CDI, `ollama-data` montado RO en `/ollama`, `PublishPort=127.0.0.1:9093:8080`, `Entrypoint=/usr/local/bin/llama-server` con `--embeddings --pooling cls -c 8192 -ngl 99 --flash-attn on --parallel 1`.
- `graphrag` (`atareao/graphrag`): cliente **OpenAI-compatible** (`base_url`, `api_key`, `embed_model`, `summary_model`) contra `:9093/v1/embeddings` y `:9292/v1/chat/completions`. Issue + OpenSpec + TDD en ese repo.
- `fish`: los tres `scrape-*.fish` a `/v1/chat/completions`, parseo `choices[0].message.content` y modelo válido `qwen3:8b-nothink`.
- `dms/sathiAi`: `/v1/models` y `/v1/chat/completions`.
- Retirada de Ollama: `systemctl --user stop ollama`, quitar el symlink del quadlet de `~/.config/containers/systemd/`, `daemon-reload`. **Conservar** `podman volume ollama-data` (rollback y blobs de llama.cpp).
- Docs: `docs/retirar-ollama-fase2.md` en `llm-gateway` y doc propia en `graphrag`.

## Fuera de alcance

- Reentrenar o cambiar modelos.
- Migrar `crush` y `nvim/minuet` (ya hablan `/v1`).
- Tocar las rutas `local-*` del gateway (ya apuntan a `:9292`).

## Tareas

- [x] 1. Issue #58 de entrada y change `openspec/changes/retire-ollama-phase2` aprobado.
- [x] 2. Quadlet `llama-embed` en `podman-quadlets` (rama `feature/*` desde `development`, PR).
- [x] 3. Arrancar y verificar embeddings: `/health` 200 y `/v1/embeddings` con vector de 1024 dimensiones; medir VRAM.
- [x] 4. Issue + OpenSpec + TDD en `atareao/graphrag`: backend OpenAI-compatible (`base_url`, `api_key`, `embed_model`, `summary_model`) manteniendo Ollama como opción.
- [x] 5. `graphrag ask` contra `:9093` (embeddings) y `:9292` (chat) con Ollama parado.
- [x] 6. Scripts `scrape-*.fish` a `/v1` con `qwen3:8b-nothink`.
- [x] 7. `dms/sathiAi` a `/v1/models` y `/v1/chat/completions`.
- [x] 8. Retirar Ollama (servicio + quadlet), conservar volumen, comprobar que ningún proceso escucha en `:11434`.
- [x] 9. Doc `docs/retirar-ollama-fase2.md`, actualizar `docs/llama-swap-local-stack.md` y archivar este plan.

## Verificación

| Prueba | Criterio |
|---|---|
| `curl -s :9093/v1/embeddings` con `bge-m3` | 200, `data[0].embedding` de 1024 dims |
| `graphrag ask` | responde con Ollama parado |
| `scrape-llm.fish`, `scrape-watch.fish`, `scrape-compare.fish` | resumen correcto vía `/v1` |
| `dms/sathiAi` | lista modelos y chatea |
| `systemctl --user status ollama` | inactivo; symlink del quadlet eliminado; `podman volume inspect ollama-data` intacto |
| VRAM en reposo (embeddings + chat) | ≤ ~11 GB (bge-m3 1,2 GB + llama3.2 4,5 GB) |
| Regresión fase 1 | las 9 rutas `local-*` siguen dando 200 |

## Rollback

Reactivar el quadlet `ollama`, `systemctl --user daemon-reload && systemctl --user start ollama` y devolver los `base_url` de los consumidores a `http://127.0.0.1:11434`. El volumen `ollama-data` nunca se borra, así que los modelos siguen ahí.

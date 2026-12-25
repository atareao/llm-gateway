# Proposal

## Why

El backend de inferencia local se sirve hoy con **llama-swap** (`127.0.0.1:9292`), un proxy que arranca y para `llama-server` bajo demanda. Se está retirando por completo y se ha validado un motor propio, **STRATA**, OpenAI-compatible en `http://127.0.0.1:8082/v1`, que sirve `qwen4-35b-a3b-ud-q4_k_xl` con 262144 tokens de contexto.

El benchmark (`docs/strata-vs-llamacpp.md`) muestra mejoras claras frente a llama.cpp: decode 89.8 tok/s en contexto corto (+36–50 %), ~3× decode a 205k (65–75 vs 20–22 tok/s), ~2.5× prefill (2349–2583 vs 741–1160 tok/s), needle recall correcto a 205k y MTP nativa con 52–62 % de aceptación. El requisito duro del usuario es **≥200k tokens de contexto**, que Strata cumple.

Por tanto, hay que reapuntar la ruta de Qwen4 a Strata y retirar o convertir a cloud las rutas `local-*` que apuntan a `:9292`, evitando dejar rutas huérfanas (en especial `nemotron-local`, que hoy no tiene fallback).

## What Changes

- **Reapuntar** la ruta `local-qwen4` a un backend estático de Strata: `base_url: http://127.0.0.1:8082/v1`, `model: qwen4-35b-a3b-ud-q4_k_xl`, manteniendo el backend de fallback OpenRouter.
- **Retirar o convertir a solo-cloud** las rutas que apuntan a `127.0.0.1:9292`: `local-fast`, `local-nemotron`, `nemotron-local`, `local-writer`, `local-coder`, `local-deepseek`, `local-agent`, `local-dime`, `local-oneshot`.
- **Cubrir `nemotron-local`**: eliminarla o dotarla de un backend cloud de respaldo (nunca dejar una ruta solo-local sin fallback).
- **Actualizar** `gateway.yaml.example` y la documentación afectada.
- Mantener **intacta** la ruta `localai` (`:9090`, LocalAI).

## Capabilities

### New Capabilities
- `local-inference/strata`: Motor de inferencia local STRATA en `127.0.0.1:8082`, OpenAI-compatible, sirviendo `qwen4-35b-a3b-ud-q4_k_xl` con 262144 tokens de contexto.

### Modified Capabilities
- `gateway`: La configuración de rutas (`local-qwen4` sobre Strata; ausencia de rutas `:9292`; cobertura de `nemotron-local`) cambia a nivel de requisito.

## Impact

- **Config:** `gateway.yaml.example` (versionado) y `~/.config/opencode/gateway.yaml` (vivo, no versionado).
- **Docs:** `docs/llama-swap-local-stack.md`, `docs/qwen4-concurrency.md`, `docs/retirar-ollama-fase2.md`; nuevo `docs/strata-local-stack.md`.
- **Sistemas:** `strata-qwen4.service` (systemd de usuario, en despliegue en paralelo). La desinstalación de llama-swap va en paralelo (otra tarea).
- **Sin cambios de código Rust:** se reutiliza `kind: static`; no se añaden tipos ni `kind` nuevos.

# Proposal

## Why

Ollama (`:11434`) es redundante para las funcionalidades de chat (que usan `llama-swap` en `:9292`) y, crucialmente, no proporciona un endpoint de embeddings dedicado y residente necesario para `graphrag`. Se requiere un servidor de embeddings dedicado y estable para garantizar la funcionalidad de `graphrag`.

## What Changes

- **BREAKING**: Se retira el servicio `ollama.service` y su symlink del quadlet.
- **NEW**: Se introduce un endpoint de embeddings dedicado y residente en `127.0.0.1:9093` utilizando `llama-server` con el modelo `bge-m3`.
- **MODIFICATION**: Los consumidores de chat (`scrape-*.fish`, `dms/sathiAi`) continúan usando `llama-swap` en `:9292/v1/chat/completions`, por lo que su comportamiento no cambia, solo se elimina la dependencia de Ollama.

## Capabilities

### New Capabilities
- `local-inference/embeddings`: Endpoint dedicado y siempre residente para embeddings (`/v1/embeddings`) usando `bge-m3` en `127.0.0.1:9093`.

### Modified Capabilities
- (Ninguna. El comportamiento de chat en `:9292` no cambia, solo se elimina la dependencia de Ollama.)

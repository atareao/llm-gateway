# Design

## Context

El servicio Ollama (`:11434`) está siendo retirado. Los consumidores de chat utilizan `llama-swap` en `:9292/v1/chat/completions`. La funcionalidad de embeddings requiere un servidor dedicado y residente para garantizar la estabilidad de `graphrag`. (Ver proposal.md para motivación).

## Goals / Non-Goals

**Goals:**
- Retirar `ollama.service` y su symlink.
- Implementar un endpoint de embeddings dedicado y residente en `127.0.0.1:9093` con `bge-m3`.
- Asegurar que los consumidores de chat (`scrape-*.fish`, `dms/sathiAi`) sigan funcionando vía `llama-swap`.

**Non-Goals:**
- Reentrenar modelos.
- Migrar clientes `crush`/`nvim`/`minuet` (ya usan `/v1`).
- Cambiar las rutas `local-*` del gateway.

## Decisions

**Decisión:** Utilizar `llama-server` dedicado y siempre residente en `127.0.0.1:9093` con `bge-m3` en lugar de depender de `llama-swap` para embeddings.
**Razón:** `llama-swap` sirve un modelo a la vez, lo que no satisface la necesidad de `graphrag ask` que requiere embeddings + generación de manera estable.
**Alternativas consideradas:** Usar Ollama para embeddings (rechazado por inestabilidad/dependencia) o integrar embeddings en `llama-swap` (rechazado por arquitectura de `llama-swap`).

## Risks / Trade-offs

[Risk] Interrupción de consumidores si la retirada no es completa.
→ [Mitigation] Conservar el volumen `ollama-data` y realizar una retirada controlada (parar servicio, eliminar symlink, `daemon-reload`).

## Migration Plan

1. Parar `ollama.service`.
2. Eliminar el symlink del quadlet.
3. Ejecutar `daemon-reload`.
4. Verificar que todos los consumidores (`scrape-*.fish`, `dms/sathiAi`, `graphrag`) funcionan correctamente.
5. Conservar el volumen `ollama-data`.

## Open Questions
(Ninguna. Todos los requisitos y decisiones están definidos en el spec y la propuesta.)

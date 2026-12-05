# Tasks

## 1. Fase 0: Preparación (SDD)
- [x] 1.1 Crear rama `feature/retirar-ollama-fase2` en `llm-gateway` y `feature/*` en `atareao/podman-quadlets`. (Verificación: `git status` muestra la rama correcta).
- [x] 1.2 Crear issue en `atareao/llm-gateway#58` y OpenSpec en `atareao/graphrag`. (Verificación: Issue y OpenSpec creados y asignados).

## 2. Fase 1: Implementación de Embeddings (Infra)
- [x] 2.1 Crear quadlet `llama-embed` en `atareao/podman-quadlets/llama/` con configuración específica. (Verificación: `podman inspect llama-embed` muestra configuración correcta).
- [x] 2.2 Habilitar y medir VRAM del quadlet. (Verificación: Logs de `llama-embed` confirman uso de GPU CDI y VRAM).
- [x] 2.3 Verificar endpoints `/health`, `/v1/models` y `/v1/embeddings` (1024 dims) con `llama-swap` parado. (Verificación: `curl http://127.0.0.1:9093/v1/embeddings` devuelve 200 y dimensiones correctas).
- [x] 2.4 Repetir verificación 2.3 con `llama-swap` activo. (Verificación: Ambos estados confirman la funcionalidad del endpoint).

## 3. Fase 2: Integración Graphrag (TDD)
- [x] 3.1 Escribir tests RED para cliente OpenAI-compatible (falta de `api_key`, `/v1/embeddings`, `/v1/chat/completions`). (Verificación: `cargo test` muestra fallos en los tests de nuevos requisitos).
- [x] 3.2 Implementar código mínimo para pasar los tests (GREEN). (Verificación: `cargo test` muestra 100% green).
- [x] 3.3 Refactorizar código (REFACTOR) con `cargo clippy -- -D warnings`. (Verificación: `cargo clippy` sin warnings).
- [x] 3.4 Ejecutar `graphrag ask` contra `:9093` y `:9292`. (Verificación: `graphrag ask` funciona correctamente usando ambos endpoints).

## 4. Fase 3: Consumidor Fish
- [x] 4.1 Modificar los tres scripts `scrape-*.fish` para usar `/v1/chat/completions` en `:9292`. (Verificación: Scripts modificados y testeados en entorno local).
- [x] 4.2 Probar la extracción de texto de `choices[0].message.content` en cada script. (Verificación: Salida de los scripts es el texto esperado).

## 5. Fase 4: Consumidor DMS
- [x] 5.1 Modificar `dms/sathiAi` para usar `/v1/models` y `/v1/chat/completions` en `:9292`. (Verificación: Prueba exitosa en la UI de SathiAi).

## 6. Fase 5: Retirada de Ollama
- [x] 6.1 Parar `ollama.service` y eliminar el symlink/quadlet de Ollama. (Verificación: `systemctl status ollama.service` inactivo y symlink eliminado).
- [x] 6.2 Comprobar que nada escucha en `:11434`. (Verificación: `lsof -i :11434` no devuelve resultados).
- [x] 6.3 Verificar que el volumen `ollama-data` persiste. (Verificación: `podman volume inspect ollama-data` existe).
- [x] 6.4 Verificar regresión de las 9 rutas `local-*`. (Verificación: Todas las 9 rutas funcionan correctamente post-retirada).

## 7. Fase 6: Cierre
- [x] 7.1 Crear `docs/retirar-ollama-fase2.md` y actualizar `docs/llama-swap-local-stack.md`. (Verificación: Documentación completa y actualizada).
- [x] 7.2 Realizar PRs y ejecutar `openspec archive retire-ollama-phase2`. (Verificación: Cambio archivado en `openspec/specs/`).
- [x] 7.3 Renombrar `plans/PLAN-022.md` a `plans/PLAN-022-ARCHIVED.md`. (Verificación: Archivo renombrado).
# PLAN-013 — Forzar no-stream en `gateway/local-nemotron-code` (2026-11-26)

Estado: DONE · Ámbito: configuración operativa de OpenCode (sin código en el repo).

## Contexto
La ruta `local-nemotron-code` no admite `stream` en `gateway.yaml`. Las peticiones curl de verificación fueron `streaming=false`, pero OpenCode emite SSE por defecto (4 peticiones `streaming=true` en los logs), con lo que el failover queda limitado al periodo anterior al primer byte.

## Objetivo
Probar si el overlay `body` del modelo en OpenCode puede forzar `stream: false` para que las llamadas del agente `build` usen no-stream y recuperen failover completo.

## Tareas
1. Backup con timestamp de `/home/lorenzo/.config/opencode/opencode.jsonc`.
2. Añadir `"stream": false` al objeto `body` de `providers.gateway.models.local-nemotron-code`, conservando `max_tokens: 2048` y `temperature: 0.2`. No tocar ningún otro modelo ni agente.
3. Validar con `jq -e .`.
4. Ejecutar `opencode run -m gateway/local-nemotron-code 'Responde SOLO OK'` y revisar `journalctl --user -u llm-gateway` para确认 si la nueva petición figura como `streaming=false`.
5. Si sigue `streaming=true`: restaurar el backup y reportar que OpenCode ignora el campo. Si pasa a `streaming=false`: mantener el cambio y actualizar `HANDOFF.md`.
6. Archivar este plan como `PLAN-013-ARCHIVED.md` con Estado DONE y casillas marcadas.

## Criterios de aceptación
- [x] JSONC válido.
- [x] Evidencia en logs del valor de `streaming` tras `opencode run`.
- [x] Cambio mantenido solo si funciona; si no, configuración idéntica a la inicial.
---
Resultado: intento fallido y revertido; OpenCode ignora/rompe con body.stream=false; se mantiene SSE.

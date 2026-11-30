# PLAN-012 — Ruta aislada `local-nemotron-code` para coding (2026-11-26)

Estado: DONE · Ámbito: configuración operativa (sin cambios de código en el repo).

## Objetivo
Añadir una ruta de gateway aislada `local-nemotron-code` para tareas de codificación con Nemotron local, sin alterar las rutas existentes `local-nemotron` ni `code`, y apuntar solo el agente `build` de OpenCode a esa ruta.

## Restricciones descubiertas
- El esquema de `gateway.yaml` (`Route` = `name` + `backend`; `Backend` = `kind`, `base_url`, `model`, `api_key_env`, `timeout_ms`, `profile`, `discovery`, `warmup`) NO admite defaults por ruta de `max_tokens`, `temperature` ni `stream`.
- Por tanto, los límites se fijan en OpenCode mediante el body del modelo del provider, no en el gateway.
- No se activa el proveedor `ollama` de OpenCode; se mantiene la policy deny y el plugin disable. No se reintroducen warmups.

## Tareas
1. Backup con timestamp de `~/.config/opencode/gateway.yaml` y `~/.config/opencode/opencode.jsonc`.
2. En `~/.config/opencode/gateway.yaml`, insertar tras la ruta `local-nemotron` una ruta `local-nemotron-code` con los mismos dos backends: local `http://localhost:11434/v1` + `nemotron-3.5-bolt:e4b` + `timeout_ms: 120000`; fallback `https://openrouter.ai/api/v1` + `deepseek/deepseek-v4.1-flash` + `api_key_env: OPENROUTER_API_KEY` + `timeout_ms: 120000`. No modificar ninguna otra ruta.
3. En `~/.config/opencode/opencode.jsonc`, dentro de `provider.gateway.models`, registrar `local-nemotron-code` con `name`, `capabilities.tools: true` y `body: { "max_tokens": 2048, "temperature": 0.2 }`. No tocar las entradas de modelos existentes.
4. En `~/.config/opencode/opencode.jsonc`, añadir un override del agente `build` dentro de `agents` con `model: "gateway/local-nemotron-code"` (y descripción breve). No cambiar `model` global (`gateway/code`) ni los agentes `title`, `explore`, `general`, `plan`.
5. Validar JSONC (`jq -e .`) y reiniciar `llm-gateway.service`.
6. Verificación E2E: `GET /v1/models` expone `local-nemotron-code`; `POST /v1/chat/completions` con `model=local-nemotron-code`, `max_tokens=512` devuelve `model: nemotron-3.5-bolt:e4b`, contenido correcto y usage; prueba de tool-call (get_weather) con `finish_reason: tool_calls`; `opencode models` lista `gateway/local-nemotron-code`; `opencode run -m gateway/local-nemotron-code` responde.
7. Confirmar regresiones: `rg -c '^\s+warmup:' gateway.yaml` = 0; `opencode models | rg '^ollama/'` vacío; `ss -tnp | rg ':11434.*opencode'` vacío.
8. Actualizar `/data/rust/llm-gateway/HANDOFF.md` con el cambio y marcar este plan como completado/renombrarlo a `PLAN-012-ARCHIVED.md`.

## Criterios de aceptación
- [x] Ruta `local-nemotron-code` visible en `/v1/models`.
- [x] Agente `build` usa `gateway/local-nemotron-code`; global sigue `gateway/code`.
- [x] `max_tokens=2048` y `temperature=0.2` efectivos en el body del modelo.
- [x] Tool-calling verify; sin warmups; sin proveedor Ollama en OpenCode.
- [x] Backups disponibles y HANDOFF actualizado.

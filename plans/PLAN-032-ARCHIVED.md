# PLAN-032 — qwen4 con 64K de contexto en llama-swap

Issue: #102 (https://github.com/atareao/llm-gateway/issues/102) — CERRADO

## Objetivo
Ampliar el contexto del modelo local `qwen4` de 32K a 64K tokens.

## Contexto
- `qwen4` lo sirve llama-swap (`:9292`) según `/data/podman-quadlets/llama/config.yaml`, entrada `qwen4`.
- PLAN-021 lo dejó con 32K: ~44 s de carga en frío, 13,4 GB VRAM.
- KV cuantizado (`-ctk q8_0 -ctv q8_0`).
- Ruta `local-qwen4` del gateway (`~/.config/opencode/gateway.yaml`) sin `min_context` propio: sin cambio.
- Config montado RO en el contenedor (`Volume=/data/podman-quadlets/llama/config.yaml:/etc/llama-swap/config/config.yaml:ro`), cambio exige reinicio.

## Alcance
- Cambio mínimo: `-c 32768` → `-c 65536` SOLO en `qwen4`. Sin tocar otros modelos.
- Reinicio de `llama-swap`.

## Tareas
- [x] Editar `/data/podman-quadlets/llama/config.yaml`: en `qwen4`, `-c 32768` → `-c 65536`. (diff aplicado en repo podman-quadlets, solo esa línea)
- [x] Reiniciar el servicio `llama-swap` (quadlet usuario). (`systemctl --user restart llama-swap` → active/running 2026-12-12 19:31:41 CET)
- [x] Verificar: `GET http://127.0.0.1:9292/v1/models` lista `qwen4`; carga real OK (HTTP 200, cold load 119.1s, sin 500/OOM). Contexto efectivo confirmado: `context_length/context_window/n_ctx = 65536`. VRAM con modelo cargado a 64K: 14650 MiB / 16380 MiB (margen ~1.35 GiB); reposo 749 MiB.
- [x] Documentar en `docs/` si aplica y cerrar el issue #102. (sin doc nueva: cambio operativo fuera del repo; evidencia en este plan. Issue cerrado.)

## Riesgos (resultado)
- VRAM: +~13.9 GiB total con modelo+KV a 64K en GPU 16 GiB; margen ~1.35 GiB. Sin OOM. No se requirió reversión.
- Otros modelos intactos.

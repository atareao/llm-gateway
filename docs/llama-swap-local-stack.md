# Backend local del gateway sobre llama-swap (fase 1)

> **⚠️ HISTÓRICO / RETIRADO (2026-12-25, issue #120).** La pila
> `llama-swap`/`llama-server` (`127.0.0.1:9292`) fue sustituida por **STRATA**
> (`http://127.0.0.1:8082/v1`, modelo `qwen4-35b-a3b-ud-q4_k_xl`). Las rutas
> `local-*` que apuntaban a `:9292` se retiraron o se convirtieron a solo-cloud.
> Documentación vigente: [`docs/strata-local-stack.md`](strata-local-stack.md).
> Este documento se conserva como registro de la fase 1.

## Qué es

Las rutas `local-*` del gateway ya no hablan con Ollama (`:11434`) sino con
**llama-swap** (`127.0.0.1:9292`), un proxy que arranca y para `llama-server`
bajo demanda. Motivo: llama.cpp soporta arquitecturas nuevas (Qwen4) antes que
Ollama, y permite control fino de VRAM/contexto.

Desde la fase 2, Ollama está retirado y todos los consumidores hablan `/v1`
(ver [`docs/retirar-ollama-fase2.md`](retirar-ollama-fase2.md)).

## Arquitectura

```
cliente (OpenCode, crush, minuet...)
   └─ llm-gateway :4010  ── ruta local-* ──►  llama-swap :9292
                                                └─ llama-server hijo (puerto 5800+n)
                                                     └─ GPU (un modelo a la vez)

llama-embed :9093  ──► embeddings bge-m3 (siempre residente)
consumidores /v1 (fish, dms, graphrag) ──► llama-swap :9292 (chat)
```

- El gateway solo cambia de `base_url`; no hay cambios de código Rust.
- `x-gateway-backend` en la respuesta indica qué backend sirvió la petición
  (`http://127.0.0.1:9292/v1#<modelo>` o el de pago si hubo failover).

## Ficheros implicados

| Fichero | Repo | Función |
|---|---|---|
| `llama/llama-swap.container` | `atareao/podman-quadlets` | Quadlet: imagen, GPU CDI, puerto 9292, montajes |
| `llama/llama-embed.container` | `atareao/podman-quadlets` | Quadlet: embeddings `bge-m3` en `:9093` |
| `llama/config.yaml` | `atareao/podman-quadlets` | Definición de los 6 modelos (`cmd` de `llama-server`) |
| `llama/README.md` | `atareao/podman-quadlets` | Uso rápido (chat y embeddings) |
| `~/.config/opencode/gateway.yaml` | no versionado | Rutas `local-*` → `:9292` + ruta `local-qwen4` |

## Cómo funciona

1. `llama-swap` escucha en `:9292` y conoce 6 modelos.
2. Al recibir una petición con `model: <id>`, si ese modelo no está cargado:
   para el proceso anterior (una GPU, un modelo), arranca `llama-server` con su
   `cmd`, espera `GET /health` y reenvía la petición.
3. Tras `ttl` segundos sin uso, para el proceso y libera la VRAM.

Modelos y flags relevantes:

| Modelo | GGUF | Flags propios |
|---|---|---|
| `llama3.2:3b` | blob de `ollama-data` (GGUF) | `-c 32768`, `--jinja` |
| `qwen3:8b-nothink` | blob de `ollama-data` (GGUF) | `-c 40960`, `--chat-template-kwargs '{"enable_thinking": false}'`, sampling de Qwen3 |
| `qwen2.5-coder:7b` | blob de `ollama-data` (GGUF) | `-c 32768` |
| `gemma3:4b` | blob de `ollama-data` (GGUF) | `--mmproj`, sampling de Gemma 3 |
| `nemotron-3.5-bolt:e4b` | blob de `ollama-data` (GGUF) | `--mmproj`, `--spec-draft-model` (MTP), `-c 96000` |
| `qwen4` | `/data/models/qwen4-35b/...REAP50` | `--ple` (tabla n-gram), `-lm mmap -lzm on`, KV `q8_0`, `-c 32768` |

Los GGUF se montan **read-only** desde el volumen `ollama-data` (`/ollama`),
sin duplicar disco; ese volumen se conserva tras retirar Ollama porque es el
origen de los blobs GGUF. `/data/models` se monta en `/models-extra`.

## Operación

```bash
# estado y logs
systemctl --user status llama-swap llama-embed
podman logs -f llama-swap

# modelos disponibles y estado (loaded/unloaded)
curl -s http://127.0.0.1:9292/v1/models | python3 -m json.tool

# embeddings
curl -s http://127.0.0.1:9093/v1/embeddings \
  -H 'Content-Type: application/json' \
  -d '{"model":"bge-m3","input":"hola"}'

# UI web y métricas
# http://127.0.0.1:9292/ui
# http://127.0.0.1:9292/metrics

# recargar configuración: basta editar config.yaml (hot reload, sondeo 2 s)

# reiniciar / parar
systemctl --user restart llama-swap
systemctl --user stop llama-swap
```

Los quadlets están enlazados en `~/.config/containers/systemd/` con
`WantedBy=default.target` (arrancan con la sesión).

## Verificación realizada (fase 1, 2026-12-05)

| Prueba | Resultado |
|---|---|
| 9 rutas `local-*` por el gateway | 200, `x-gateway-backend` con `:9292` |
| Arranque en frío `llama3.2:3b` | ~6 s |
| `qwen4` (13,4 GB) en frío | ~44 s, VRAM 13,4 GB, `17*23 = 391` |
| Streaming SSE | chunks correctos |
| `tool_calls` (`get_weather`) | `finish_reason=tool_calls`, argumentos válidos |
| Failover con llama-swap parado | cae a OpenRouter (`deepseek-v4.1-flash`) |
| Cambio de modelo | swap automático, sin reiniciar nada |

## Decisiones

- **Un modelo a la vez**: 16 GB de VRAM. `ttl: 600` para no tener la GPU ocupada
  indefinidamente.
- **Plantillas Jinja del GGUF** (`--jinja`), no las plantillas Go de Ollama: son
  formatos distintos. `qwen3:8b-nothink` se replica desactivando thinking con
  `--chat-template-kwargs`, no con una plantilla propia.
- **Sin `warmup`**: el warmup de `local-nemotron` recargaba cada 4 min y competía
  con el swap; el primer token paga el arranque en frío.
- **`qwen4` a 32K** (no 128K): con la tabla n-gram y KV `q8_0`, 128K dejaba la
  VRAM al límite y el swap necesita margen.
- **Embeddings fuera de llama-swap** (fase 2): un `llama-server --embeddings`
  dedicado en `:9093` evita swaps entre embeddings y chat.
- **`model_stuck` mide inactividad, no tiempo cargado** (2026-12-05): alertaba con el
  modelo en uso continuo (435 peticiones en 30 min). Ahora compara `ALERT_LOADED_MAX_SECONDS`
  con la última actividad del modelo en `/api/metrics/activity`. El contexto de nemotron
  sube a 96k: los `400` observados eran prompts de 64.103 tokens contra `-c 64000`.

- **Sathi.AI actualizado a 1.26.49** (2026-12-05): la versión anterior parcheada solo
  entendía `ollama.js`, retirado upstream. Usa el provider genérico `openai` con instancia
  `legacy_ollama` (`ollamaUrl=http://127.0.0.1:9292`) y `aiModel` con formato
  `legacy_ollama|<modelo>`; sin clave de API. Tras cambiar de revisión hay que reiniciar
  `dms.service` (la caché QML falla con `File name case mismatch`).

- El primer token de cada modelo tras el TTL tarda según su tamaño (6–44 s).
- `local-writer`, `local-deepseek` y `local-agent` comparten `qwen3:8b-nothink`:
  el swap es gratis entre ellas (mismo proceso).
- `llama-embed` ocupa ~0,75 GB de VRAM de forma permanente; con `qwen4` hay
  margen, pero no para dos modelos grandes a la vez.

## Monitorización y alertas

`llama/llama-swap-alert.{sh,service,timer}` (repo `podman-quadlets`) vigila
`/metrics`, `/v1/models` y `/api/metrics/activity` cada 5 minutos: caída del servicio,
VRAM alta sostenida (`ALERT_VRAM_PCT=92`), swap en el host, temperatura, modelo cargado
sin actividad real más de `ALERT_LOADED_MAX_SECONDS=1800` (última fila de actividad por
modelo; si no hay filas, usa el instante en que el script lo vio cargado) y reinicio del
contenedor. Notifica al `journal` siempre (`notify-send` como extra), con `NTFY_URL`
opcional. Estado en `~/.local/state/llama-swap-alert/state.json`; instalación y umbrales
en `llama/README.md` de `podman-quadlets`.

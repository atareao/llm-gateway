# Backend local del gateway sobre llama-swap (fase 1)

## Qué es

Las rutas `local-*` del gateway ya no hablan con Ollama (`:11434`) sino con
**llama-swap** (`127.0.0.1:9292`), un proxy que arranca y para `llama-server`
bajo demanda. Motivo: llama.cpp soporta arquitecturas nuevas (Qwen4) antes que
Ollama, y permite control fino de VRAM/contexto.

Ollama sigue vivo para los consumidores que usan su API nativa (`/api/chat`):
scripts `fish` (`scrape-*`), `dms/sathiAi` y `graphrag`.

## Arquitectura

```
cliente (OpenCode, crush, minuet...)
   └─ llm-gateway :4010  ── ruta local-* ──►  llama-swap :9292
                                                └─ llama-server hijo (puerto 5800+n)
                                                     └─ GPU (un modelo a la vez)
Ollama :11434  ──► consumidores de API nativa (/api/chat, /api/tags)
```

- El gateway solo cambia de `base_url`; no hay cambios de código Rust.
- `x-gateway-backend` en la respuesta indica qué backend sirvió la petición
  (`http://127.0.0.1:9292/v1#<modelo>` o el de pago si hubo failover).

## Ficheros implicados

| Fichero | Repo | Función |
|---|---|---|
| `llama/llama-swap.container` | `atareao/podman-quadlets` | Quadlet: imagen, GPU CDI, puerto 9292, montajes |
| `llama/config.yaml` | `atareao/podman-quadlets` | Definición de los 6 modelos (`cmd` de `llama-server`) |
| `llama/README.md` | `atareao/podman-quadlets` | Uso rápido |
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
| `llama3.2:3b` | blob de Ollama | `-c 32768`, `--jinja` |
| `qwen3:8b-nothink` | blob de Ollama | `-c 40960`, `--chat-template-kwargs '{"enable_thinking": false}'`, sampling de Qwen3 |
| `qwen2.5-coder:7b` | blob de Ollama | `-c 32768` |
| `gemma3:4b` | blob de Ollama | `--mmproj`, sampling de Gemma 3 |
| `nemotron-3.5-bolt:e4b` | blob de Ollama | `--mmproj`, `--spec-draft-model` (MTP), `-c 64000` |
| `qwen4` | `/data/models/qwen4-35b/...REAP50` | `--ple` (tabla n-gram), `-lm mmap -lzm on`, KV `q8_0`, `-c 32768` |

Los GGUF de Ollama se montan **read-only** desde el volumen `ollama-data`
(`/ollama`), sin duplicar disco. `/data/models` se monta en `/models-extra`.

## Operación

```bash
# estado y logs
systemctl --user status llama-swap
podman logs -f llama-swap

# modelos disponibles y estado (loaded/unloaded)
curl -s http://127.0.0.1:9292/v1/models | python3 -m json.tool

# UI web y métricas
# http://127.0.0.1:9292/ui
# http://127.0.0.1:9292/metrics

# recargar configuración: basta editar config.yaml (hot reload, sondeo 2 s)

# reiniciar / parar
systemctl --user restart llama-swap
systemctl --user stop llama-swap
```

El quadlet está enlazado en `~/.config/containers/systemd/llama-swap.container`
con `WantedBy=default.target` (arranca con la sesión).

## Verificación realizada (2026-12-05)

| Prueba | Resultado |
|---|---|
| 9 rutas `local-*` por el gateway | 200, `x-gateway-backend` con `:9292` |
| Arranque en frío `llama3.2:3b` | ~6 s |
| `qwen4` (13,4 GB) en frío | ~44 s, VRAM 13,4 GB, `17*23 = 391` |
| Streaming SSE | chunks correctos |
| `tool_calls` (`get_weather`) | `finish_reason=tool_calls`, argumentos válidos |
| Failover con llama-swap parado | cae a OpenRouter (`deepseek-v4.1-flash`) |
| Convivencia con Ollama | `/api/chat` nativo OK y ruta `local-*` OK a la vez |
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

## Riesgos y limitaciones

- **Ollama y llama-swap no se coordinan**: si Ollama tiene un modelo cargado
  (`keep_alive` por defecto 5 min) y llama-swap arranca `qwen4`, puede haber OOM.
  Mitigación actual: TTL corto en llama-swap y no usar ambos con modelos grandes
  a la vez. La fase 2 (retirar Ollama) elimina el problema.
- El primer token de cada modelo tras el TTL tarda según su tamaño (6–44 s).
- `local-writer`, `local-deepseek` y `local-agent` comparten `qwen3:8b-nothink`:
  el swap es gratis entre ellas (mismo proceso).

## Follow-ups (fase 2)

- Migrar scripts `fish`, `dms/sathiAi` y `graphrag` a `/v1` y apagar Ollama.
- Decidir si `bge-m3` (embeddings) se queda en Ollama o se sirve con llama.cpp.
- Alertas sobre `/metrics` (modelo cargado, VRAM, swaps).

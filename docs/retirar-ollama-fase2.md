# Retirada de Ollama (fase 2)

**Issue:** atareao/llm-gateway#58 · **Plan:** `plans/PLAN-022.md` · **Estado:** completado el 2026-12-05.

> **Nota de continuidad (2026-12-25, issue #120).** Esta fase dejó `llama-swap`
> (`127.0.0.1:9292`) como backend de chat local. En la fase siguiente ese endpoint
> se sustituyó por **STRATA** (`http://127.0.0.1:8082/v1`); las rutas `local-*` que
> apuntaban a `:9292` se retiraron o se convirtieron a solo-cloud. Ver
> [`docs/strata-local-stack.md`](strata-local-stack.md). El resto de este documento
> (retirada de Ollama y migración a `/v1`) sigue siendo válido.

## Qué es y por qué

Ollama (`:11434`) quedó en la fase 1 como backend de los consumidores de su API
nativa. Con `OLLAMA_CONTEXT_LENGTH=64000` ocupaba ~9,5 GB de VRAM con
`llama3.2:3b`, lo que impedía cargar `qwen4` (13,4 GB). La fase 2 lo retira y
migra todos los consumidores a la API OpenAI-compatible.

## Arquitectura final

| Componente | Endpoint | Modelos | Función |
|---|---|---|---|
| `llama-embed` | `127.0.0.1:9093` | `bge-m3` | Embeddings dedicados, siempre residentes |
| `llama-swap` | `127.0.0.1:9292` | 6 modelos de chat | Arranca/para `llama-server` bajo demanda |
| `llm-gateway` | `127.0.0.1:4010` | 9 rutas `local-*` | Proxy con failover a OpenRouter |
| `ollama.service` | — | — | **Retirado** |

## Reparto de endpoints

Son dos endpoints distintos a propósito: `llama-swap` sirve **un modelo a la vez**
en la GPU, y `graphrag ask` necesita embeddings y generación en la misma
operación. Un servidor de embeddings dedicado evita el swap entre ambos.

- `llama-embed`: `llama-server --embeddings --pooling cls`, GGUF de `bge-m3`
  (1024 dimensiones, contexto 8192), **+738 MiB de VRAM** (7451 → 8189 MiB).
- `llama-swap`: TTL de 600 s por modelo; las 9 rutas `local-*` del gateway
  apuntan a `:9292/v1`.

## Configuración de consumidores

`graphrag` (`~/.config/graphrag/config.toml`):

```toml
provider = "openai"
base_url = "http://127.0.0.1:9292/v1"          # chat: llama-swap
embed_base_url = "http://127.0.0.1:9093/v1"    # embeddings: llama-embed
api_key_env = "LOCAL_LLM_KEY"                  # valor dummy; no se valida
embed_model = "bge-m3"
ner_model = "llama3.2:3b"
summary_model = "llama3.2:3b"
```

- `scrape-llm.fish`, `scrape-watch.fish`, `scrape-compare.fish`: `POST
  :9292/v1/chat/completions` con `qwen3:8b-nothink` (sustituye al inexistente
  `qwen2.5:7b`); leen `choices[0].message.content`.
- `dms/sathiAi` (`~/.config/dms/plugins/sathiAi/ollama.js`): `GET /v1/models` y
  `POST /v1/chat/completions` contra `:9292`.
- `crush` y `nvim/minuet` ya hablaban `/v1`: sin cambios.

## Procedimiento ejecutado

```bash
systemctl --user stop ollama
rm ~/.config/containers/systemd/ollama.container
systemctl --user daemon-reload

# comprobaciones
systemctl --user is-active ollama            # inactive
ss -ltnp | rg ':11434'                       # sin resultados
podman volume inspect ollama-data            # existe
```

El quadlet original sigue en `atareao/podman-quadlets/ollama/` para el rollback.
El volumen `ollama-data` **no se borra**: de ahí salen los GGUF de `llama-swap`
y el de `bge-m3`.

## Verificación (2026-12-05)

| Prueba | Resultado |
|---|---|
| `:11434` | libre; ningún proceso escuchando |
| `llama-embed /health` | 200 `{"status":"ok"}` |
| `:9093/v1/embeddings` (`bge-m3`) | 200, vector de 1024 dimensiones |
| Embeddings con `llama-swap` parado | 200 (independiente) |
| `graphrag ask` con Ollama parado | responde con fuentes (`:9093` + `:9292`) |
| Ruta `local-fast` por el gateway | 200, `x-gateway-backend: http://127.0.0.1:9292/v1#llama3.2:3b` |
| `gateway.yaml` | sin ninguna referencia a `:11434` |
| Volumen `ollama-data` | intacto |

## Rollback

1. Restaurar el symlink del quadlet: `ln -s /data/podman-quadlets/ollama/ollama.container ~/.config/containers/systemd/` y `systemctl --user daemon-reload`.
2. `systemctl --user start ollama`.
3. `provider = "ollama"` en `~/.config/graphrag/config.toml`.
4. Devolver los `base_url` de los scripts `fish` y de `dms/sathiAi` a `http://127.0.0.1:11434`.

El volumen nunca se borró, así que los modelos siguen disponibles.

## Follow-ups

- Probar `dms/sathiAi` en la UI de DMS (la migración está verificada con `curl`).
- En `graphrag`, `extract_entities` (texto único) sigue usando `call_ollama` con
  `#[allow(dead_code)]`; el `build` ya va por el trait `LlmClient`.
- Alertas sobre `/metrics` de `llama-swap` (modelo cargado, VRAM, swaps).

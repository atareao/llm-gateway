# Backend local del gateway sobre STRATA (fase 2)

**Issue:** atareao/llm-gateway#120 · **Plan:** `plans/PLAN-040.md` · **Change OpenSpec:** `switch-local-backend-to-strata` · **Sustituye a:** [`docs/llama-swap-local-stack.md`](llama-swap-local-stack.md)

> **Nota (2026-12-28, issue #128):** se evaluó sustituir STRATA por PolyStrata y **no se
> conmutó** (NO-GO: prefill 16–25 % peor); el despliegue de prueba de PolyStrata se
> **desmontó** ese mismo día y STRATA 0.1.94 sigue igual, sin cambios. Esta pila sigue
> vigente. Ver [`docs/polystrata-local-stack.md`](polystrata-local-stack.md).

## Qué es

El backend de inferencia local del gateway es **STRATA**, un motor propio C++/CUDA
OpenAI-compatible que sirve el modelo **`qwen4-35b-a3b-ud-q4_k_xl`** con
**262144 tokens de contexto** (`qwen4exp`, cuantización UD-Q4_K_XL + capa MTP).
Sustituye a la pila `llama-swap`/`llama-server` (`127.0.0.1:9292`), retirada.

STRATA se expone en `http://127.0.0.1:8082/v1`:

| Endpoint | Uso |
|---|---|
| `GET /health` | Estado: `{status, max_context, model, loaded, service}` |
| `GET /v1/models` | Anuncia `qwen4-35b-a3b-ud-q4_k_xl` (`context_length: 262144`) |
| `POST /v1/chat/completions` | Chat compatible con la API de OpenAI |

El requisito duro del proyecto (**≥200k tokens de contexto**) queda cubierto:
`max_context = 262144`, verificado con needle recall a ~205k en el benchmark
([`docs/strata-vs-llamacpp.md`](strata-vs-llamacpp.md)).

## Arquitectura

```mermaid
flowchart LR
  C["cliente (OpenCode, subagentes, crush…)"] --> G["llm-gateway :4010"]
  G -->|"ruta local-qwen4 (primario)"| S["STRATA :8082/v1<br/>qwen4-35b-a3b-ud-q4_k_xl<br/>ctx 262144"]
  G -.->|"failover si STRATA cae"| O["OpenRouter<br/>deepseek/deepseek-v4.1-flash"]
  S --> GPU["GPU + RAM (un modelo residente)"]
  E["llama-embed :9093"] --> EMB["embeddings bge-m3"]
```

- El gateway **no cambia código Rust**: STRATA habla la API de OpenAI, así que se
  integra como backend `kind: static`. Solo cambia la configuración.
- `x-gateway-backend` en la respuesta indica el backend que sirvió la petición
  (`http://127.0.0.1:8082/v1#qwen4-35b-a3b-ud-q4_k_xl`, o el de OpenRouter si hubo
  failover).
- El puerto `8082` se eligió porque `8080` lo ocupa Ollama y `8081` un contenedor
  podman.

## Ficheros implicados

| Fichero | Repo | Función |
|---|---|---|
| `strata-qwen4.service` | `podman-quadlets` / systemd de usuario | Unidad que arranca `strata serve` en `:8082` (`--context 256k --kv q4_0 --mtp on --vision off --access local`) |
| `gateway.yaml.example` | `llm-gateway` (versionado) | Ruta `local-qwen4` sobre STRATA + respaldo OpenRouter |
| `~/.config/opencode/gateway.yaml` | no versionado | Config **viva** aplicada a mano (ver *Diff de la config viva*) |
| `docs/strata-vs-llamacpp.md` | `llm-gateway` | Benchmark STRATA vs llama.cpp (motivación del cambio) |
| `docs/qwen-local-exploration.md` | `llm-gateway` | Baseline llama.cpp (histórico) |

## Cómo habilitar / desplegar

1. **Servicio.** La unidad systemd de usuario `strata-qwen4.service` arranca STRATA
   en `http://127.0.0.1:8082/v1` con el modelo `qwen4-35b-a3b-ud-q4_k_xl`. Con
   linger activo sobrevive al cierre de sesión.
2. **Verificar el motor.**
   ```bash
   curl -s http://127.0.0.1:8082/health          # status ok, max_context 262144
   curl -s http://127.0.0.1:8082/v1/models | jq '.data[].id'
   # → "qwen4-35b-a3b-ud-q4_k_xl"
   ```
3. **Gateway.** La ruta `local-qwen4` de `gateway.yaml` apunta su primer backend a
   `http://127.0.0.1:8082/v1` con `model: qwen4-35b-a3b-ud-q4_k_xl`, seguido del
   respaldo OpenRouter `deepseek/deepseek-v4.1-flash`.
4. **Reiniciar el gateway** para que cargue la config nueva (`systemctl --user restart
   llm-gateway` o el mecanismo habitual). La config se lee al arrancar.
5. **Verificar end-to-end** (`<ruta>` = `local-qwen4`):
   ```bash
   curl -sS -o /dev/null -D- http://127.0.0.1:4010/v1/chat/completions \
     -H 'content-type: application/json' \
     -d '{"model":"local-qwen4","messages":[{"role":"user","content":"di ok"}]}' \
     | rg -i x-gateway-backend
   # → x-gateway-backend: http://127.0.0.1:8082/v1#qwen4-35b-a3b-ud-q4_k_xl
   ```

## Variables / configuración

| Clave | Valor | Efecto |
|---|---|---|
| `base_url` (backend local) | `http://127.0.0.1:8082/v1` | Endpoint OpenAI-compatible de STRATA |
| `model` (backend local) | `qwen4-35b-a3b-ud-q4_k_xl` | Nombre **exacto** servido por STRATA (`GET /v1/models`) |
| `timeout_ms` (backend local) | `600000` | Contextos largos (≥200k) tardan en prefill |
| `max_context` (STRATA) | `262144` | Ventana de contexto disponible (≥200k requerido) |
| Fallback OpenRouter | `deepseek/deepseek-v4.1-flash` | Respaldo si STRATA cae (failover del gateway) |

## Retirada de llama-swap

STRATA sustituye a `llama-swap` como **único** backend de chat local. Las rutas
`local-*` que apuntaban a `127.0.0.1:9292` se retiraron o se consolidaron sobre
STRATA (issue #125; ver [`docs/llama-swap-local-stack.md`](llama-swap-local-stack.md)).

## Diff de la config viva (`~/.config/opencode/gateway.yaml`)

Backup previo: `~/.config/opencode/gateway.yaml.bak-20261225`.

| Ruta | Antes | Después |
|---|---|---|
| `local-qwen4` | `:9292/v1` (`qwen4`, timeout 600 s, `warmup`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`, timeout 600 s) + OpenRouter |
| `local-writer` | `:9292/v1` (`qwen3:8b-nothink`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`) + OpenRouter — **local + fallback** |
| `local-coder` | `:9292/v1` (`qwen2.5-coder:7b`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`) + OpenRouter — **local + fallback** |
| `local-agent` | `:9292/v1` (`qwen3:8b-nothink`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`) + OpenRouter — **local + fallback** |
| `local-dime` | `:9292/v1` (`gemma3:4b`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`) + OpenRouter — **local + fallback** |
| `local-oneshot` | `:9292/v1` (`gemma3:4b`) + OpenRouter | **`:8082/v1`** (`qwen4-35b-a3b-ud-q4_k_xl`) + OpenRouter — **local + fallback** |
Nota: la ruta `localai` (`:9090`, LocalAI) se eliminó el 2026-12-26 (issue #124)
porque LocalAI no está instalada en el host.
Nota (2026-12-26, issue #125): `local-fast`, `local-nemotron`, `nemotron-local` y
`local-deepseek` se **retiraron** del example; las cinco `local-*` restantes se
consolidaron sobre Strata `:8082/v1` con fallback OpenRouter, igual que
`local-qwen4`.

Ninguna ruta queda apuntando a `127.0.0.1:9292`. La config viva **no está
versionada**: el cambio real se aplica a mano (el `gateway.yaml.example` del repo es
la plantilla).

## Decisiones

- **`kind: static`, sin código nuevo.** STRATA ya expone la API de OpenAI; añadir un
  `kind: strata` solo ampliaría la superficie de código sin aportar valor.
- **Conservar el nombre `local-qwen4`** y su fallback OpenRouter: los consumidores
  (`opencode.jsonc`, subagentes) referencian `gateway/local-qwen4`.
- **Sin `warmup`.** El ping keep-alive existía por el TTL de `llama-swap`; STRATA
  mantiene el modelo residente, así que es innecesario.

## Follow-ups

- Confirmar que `strata-qwen4.service` arranca solo y sobrevive reinicios (linger).
- Medir consumo de RAM/VRAM en régimen real (benchmark: pico 48.7 GB RAM / 15.5 GB VRAM a 205k).
- Vigilar `llm_gateway_failover_total` para dimensionar la ventana de failover.
- `graphrag`/consumidores de embeddings siguen en `llama-embed` (`:9093`); STRATA no
  sustituye el endpoint de embeddings.

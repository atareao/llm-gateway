# Concurrencia de qwen4 y backpressure local→cloud

> **⚠️ PARCIALMENTE HISTÓRICO (2026-12-25, issue #120).** La pila local ya no es
> `llama-swap` + `llama-server` (`:9292`) sino **STRATA** (`:8082`), con un modelo
> residente por instancia: las secciones sobre swaps, TTL, `--parallel`/slots y
> `concurrencyLimit` de llama-swap describen la fase 1. El patrón de **backpressure
> + failover a OpenRouter** del gateway sigue vigente y aplica igual a STRATA
> (ver [`docs/strata-local-stack.md`](strata-local-stack.md)).

## Qué es

Cómo se comporta la pila de inferencia local (`llama-swap` + `llama-server` sirviendo `qwen4`) cuando se satura, y cómo `llm-gateway` la complementa con **failover** a OpenRouter. Es la referencia del ajuste que evita que las peticiones se encolen sin fin y agoten los timeouts de cliente.

## Ficheros implicados

| Fichero | Repo | Qué contiene |
|---|---|---|
| `llama/config.yaml` | `podman-quadlets` | Modelo `qwen4`: `--parallel 2`, `concurrencyLimit: 2`, `disableKeepAlives: true` |
| `gateway.yaml` | `opencode` | Ruta `local-qwen4` (backend qwen4 → fallback OpenRouter), `warmup` |
| `opencode.jsonc` | `opencode` | Modelo `local-qwen4` (`enable_thinking=false`), repunte de subagentes |

En el gateway, el comportamiento relevante vive en `src/proxy.rs` (`route_with_failover`, `is_retryable`).

## Cómo funciona

Hay **dos colas** distintas, y solo la primera es de llama-swap:

1. **Cola de llama-swap (routing/swap).** Serializa los *swaps* de modelo y encola peticiones mientras el modelo elegido carga. Cuando el modelo ya está cargado, deja de encolar y reenvía a `llama-server`. Dispone de un `scheduler` FIFO con prioridad por modelo (`scheduler.settings.fifo.priority`).
2. **Cola de llama-server (inferencia).** Con `--parallel N` hay N slots. Si los N están ocupados, las peticiones entrantes **esperan dentro de llama-server** a que se libere un slot (no hay 429). Con `--parallel 1` esta espera es estrictamente serial y es la causa de los timeouts.

**Backpressure de llama-swap.** `models.*.concurrencyLimit` (y el global `globalConcurrencyLimit`) acotan las peticiones simultáneas. Al superar el límite, llama-swap devuelve **HTTP 429 inmediato, NO encola**.

**Papel del gateway.** `route_with_failover` reintenta el siguiente backend ante **error de conexión, timeout, 429 o 5xx antes del primer byte**; un `4xx` distinto de 429 se devuelve tal cual. Por tanto, el 429 de llama-swap se traduce en **failover a OpenRouter** (`deepseek/deepseek-v4.1-flash`), que responde en ~0.5 s.

```mermaid
flowchart LR
  R[request] --> LS{llama-swap}
  LS -->|"< 2 activas"| L["llama-server local (2 slots)"]
  LS -->|">= 2 activas"| E["429 inmediato"]
  E --> G[gateway failover] --> C["OpenRouter deepseek (~0.5s)"]
```

### `transport_error` tras un stream

llama-server anuncia keep-alive en una respuesta *streameada* y luego cierra la conexión; la siguiente petición sobre esa conexión muerta falla con `transport_error` / `502 proxy error: EOF` (se observó a ~54 s). El reintento funciona porque abre conexión nueva. Remedio: `disableKeepAlives: true` en el modelo.

## Configuración / variables

En `llama/config.yaml`, dentro de `"qwen4"`:

| Clave | Valor | Efecto |
|---|---|---|
| `--parallel 2` (en `cmd`) | 2 | Dos slots; `-c 262144` se reparte en **131 072 por slot**. |
| `concurrencyLimit` | `2` | Con 2 activas, la 3ª+ recibe **429** (no encola). |
| `disableKeepAlives` | `true` | Abre conexión nueva por petición; elimina el EOF tras stream. |
| `ttl` | `600` | Descarga el modelo tras 10 min sin uso. |

En `gateway.yaml`, ruta `local-qwen4`: backend `http://127.0.0.1:9292/v1` modelo `qwen4` (timeout 600 s) + `warmup` cada 300 s, y fallback OpenRouter `deepseek/deepseek-v4.1-flash`.

## Cómo habilitar/desplegar

1. Editar `llama/config.yaml` y **recargar en caliente**: llama-swap corre con `LLAMA_SWAP_WATCH_CONFIG=true`, así que detecta el cambio y reinicia el modelo (no hace falta reiniciar el contenedor).
2. Verificar slots: `podman exec llama-swap sh -c 'curl -s localhost:5806/slots'` → 2 slots, `n_ctx=131072`.
3. Verificar backpressure: lanzar >2 peticiones concurrentes y comprobar que la 3ª+ devuelve **429** en pocos ms.
4. Verificar failover: por el gateway, el 429 debe producir `attempts=2 failover=true outcome="success"` con latencia ~0.5 s.

## Decisiones

- Acotar la concurrencia local con **`concurrencyLimit` (429)** en vez de un gestor de colas externo. llama-swap ya encola FIFO durante el swap y ahora rechaza rápido al saturarse; el gateway convierte ese rechazo en failover. Un gestor por delante solo reordena, no añade capacidad (solo hay 2 slots reales).
- No subir `--parallel` a 3/4: el contexto se repartiría a 87K/64K por slot y los contextos reales (~62K) rozan el techo de 64K.
- Se usa `concurrencyLimit` por modelo (no `globalConcurrencyLimit`) porque el ajuste atañe solo a qwen4.

## Follow-ups

- **Coste**: con 4 sesiones simultáneas, ~2 peticiones desbordan a OpenRouter (se vieron entradas de ~65 000 tokens a ~$0.0087). Cerrar sesiones (AGENTS.md: una tarea por sesión) mantiene 2 en local y 0 en nube.
- Vigilar `llm_gateway_failover_total` para dimensionar la saturación.
- Si se añaden más modelos locales, valorar `scheduler.settings.fifo.priority`.

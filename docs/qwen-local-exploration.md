# Exploración local Qwen4-35B-A3B (MoE) — 2026-12-23

## Objetivo
Ejecutar Qwen4 MoE (Qwen4-35B-A3B) localmente: RTX 4060 Ti 16GB, Ryzen 7 7700X, 61GB DDR5. Requisito duro del usuario: contexto MÍNIMO 200k tokens por petición. Objetivo de rendimiento: 40–50 tok/s.

## Stack activo descubierto
- NO es Ollama (instalado pero servicio parado). El stack real es **llama-swap** en podman rootless: contenedor `llama-swap`, imagen `ghcr.io/mostlygeek/llama-swap:unified-cuda13`, endpoint OpenAI-compatible en `http://127.0.0.1:9292`, config fuente: `/data/podman-quadlets/llama/config.yaml` (quadlet user-generated en `~/.config/containers/systemd/`, no editar manualmente).
- Modelo GGUF: `/data/models/qwen4-35b/Qwen4-35B-A3B-16GB-REAP50-UD-Q4_K_XL.gguf` (13GB, REAP50 pruned UD-Q4_K_XL) + tabla PLE obligatoria `Qwen4-35B-A3B-ngram-table-IQ4_NL.gguf_file` (11GB; sin ella el modelo NO carga: falta `per_layer_token_embd.weight`).
- llama.cpp v1.1.1-dev con CUDA en `/data/build/llama.cpp/build/`.

## Configuración ganadora (producción, verificada 2026-12-23)
Flags qwen4 en config.yaml: `-ngl 90 -c 262144 --n-cpu-moe 16 --moe-cache-mib 1024 --batch-size 512 --ubatch-size 512 -ctk q4_0 -ctv q4_0 -fa on --jinja --parallel 1` + sampling `--temp 1.0 --top-p 0.95 --top-k 20 --min-p 0`. TTL 600s, concurrencyLimit 2.
NOTA: `--parallel 2` dividía el contexto entre slots (196.608/slot < 200k exigido); por eso `--parallel 1` con `-c 262144`.

## Benchmarks medidos (todo con prompts reales ≥200k tokens vía API streaming)
| Métrica | Valor |
|---|---|
| Prompt validado | 205.463–205.763 tokens (sin OOM, ctx 262.144) |
| Prefill @205k | ~741 tok/s (baseline E0) → hasta ~1160 tok/s tras tuning (259s→177s TTFT) |
| Decode baseline (q8_0, n-cpu-moe 28) | ~16 tok/s |
| Decode tras tuning (KV q4_0, n-cpu-moe 16) | ~20–22 tok/s (+29%) |
| Decode a contexto corto (<32k, logs 5 dic) | ~60–66 tok/s |

Experimentos fallidos/interesesantes:
- KV q8_0→q4_0: sin efecto en decode; mejora prefill.
- `--n-cpu-moe` 28→20→16: +25% luego +3% (retornos decrecientes por VRAM 16GB).
- Sin tabla PLE: el modelo no carga (tensor requerido).
- Especulativa MTP (`--spec-type draft-mtp` soportada por el build pero exige draft model GGUF separado inexistente; crash). Variant ngram-cache: 15,5 tok/s (peor).
- Los 62–66 tok/s históricos eran con prompts cortos: el slot "soportaba" 128k pero nunca se llenó. Decode decae con profundidad de KV.

## Veredicto contra objetivos
- ✅ Contexto ≥200k: CUMPLIDO y validado end-to-end (petición real de 205k+ tokens).
- ❌ 40–50 tok/s a profundidad 205k: NO alcanzable en este hardware con este stack (~22 tok/s techo). Causa física: expertos MoE parcialmente en DDR5 (~80–90 GB/s) + atención profunda.
- ✅ 40+ tok/s a contexto corto/medio (<32k): SÍ (~60–66 tok/s).

Rutas para cerrar la brecha si se reintentara: draft model compatible MTP (p.ej. Qwen4-5B), GPU de más VRAM (24GB+ permitiría n-cpu-moe menor), o KTransformers/otro runtime híbrido especializado.

## Ficheros implicados
- Config servicio: `/data/podman-quadlets/llama/config.yaml` (entrada `"qwen4"`).
- Modelos: `/data/models/qwen4-35b/` (incluye descarga parcial Q2_K en `q2k/`, no usada).
- Resultados experimentales: `/tmp/opencode/tuning-results.md`, `/tmp/opencode/INFORME-FINAL.md` (transitorios, mover si persisten).
- Logs históricos: `/data/models/qwen4-35b/server.log`, `server128k.log`.

## Cómo habilitar/usar
El modelo arranca on-demand: cualquier petición a `http://127.0.0.1:9292/v1/chat/completions` con `"model":"qwen4"` lo carga (healthCheckTimeout 300s). Sampling recomendado thinking: temp=1.0, top_p=0.95, top_k=20.

## Decisiones y follow-ups
- Decisión: Ruta B (llama.cpp/llama-swap) sobre Ruta A (Ollama); Ollama descartado salvo comparación futura.
- Follow-up opcional: integrar backend local OpenAI-compatible en llm-gateway (`gateway.yaml`, failover local→remoto) como cambio OpenSpec pendiente.
- Follow-up opcional: probar draft MTP cuando exista GGUF compatible.

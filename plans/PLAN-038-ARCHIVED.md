# Qwen4-35B-A3B Local Execution Plan

## Goal
Enable local execution of Qwen4 MoE (Qwen4-35B-A3B) targeting 40–50 tok/s inference with MINIMUM 200k token context (user-mandated hard requirement; native config uses -c 393216).

## Hardware state
- GPU: RTX 4060 Ti 16GB (SM 8.9, ~288 GB/s GDDR6)
- CPU: Ryzen 7 7700X 8C/16T
- RAM: 61GB DDR5 (~44GB free)
- Storage: /data partition 247GB free; / has 31GB (insufficient for models)
- Ollama installed but service not running.

## Model architecture insights (from handoff)
- Qwen4-35B-A3B is a hybrid Gated DeltaNet + sparse MoE with 35B total params, 3B activated per token.
- Attention: hybrid (30 linear + 10 full-attention with indexer budget 2048).
- Native context 1M tokens.
- MoE: 256 experts, 3 active.
- MTP (multi-token prediction) head.
- Quantizations: UD-Q3_K_XL ~31GB, UD-Q4_K_XL ~36GB.
- Ollama model `qwen4:35b-a3b-q4_K_M` ~37GB.

## Software stack options (pending decision)
- **Ruta A (Ollama)**: Pre-built, easier setup, but may not hit 40–50 tok/s on this hardware without significant offload tuning. Current Ollama service not running.
- **Ruta B (llama.cpp + GGUF unsloth)**: Greater control over offloading, MTP/speculative decoding, KV cache quantization. Potential to hit 40–50 tok/s with hybrid CPU/GPU offload (experts in RAM, attention in VRAM). Requires building llama.cpp with CUDA support, converting to GGUF unsloth, configuring `llama-server` flags.

## Technical tasks (ordered by dependency)
a. **Benchmark llama.cpp**: Test inference with Qwen4-35B-A3B GGUF unsloth on RTX 4060 Ti (referencia histórica del GGUF ya existente: Qwen4-35B-A3B-16GB-REAP50-UD-Q4_K_XL.gguf). Key flags to evaluate: `--n-cpu-moe`, `--flash-attn on`, `--cache-type-k q8_0`, `--cache-type-v q8_0`, `--ctx-size 204800` (mínimo 200k, objetivo real 393216), `--jinja`, MTP/speculative decoding parameters. Measure tok/s at various context lengths (e.g., 32k, 128k, 200k+).
b. **Benchmark Ollama**: If feasible, pull `qwen4:35b-a3b-q4_K_M` and measure tok/s on same hardware for comparison.
c. **KV cache & quantization study**: Determine optimal quantization (Q3_K_XL vs Q4_K_XL) and cache configuration for 200k context within /data space (~2–4GB KV hybrid). Test `--cache-type` and size flags.
d. **Hybrid offload validation**: Validate CPU/GPU offload pattern: experts in RAM (system memory), attention in VRAM. Measure impact on tok/s and latency.
e. **Decision matrix**: Compare Ruta A vs Ruta B against target 40–50 tok/s, context viability, and implementation effort. Document recommendation (likely Ruta B given performance headroom).
f. **RustXNG MCP integration**: Ensure the RustXNG search tools remain configured and usable for future exploration phases.

## Architectural maps to produce
- MoE activation pattern diagram (experts routing, active params).
- KV cache hybridization strategy (VRAM vs system RAM).
- Offload hierarchy: model weights → VRAM → RAM → swap.
- Flag sensitivity map for llama.cpp performance parameters.

## Deliverables
- `PLAN.md` (this file).
- Benchmark scripts (bash/Python) for tasks 5a–5d.
- Decision document (markdown) Ruta A vs B.
- Updated RustXNG configuration if needed.
- `docs/qwen-local-exploration.md` summarizing findings.

## Estado verificado 2026-12-23

* Stack activo REAL: llama-swap (podman quadlet, rootless, imagen ghcr.io/mostlygeek/llama-swap:unified-cuda13) en 127.0.0.1:9292, config en /data/podman-quadlets/llama/config.yaml. NO es Ollama (Ollama existe pero servicio parado).
* Modelo qwen4 YA configurado y cargable on-demand con flags: --model /models-extra/qwen4-35b/Qwen4-35B-A3B-16GB-REAP50-UD-Q4_K_XL.gguf --ple ngram-table IQ4_NL, -ngl 90, -c 393216, --n-cpu-moe 28, --moe-cache-mib 1024, -ctk q8_0 -ctv q8_0, -fa on, --jinja, --parallel 2, sampling temp 1.0/top_p 0.95/top_k 20/min_p 0. TTL 600s, concurrencyLimit 2.
* GGUF REAP50 UD-Q4_K_XL de 13GB ya descargado en /data/models/qwen4-35b/ (5 dic), junto con tabla n-gram PLE de 11GB. También existe descarga parcial/incompleta de una variante Q2_K en /data/models/qwen4-35b/q2k/.
* Benchmarks previos (logs server.log/server128k.log, 5 dic): ~62–66 tok/s a ctx 32k y ~59–65 tok/s a ctx 128k → OBJETIVO 40–50 tok/s YA SUPERADO con holgura.
* Ruta B (llama.cpp vía llama-swap) es事实mente la ruta activa; Ruta A (Ollama) queda descartada salvo comparación.
* Pendiente: validar ≥200k de contexto real sin OOM/degradación (benchmark en curso) y decidir si la instalación es definitiva o requiere systemd propio fuera de podman.
## Resultado final (cerrado)

Objetivos resueltos así:
- Contexto ≥200k: ✔ validado (ctx 262.144, parallel 1, petición real 205k+ tokens).
- 40–50 tok/s: ✖ techo ~22 tok/s a profundidad ~200k (hardware actual); 60–66 tok/s a contexto corto (<32k).
- Ruta B (llama.cpp/llama-swap) activa en producción. Ver detalle en `docs/qwen-local-exploration.md`.

Estado de tareas del plan:
- [x] **a.** Benchmark hecho (baseline y post-tuning, con prompts reales ≥200k).
- [x] **b.** Ollama descartado / no comparado en profundidad (stack activo es llama-swap; Ruta B seleccionada).
- [x] **c.** Configuración ganadora aplicada y verificada.
- [x] **d.** Validación end-to-end de contexto ≥200k completada.
- [x] **e.** Tuning de rendimiento ejecutado (KV q4_0, n-cpu-moe 16, batch/ubatch 512).
- [x] **f.** Documentación y handoff actualizados.

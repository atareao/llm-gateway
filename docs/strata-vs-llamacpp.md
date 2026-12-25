# Strata vs llama.cpp — Qwen4-35B-A3B en RTX 4060 Ti 16GB

**Fecha:** 2026-12-25 · **Máquina:** Ryzen 7 7700X, 61GB DDR5, RTX 4060 Ti 16GB (driver 620.73.04), Arch Linux · **Alcance:** benchmark local; sin cambios de código en llm-gateway

## Por qué esta prueba

Strata (github.com/Niko1221/Strata) es un motor propio C++/CUDA (geometría `qwen4exp`/`q4_lite`) que reporta >2× de decode frente a llama.cpp con el mismo Qwen4-35B-A3B, gracias a decodificación especulativa MTP integrada, caché adaptativa de expertos y KV streaming. El baseline local (llama-swap + llama.cpp CUDA 13, REAP50 UD-Q4_K_XL + tabla PLE 11GB) está documentado en `docs/qwen-local-exploration.md`: 60–66 tok/s de decode en contexto corto, 20–22 tok/s a ~200k, prefill 741–1160 tok/s, y MTP no funcional (draft GGUF inexistente).

## Qué se instaló

- Strata Terminal 0.2.42 (build 0.1.94), sin sudo, datos en `/data/strata` (`STRATA_DATA_DIR`).
- El GGUF REAP50 local **no es importable**: "not a model size Strata knows" (el motor exige la geometría completa de expertos; REAP50 poda la mitad).
- Ruta elegida: GGUF **UD-Q4_K_XL** propio de Strata (la misma cuantización que el baseline), familia `qwen4-35b-a3b`, motor `qwen4exp` 0.1.94. Descarga 37.9GB (modelo 36.2GB + capa draft MTP 1.7GB), huella ~39GB.
- Serving: `127.0.0.1:8082` (el 8080 lo ocupa Ollama y el 8081 un contenedor podman), `--context 256k --kv q4_0 --vision off --mtp on --access local`. `/health`: `max_context 262144`.
- llama-swap se detuvo durante la medición (con consentimiento del usuario); VRAM liberada 15.2GB.

## Resultados — suite estándar (`strata bench run`, standard-v1, n=3)

21/21 peticiones, 0 fallos, 2min47s en total. Medianas:

| Caso | Prompt tok/s | Decode tok/s | TTFT |
| --- | ---: | ---: | ---: |
| Corto (~80 tok) | n/a | **89.8** (86.4–90.3) | 0.29s |
| 4K | 2515 | **85.3** (77.3–93.0) | 1.64s |
| 16K | 2727 | **75.6** (75.0–90.4) | 6.03s |

Sanity: 10/12 (tool calls 4/4; 2 fallos de formato JSON estricto en I2/R4 — el modelo envuelve el JSON en prosa).
Informe de la suite: `/tmp/opencode/strata-bench/standard-run1/` (README.md + results.json).

## Resultados — contexto ~205k tokens (requisito duro ≥200k)

Prompts de 1.200.050 caracteres → **204.833–204.865 prompt tokens** (tokenizer del engine). Tres pasadas:

| Pasada | Prompt tok/s | TTFT | Decode tok/s | Notas |
| --- | ---: | ---: | ---: | --- |
| Velocidad ("responde OK") | 2349 | 31.7s | 74.4 | 131.072 tokens cacheados (conversation cache) |
| Needle (código al 50%) | 2564 | 74.2s | 75.0 | **✓ recuperó ZULU-7741** |
| Decode sostenido (≥400 palabras) | 2583 | 79.3s | **65.4** (700 tok) | prefill fresco; MTP 340/547 aceptados (62.2%) |

- **Needle recall a 205k de profundidad: OK** (código secreto exacto enterrado al 50% del heno).
- **Conversation cache funcional**: repetir un prompt idéntico reutiliza 128k de KV (TTFT 79s → 32s).
- MTP activo en todas las pasadas: aceptación 52–62%.

## Memoria

- Pico RAM: **48.7GB / 63.5GB** en contexto de 205k (~15GB de margen). Expertos en RAM, atención en VRAM.
- Pico VRAM: 15.5GB / 16.4GB (incluye el embedder de Ollama, 734MiB).
- Sin OOM ni caídas en las tres pasadas de 205k.

## Comparativa con el baseline (misma máquina, misma familia de modelo)

| Métrica | llama.cpp (docs/qwen-local-exploration.md) | Strata 0.1.94 | Δ |
| --- | --- | --- | --- |
| Decode <32k | 60–66 tok/s | **89.8 tok/s** | +36–50% |
| Decode ~200k | 20–22 tok/s | **65–75 tok/s** | ~3× |
| Prefill ~205k | 741–1160 tok/s (TTFT 177–259s) | **2349–2583 tok/s** (TTFT 32–79s) | ~2.5× |
| MTP especulativa | no funcional (sin draft GGUF) | nativa, aceptación 52–62% | — |
| Huella RAM | ~44GB (REAP50+PLE) | pico 48.7GB | +~5GB |
| Multi-modelo con TTL | sí (llama-swap) | no (un modelo por instancia) | — |

## Veredicto

**Strata es más rápido en este hardware, y con diferencia amplia**: ~1.4× en contexto corto, ~3× a 205k de profundidad, ~2.5× en prefill. La ventaja en profundidad se explica por (1) decodificación especulativa MTP nativa (el stack llama.cpp no la tenía), (2) kernels fusionados y solapamiento de expertos, (3) KV streaming. El requisito duro de 200k queda cubierto con holgura (ctx 262144, needle recall OK) y el modelo cabe en 61GB de RAM con ~15GB de margen.

## Matices

- La comparación no es 100% manzanas con manzanas: Strata usa su propio UD-Q4_K_XL (no el REAP50 podado); la diferencia de calidad no se midió (sanity 10/12).
- El baseline de llama.cpp se midió en otro día (docs/qwen-local-exploration.md); Strata se midió el 2026-12-25 con llama-swap parado.
- Strata no tiene multi-modelo on-demand con TTL: reemplazar llama-swap implica mantener un modelo residente (VRAM/RAM ocupadas mientras el servicio viva).
- El serving actual es un proceso `nohup`: no sobrevive reinicios. La unidad systemd de usuario queda pendiente de decisión (fase 2).
- 2/12 sanity fallidos por formato JSON estricto (I2, R4).

## Como servicio (propuesta, fase 2)

`strata serve --profile <run-config>.json` es un servidor foreground con manejo de SIGTERM/SIGHUP y `--ready-file` para systemd. Flujo propuesto: unidad systemd de usuario `strata-qwen4.service` envolviendo serve en 127.0.0.1:8082, `Restart=on-failure`, linger activo; después, cambio OpenSpec en llm-gateway para apuntar el gateway a la API OpenAI-compatible de Strata (`/v1`). llama-swap quedaría instalado pero deshabilitado (reversible).

## Artefactos

- `/tmp/opencode/strata-bench/standard-run1/` (suite standard-v1)
- `/tmp/opencode/strata-bench/bench200k_v3.log` (pasadas 205k)
- `/tmp/opencode/strata-bench/mem200k_v3.log` (sampler RAM/VRAM)
- `/data/strata/` (Terminal + engine + modelo, ~60GB)
- Scripts: `/tmp/opencode/bench200k_strata_v2.py`, `/tmp/opencode/bench200k_strata_v3.py`

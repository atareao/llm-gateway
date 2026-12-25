---
# PLAN — Strata vs llama.cpp: benchmark local Qwen4-35B-A3B (RTX 4060 Ti)

**Fecha:** 2026-12-25 · **Tipo:** exploración/benchmark (no feature del repo; sin issue GitHub) · **Predecesor:** `plans/PLAN-038-ARCHIVED.md` (ejecución local Qwen4 completada)

## Contexto

El stack actual (llama-swap + llama.cpp CUDA 13 + Qwen4-35B-A3B REAP50 UD-Q4_K_XL + tabla PLE 11GB) da 60–66 tok/s de decode en contexto corto y ~20–22 tok/s a ~200k de profundidad (`docs/qwen-local-exploration.md`). Strata (github.com/Niko1221/Strata, engine propio `q4_lite`) reporta >2× que llama.cpp con el mismo modelo: reporte de comunidad 2026-12-04 con 3×Tesla 32GB y el mismo GGUF UD-Q8_K_XL → 104.5 tok/s Strata vs 51 tok/s llama.cpp b12973 (aceptación MTP 33–51%). En GPUs de 16GB reporta 103–173 tok/s decode (RX 6900 XT ~104, RX 9070 XT 113 con UD-Q4_K_XL, dual-GPU 173). Hipótesis a verificar en el hardware de este usuario.

## Hardware y estado verificado (2026-12-25)

- GPU: RTX 4060 Ti 16GB (sm_89, ~288 GB/s). VRAM actualmente 13.8/16.4 GB usada → instancia llama-swap con modelo cargado; hay que liberarla antes de medir.
- CPU: Ryzen 7 7700X 8C/16T. RAM: 61GB DDR5, ~37GB disponibles.
- Disco: `/data` 215GB libres (modelos y estado Strata aquí); `/` 31GB libres (NO usar para modelos ni estado por defecto).
- Driver NVIDIA 620.73.04 (compatible CUDA 13; Strata soporta Pascal→Blackwell, sm_89 OK).
- Modelo existente: `/data/models/qwen4-35b/Qwen4-35B-A3B-16GB-REAP50-UD-Q4_K_XL.gguf` + `Qwen4-35B-A3B-ngram-table-IQ4_NL.gguf_file` (PLE).

## Objetivos

1. Instalar Strata Terminal en Linux sin sudo (install.sh del último release).
2. Servir Qwen4-35B-A3B bajo Strata: opción A) importar el GGUF REAP50 + PLE existentes (`strata models import --plan`); opción B) fallback: descargar pack estándar Unsloth Qwen4 + MTP sidecar a `/data`.
3. Medir con `strata bench run` (protocolo estándar, ≥3 runs, thinking off para comparabilidad): decode corto, 4K, 16K y sesión agente.
4. Medir contexto largo ≥200k (requisito duro del usuario): TTFT y decode profundo con KV streaming.
5. Comparar contra el baseline llama.cpp documentado y emitir veredicto explícito.
6. Entregar `docs/strata-vs-llamacpp.md` + actualizar `HANDOFF.md`.

## No-objetivos

- Cambios de código en llm-gateway (la integración gateway↔Strata sería un OpenSpec futuro, fuera de este plan).
- Contribuir el benchmark al repo de Strata (decisión aparte con el usuario).
- Modificar la config de producción de llama-swap más allá de parar/arrancar el servicio durante la medición.

## Tareas

- [x] T1 — Precheck de servicio: confirmar que llama-swap está ocioso o acuerdo del usuario, y pararlo/descargar el modelo (liberar ~13.8GB VRAM). Anotar RAM/VRAM libres. Fijar `--data-dir /data/strata` para el estado de Strata (evitar `/`) (hecho 2026-12-25: VRAM 13.8/16.4GB ocupada por llama-swap con cliente externo activo; el usuario decidió esperar su señal para pararlo; --data-dir /data/strata fijado; puerto Strata 8081 porque Ollama ocupa el 8080)
- [x] T2 — Instalación: `curl -fsSL https://github.com/Niko1221/Strata/releases/latest/download/install.sh -o install.sh && sh install.sh` (sin sudo); verificar `strata --version`. (hecho 2026-12-25: Strata Terminal 0.2.42 / build 0.1.94 instalado en /data/strata, sin sudo, checksum+firma OK)
- [x] T3 — Modelo: probar `strata models import /data/models/qwen4-35b --plan` con el REAP50 + PLE; si Strata lo marca incompatible, descargar pack Unsloth Qwen4-35B-A3B (UD-Q4_K_XL o UD-IQ3_XXS) + MTP sidecar a `/data/models/strata-qwen4/. (hecho 2026-12-25: el GGUF REAP50 NO es importable ('not a model size Strata knows'); fallback elegido: ruta GGUF UD-Q4_K_XL del motor qwen4exp, familia qwen4-35b-a3b, descarga 37.9GB = modelo 36.2GB + draft MTP 1.7GB, huella 39GB; niveles .strata Compact 38GB/Balanced 48GB/Ultra 51GB descartados por huella RAM)
- [x] T4 — Servicio: `strata launch --plan` → revisar plan (RAM de expertos + headroom; con ~37GB disponibles valorar IQ3_XXS si Q4_K_XL no cabe holgadamente) → servir en 127.0.0.1:8080 con contexto 262144, MTP on, KV streaming. (hecho 2026-12-25: tras parar llama-swap con señal del usuario, serving en 127.0.0.1:8082 — el 8081 lo ocupaba un contenedor podman; /health ok, max_context 262144, VRAM 15.4GB, expertos en RAM; humo: 72.3 tok/s con MTP 17/28 drafts aceptados)
- [x] T5 — Benchmark estándar: `strata bench run` (3 runs/test, thinking off) + pasada adicional thinking on; guardar `results.json` y logs en `/tmp/opencode/strata-bench/. (hecho 2026-12-25: suite standard-v1 completa, 21/21 requests, 0 fallos, 2min47s; medianas n=3 — corto: decode 89.8 tok/s (86.4-90.3), TTFT 0.29s; 4K: prompt 2515 tok/s, decode 85.3, TTFT 1.64s; 16K: prompt 2727 tok/s, decode 75.6, TTFT 6.03s; sanity 10/12 (fallos formato JSON estricto I2 y R4, tool calls 4/4); informe en /tmp/opencode/strata-bench/standard-run1/.vs llama.cpp baseline: decode +36-50%)
- [x] T6 — Contexto 200k: prompt ~200k tokens (enfoque de `bench200k` previo), medir TTFT, decode profundo y needle recall básico; comprobar pico de RAM y estabilidad sin OOM. (en curso 2026-12-25: script /tmp/opencode/bench200k_strata.py lanzado en background, log /tmp/opencode/strata-bench/bench200k.log; RAM disponible 19GB, vigilar OOM) (hecho 2026-12-25: pasadas con 204.833–204.865 prompt tokens (1.2M chars); prefill 2349–2583 tok/s (TTFT 31.7s con 131k cacheados / 79.3s fresco), decode a profundidad 65.4–75.0 tok/s (muestra sostenida 700 tok, MTP 340/547=62.2%), needle recall OK (ZULU-7741 al 50% del heno), pico RAM 48.7GB/63.5GB sin OOM; conversation cache verificado; logs /tmp/opencode/strata-bench/bench200k_v3.log y mem200k_v3.log)
- [x] T7 — Informe: `docs/strata-vs-llamacpp.md` (tabla comparativa tok/s cortos/4K/16K/200k, TTFT, RAM/VRAM pico, condiciones y limitaciones) + `HANDOFF.md` actualizado + archivar este plan. (hecho 2026-12-25: docs/strata-vs-llamacpp.md + HANDOFF.md actualizados vía subagente; veredicto: Strata gana en todos los criterios — corto +36–50%, 200k ~3×, prefill ~2.5×, cabe en RAM con ~15GB de margen)

## Baseline de comparación (llama.cpp, mismo hardware, `docs/qwen-local-exploration.md`)

| Métrica | llama.cpp actual |
| --- | --- |
| Decode <32k | 60–66 tok/s |
| Decode ~200k | 20–22 tok/s |
| Prefill ~205k | 741–1160 tok/s (TTFT 177–259 s) |
| MTP especulativa | no funcional (draft GGUF inexistente → crash) |

## Criterios de éxito

- Mediciones propias con protocolo documentado y condiciones controladas (llama-swap parado, thinking consistente, ≥3 runs, misma máquina y mismo día).
- Veredicto explícito sobre: (a) ¿Strata supera 60–66 tok/s en contexto corto? (b) ¿eleva el techo de 200k por encima de 22 tok/s? (c) ¿cabe holgadamente en 61GB de RAM?
- Cero cambios de código en llm-gateway; repo intacto salvo `docs/` y `HANDOFF.md`.

## Riesgos y mitigaciones

- REAP50 no importable → fallback a descarga estándar (presupuesto ~40–70GB en /data; 215GB libres OK).
- Estado de Strata por defecto en `$HOME` (/, 31GB) → usar `--data-dir /data/strata` desde T1.
- VRAM ocupada por llama-swap (13.8GB) → parar el servicio antes de T4; acordar ventana con el usuario si hay cliente externo activo.
- RAM justa para Q4_K_XL a 200k contexto → opción IQ3_XXS o `--ram-keep-gib` (precedente: reporte comunidad RX 7900 XTX con 32GB RAM).
- Descargas grandes y benchmarks largos → trabajo por fases con checkpoints en este plan; higiene de sesión (avisar al superar ~60 pasos).

## Delegación

- T1–T6: ejecución shell por el director de proyecto con salida acotada (logs en `/tmp/opencode`, resúmenes vía rg/head).
- T7: redacción de `docs/strata-vs-llamacpp.md` y `HANDOFF.md` vía subagente; el director no edita ficheros directamente.
---
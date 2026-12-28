# PolyStrata como backend local: evaluación y veredicto NO-GO

**Issue:** atareao/llm-gateway#128 · **Plan:** `plans/PLAN-044-ARCHIVED.md` · **Change OpenSpec:** `switch-local-backend-to-polystrata` (archivado con `--skip-specs`) · **Predecesor vigente:** [`docs/strata-local-stack.md`](strata-local-stack.md) · **Fecha:** 2026-12-28

## Qué es

Evaluación de **PolyStrata** (`simplexai-labs/PolyStrata`, MIT, `v0.2.20-poly.18`) como
sustituto del motor local **STRATA** (Strata Terminal 0.2.42 / build 0.1.94) para el
mismo modelo `qwen4-35b-a3b-ud-q4_k_xl` con ≥200k tokens de contexto.

> ## ⛔ Veredicto: **NO-GO** — no se conmuta.
>
> **Strata 0.1.94 sigue en servicio** (`strata-qwen4.service`, `127.0.0.1:8082`).
> PolyStrata quedó instalado como **artefacto de investigación, deshabilitado**:
> sus unidades de pruebas están paradas y no arrancan con el host.
>
> La razón es estructural, no de tuning: `strata-poly` **no compila el prefill
> layer-major** que hace rápido a Strata con pack+trunk40 (ver *Causa raíz*). El
> prefill pierde un **16–25 %** en los contextos que importan (4k y 16k) y solo se
> recupera la paridad a ~205k, donde el cuello de botella ya es PCIe.

## Precedente

Este documento es la continuación evaluativa de [`docs/strata-local-stack.md`](strata-local-stack.md),
que describe la pila **vigente** (STRATA en `:8082`, rutas `local-*` con fallback
OpenRouter). Aquí no hay cambios de config viva, ni de `gateway.yaml.example`, ni de
código Rust: el cambio se detuvo en la compuerta go/no-go del plan.

## Qué se evaluó

| | Strata 0.1.94 (baseline) | PolyStrata / `strata-poly` 0.1.66 |
|---|---|---|
| Repo / versión | Niko1221/Strata, Terminal 0.2.42 build 0.1.94 | simplexai-labs/PolyStrata (fork base Strata 0.2.20), engine propio `strata-poly` 0.1.66 |
| Modelo | `qwen4-35b-a3b-ud-q4_k_xl` (pack + trunk40) | mismo GGUF UD-Q4_K_XL, **GGUF directo por mmap** |
| Servido en | `:8082` (`strata serve --profile …`) | `:8083` y `:8084` (unidades de pruebas) |
| Contexto | 262144 | 262144 |
| Estado tras la evaluación | **active** (en servicio) | **inactive + disabled** (artefacto) |

## Ficheros implicados

| Fichero / ruta | Repo o sistema | Función |
|---|---|---|
| `docs/polystrata-local-stack.md` | `llm-gateway` | Este documento: evidencia, causa raíz y decisiones |
| `docs/strata-local-stack.md` | `llm-gateway` | Pila **vigente** (STRATA); no se sustituye |
| `plans/PLAN-044-ARCHIVED.md` | `llm-gateway` | Plan de la evaluación (#128) |
| `openspec/changes/archive/2026-12-28-switch-local-backend-to-polystrata/` | `llm-gateway` | Change OpenSpec archivado **sin fusionar deltas** (`--skip-specs`) |
| `/home/lorenzo/polystrata/` | host (NVMe) | Clone de PolyStrata, HEAD `fc3881b` (1 commit por detrás de `origin/main`) |
| `/home/lorenzo/polystrata-data/`, `…-data-iq4xs/` | host (NVMe) | Datos de las dos variantes probadas |
| `/home/lorenzo/strata-models-iq4xs/` | host (NVMe) | Pesos IQ4_XS (2 shards + mmproj) |
| `~/.config/systemd/user/polystrata-pruebas.service` | systemd de usuario | Pruebas Q4_K_XL en `:8083` — **disabled, inactive** |
| `~/.config/systemd/user/polystrata-iq4xs-pruebas.service` | systemd de usuario | Pruebas IQ4_XS en `:8084` — **disabled, inactive** |
| `*.bak-setup`, `*.bak-auto` | junto a las configs | Backups previos al tuning manual |
| `/tmp/opencode/polystrata-bench/` | host (temporal) | Harness y runs: `standard-run-final/`, `bench200k-run-final.log`, `micro/` |

## Cómo funciona `strata-poly` frente a Strata

Ambos son motores C++/CUDA sobre GGUF, pero la **geometría del prefill es distinta**:

- **Strata 0.1.94 (pack + trunk40):** el prefill es **layer-major** con super-chunks de
  32K (`engine/src/prefill/prefill.cpp`, env `STRATA_PREFILL_LAYER_MAJOR`). Procesa capa
  por capa sobre expertos calientes, lo que maximiza la reutilización de los expertos ya
  residentes en VRAM y minimiza el staging host→VRAM.
- **PolyStrata (`strata-poly`):** es **chunk-major**. Recorre el prompt por chunks y, en
  cada chunk, **re-lee los expertos fríos** desde RAM/NVMe. El diagnóstico por
  `/v1/trace` muestra `route_wait` ≈ **80 % del tiempo de prefill**, con staging
  host→VRAM a ~4 GB/s cuando el PCIe mide 13,3 GB/s: no es ancho de banda bruto, es
  patrón de acceso disperso.

El techo es la VRAM: 15,6 GiB útiles → ~**5919/10496** expertos residentes en Q4_K_XL
(~**7696** en IQ4_XS). Cuanto más grande el experto por cuantización, menos caben y más
relecturas hay.

### Por qué no se puede arreglar con un rebuild

`libstrata_prefill.a` (el layer-major) **sí existe** en el árbol de PolyStrata, pero solo
se enlaza en los targets `strata` y `strata-q36`; nunca en `strata-poly`
(`cmake/strata_poly.cmake:813-825`). Es una decisión del fork, no un fallo de build.
Además `ninja -C terminal/build-poly` responde `no work to do` y el binario prebuilt es
byte-idéntico (`md5 88bc6eb7dcab02abd661bf4c6a1dcab5`): no hay nada que recompilar para
cambiar el comportamiento.

## Resultados — suite `standard-v1` (manzanas con manzanas)

Protocolo idéntico al de [`docs/strata-vs-llamacpp.md`](strata-vs-llamacpp.md):
`strata bench run --suite standard-v1`. Baseline del 2026-12-25; PolyStrata medido el
2026-12-28 en la misma máquina (Ryzen 7 7700X, 61 GB DDR5, RTX 4060 Ti 16 GB, driver
620.73.04, CUDA 13.5, Arch Linux).

| Caso | Strata 0.1.94 (baseline) | PolyStrata Q4_K_XL (config final) | Δ |
|---|---:|---:|---:|
| short decode | 89,8 tok/s (TTFT 0,29 s) | 99,2 tok/s (TTFT 0,35 s) | ✅ +10 % |
| 4k prompt | 2515 tok/s (TTFT 1,64 s) | 1896,9 tok/s (TTFT 2,15 s) | ❌ −25 % |
| 4k decode | 85,3 tok/s | 93,7 tok/s | ✅ +10 % |
| 16k prompt | 2727 tok/s (TTFT 6,03 s) | 2280,8 tok/s (TTFT 7,19 s) | ❌ −16 % |
| 16k decode | 75,6 tok/s | 95,6 tok/s | ✅ +26 % |
| ~205k prompt | 2349–2583 tok/s (TTFT 32–79 s) | 2636–2662 tok/s (TTFT 77–78 s) | ≈ paridad |
| ~205k decode | 65–75 tok/s | 75–104 tok/s | ✅ mejor |
| needle 205k | ZULU-7741 ✅ | ZULU-7741 ✅ | igual |
| sanity standard-v1 | 10/12 | 8/12 (run previo 11/12) | ≈ ruido |

**Lectura:** el decode mejora de forma consistente (+10 a +26 %), pero **el prefill —que
es lo que domina el TTFT en los contextos de trabajo reales— empeora un 16–25 %**. A
~205k la diferencia se diluye porque ambos motores acaban limitados por el staging PCIe.

El sanity 8/12 frente a 10/12 del baseline **no es una regresión medible**: con sampling
`temp=1.0` y `xhigh` un run previo dio 11/12; la variabilidad entre runs supera la
diferencia (fallos de formato JSON estricto, mismo patrón que en el baseline).

### Micro-bench (harness de tuning)

Barrido manual de knobs sobre los casos calientes:

| Config | 4k prompt | 16k prompt | Decode |
|---|---:|---:|---:|
| Mejor Q4_K_XL | 2115 tok/s | 2345 tok/s | — |
| Mejor IQ4_XS | 2060 tok/s | 2525 tok/s | 86 / 116 tok/s |
| **Strata 0.1.94** | **2515 tok/s** | **2727 tok/s** | — |

Ninguna variante de PolyStrata alcanza a Strata en prefill ni con la mejor cuantización.

## Causa raíz

No es un bug ni una mala configuración: **`strata-poly` es otro motor**. El fork eligió
GGUF directo y chunk-major a cambio de soportar cualquier GGUF sin repack, y ese cambio de
geometría cuesta exactamente la velocidad que Strata 0.1.94 consigue con pack+trunk40 y
prefill layer-major.

Evidencia convergente:

1. `engine/src/prefill/prefill.cpp` (layer-major, super-chunks 32K) se compila en
   `libstrata_prefill.a` pero **no se enlaza** en `strata-poly` (`cmake/strata_poly.cmake:813-825`).
2. `/v1/trace`: `route_wait` ≈ 80 % del prefill; staging host→VRAM ~4 GB/s frente a los
   13,3 GB/s que mide el PCIe.
3. Techo de residentes: 15,6 GiB VRAM → ~5919/10496 expertos (Q4_K_XL) o ~7696 (IQ4_XS).
4. El tuning solo movió el prefill con **un** knob (`--prefill-cache-bias`, +27 % en 4k
   Q4_K_XL); el resto fue neutro o empeoró. Muchos env documentados en el fork
   (`STRATA_PF_*`, `STRATA_IO_PF_*`, `STRATA_PREFILL_*`) **no existen** en
   `strata-poly` 0.1.66.

## Configs finales de las unidades de pruebas

Ambas quedaron **deshabilitadas y paradas**. Se documentan por si se retoma el tema.

### Q4_K_XL — `polystrata-pruebas.service` (`:8083`)

```text
--model /home/lorenzo/strata-models/Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf
--max-context 262144
--expert-profile …/packs/qwen4-ud-q4_k_xl/expert-profile.txt
--conversation-cache-mib 2048
--stage-ring 1 --stage-next 1 --stage-mib 512 --stage-read-mib 4096
--kv q4_0
--prefill-cache-bias 2 --prefill-cache-bias-max 8192
```

Env: `STRATA_PF_FUSED=1`, `STRATA_PF_FUSED_NT=256` (más el hardening habitual:
`LimitMEMLOCK=infinity`, `STRATA_WATCHDOG_S=180`, `STRATA_WATCHDOG_IO_S=900`).

### IQ4_XS — `polystrata-iq4xs-pruebas.service` (`:8084`)

```text
--stage-ring 1 --stage-mib 256 --kv q4_0
--prefill-cache-bias 4 --prefill-cache-bias-max 8192
```

Sin `--prompt-batch`: con él todos los casos empeoran.

### Knobs evaluados

| Knob | Efecto sobre el prefill |
|---|---|
| `--prefill-cache-bias` + `--prefill-cache-bias-max 8192` | ✅ **único** que movió algo (+27 % en 4k Q4_K_XL) |
| `--kv-resident`, `--basinkv` | ❌ empeoran |
| `--kv-block-cache`, `--prefill-prefetch`, `--prompt-batch` | ≈ neutros o peores |
| `STRATA_PF_*`, `STRATA_IO_PF_*`, `STRATA_PREFILL_*` (docs del fork) | ⚠️ no existen en 0.1.66 |

## Cómo relanzar las unidades de pruebas

> ⚠️ Ocupan la VRAM y ~50 GB de RAM: **no lanzarlas con Strata cargado** si se necesita
> rendimiento representativo, ni a la vez las dos.

```bash
# Q4_K_XL en :8083
systemctl --user start polystrata-pruebas.service
curl -s http://127.0.0.1:8083/health
strata bench run --url http://127.0.0.1:8083 --suite standard-v1 \
  --out /tmp/opencode/polystrata-bench/standard-run-$(date +%s)

# IQ4_XS en :8084
systemctl --user start polystrata-iq4xs-pruebas.service
curl -s http://127.0.0.1:8084/health
```

Al terminar, parar (`systemctl --user stop …`) para liberar VRAM a Strata. Las unidades
no están habilitadas, así que no arrancan solas tras un reinicio.

## Seguridad del host (tarea 2.0)

Los shards Q4_K_XL y el proyector de visión se movieron a NVMe
(`/home/lorenzo/strata-models/`) con **symlinks** en `/data/strata/models/qwen4-35b-a3b/`,
para que `strata-poly` los lea por mmap sin descargar ~38 GB. Verificado tras el
movimiento: `strata-qwen4.service` sigue levantado y sirviendo (no fue necesario
reiniciarlo).

## Estado final del host

| Servicio | Estado |
|---|---|
| `strata-qwen4.service` (`:8082`) | **active** — `/health` OK y petición real por `:4010` a `local-writer` → `finish_reason: stop` |
| `llm-gateway.service` (`:4010`) | **active** — config viva sin cambios |
| `polystrata-pruebas.service` (`:8083`) | inactive, disabled |
| `polystrata-iq4xs-pruebas.service` (`:8084`) | inactive, disabled |

`gateway.yaml.example`, `tests/` y el código Rust del gateway **no se tocaron**.

## Decisiones

- **NO-GO: no se conmuta.** Strata 0.1.94 sigue siendo el backend local. La compuerta
  go/no-go pedía prefill ≥ baseline ±5 %; se pierde 16–25 % en 4k y 16k.
- **Conservar la instalación de PolyStrata deshabilitada** (`/home/lorenzo/polystrata*`)
  como artefacto de investigación: permite repetir el benchmark si el fork cambia la
  geometría del prefill, sin volver a descargar ~38 GB. No se borra.
- **No se fusionan los deltas de spec** en `openspec/specs/`: el change se archivó con
  `--skip-specs` porque la decisión es negativa y las specs vigentes (`gateway`,
  `local-inference/strata`) describen la situación real.
- **PieStrata NO-GO** por la misma causa raíz: comparte la ausencia de prefill layer-major.
- **IQ4_XS no se adopta.** Mejora el decode y cabe mejor en VRAM, pero exige cambiar la
  cuantización del modelo en servicio; solo tiene sentido si se acepta ese cambio de
  calidad (y aun así el prefill sigue por detrás).

## Follow-ups

- **FR upstream** a PolyStrata/Strata: enlazar `libstrata_prefill.a` (prefill layer-major)
  en el target `strata-poly`, o exponer un modo pack+trunk para GGUF directos. Es la
  única vía con recorrido para cerrar la brecha de prefill.
- **IQ4_XS** como opción futura si se acepta el cambio de quant y PolyStrata arregla el
  prefill (decode 86/116 tok/s y más expertos residentes son atractivos).
- **#129** (acotar concurrencia de Strata: 1 slot + cola, verificar backpressure) sigue
  **abierto y pendiente**: es el siguiente tema real de la pila local.
- **#115** (`docs: concurrencia de qwen4 y backpressure local→cloud`) queda **obsoleto**:
  describe la fase llama-swap; su contenido útil vive en `docs/qwen4-concurrency.md` y en
  #129.
- Reevaluar PolyStrata **solo** si upstream cambia la geometría del prefill; el harness de
  `/tmp/opencode/polystrata-bench/` es temporal, si se retoma conviene versionarlo.

## Evidencia

| Artefacto | Ruta |
|---|---|
| Suite standard-v1 final (PolyStrata Q4_K_XL) | `/tmp/opencode/polystrata-bench/standard-run-final/` (`results.json`, `README.md`, `config.json`, `outputs.jsonl`) |
| Log de la pasada 205k final | `/tmp/opencode/polystrata-bench/bench200k-run-final.log` |
| Runs intermedios del tuning (run1…run6) | `/tmp/opencode/polystrata-bench/standard-run{1..6}/` + `.log` |
| Harness de micro-bench y scripts de arranque | `/tmp/opencode/polystrata-bench/micro/` (`bench.py`, `bench3.py`, `run_8083.sh`, `run_8084.sh`, `out-trace1.txt`) |
| Baseline Strata 0.1.94 | [`docs/strata-vs-llamacpp.md`](strata-vs-llamacpp.md) (informe `/tmp/opencode/strata-bench/standard-run1/`) |

> ⚠️ Las rutas de evidencia son **temporales** (`/tmp/opencode`): si se quiere conservar
> el benchmark, copiar `standard-run-final/` y `bench200k-run-final.log` a un almacén
> permanente antes de limpiar.
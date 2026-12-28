# PolyStrata como backend local: evaluación y veredicto NO-GO

**Issue:** atareao/llm-gateway#128 · **Plan:** `plans/PLAN-044-ARCHIVED.md` · **Change OpenSpec:** `switch-local-backend-to-polystrata` (archivado con `--skip-specs`) · **Predecesor vigente:** [`docs/strata-local-stack.md`](strata-local-stack.md) · **Fecha:** 2026-12-28

> ## 🧹 Estado: evaluación CERRADA — NO-GO y desmontada (2026-12-28)
>
> - **Veredicto NO-GO** (no se conmuta). Las cifras, configs y causa raíz de este
>   documento se conservan como **referencia histórica**: son la documentación de valor
>   para decidir si se reintenta en el futuro.
> - **Todo el despliegue de prueba fue desmontado el 2026-12-28** y el host quedó como
>   antes de la evaluación:
>   - Borrados: `/home/lorenzo/polystrata/`, `/home/lorenzo/polystrata-data/`,
>     `…-data-iq4xs/`, `/home/lorenzo/strata-models-iq4xs/` (31 GB de pesos IQ4_XS), las
>     unidades `polystrata-pruebas.service` (:8083) y `polystrata-iq4xs-pruebas.service`
>     (:8084) con sus backups `.bak-setup`, y toda la evidencia temporal
>     (`/tmp/opencode/polystrata-bench/`, logs y notas sueltas, `/data/bench/`).
>   - Devueltos a su sitio: los modelos Q4_K_XL/mmproj/trunk40 que la tarea 2.0 había
>     movido a NVMe se **restauraron como ficheros reales** en
>     `/data/strata/models/qwen4-35b-a3b/` (se eliminaron los symlinks y el directorio
>     `/home/lorenzo/strata-models/`). Tamaños verificados tras la devolución.
> - **No estaba implicado** (nunca se tocó): Strata 0.1.94 en servicio
>   (`strata-qwen4.service`, `:8082`), `llm-gateway.service`, `~/.local/bin/strata`,
>   `/data/strata` (salvo los modelos ya devueltos), `llama-embed` y la config viva
>   `gateway.yaml`.
> - Para repetir la evaluación, ver [*Cómo reproducir la evaluación*](#cómo-reproducir-la-evaluación).

## Qué es

Evaluación de **PolyStrata** (`simplexai-labs/PolyStrata`, MIT, `v0.2.20-poly.18`) como
sustituto del motor local **STRATA** (Strata Terminal 0.2.42 / build 0.1.94) para el
mismo modelo `qwen4-35b-a3b-ud-q4_k_xl` con ≥200k tokens de contexto.

> ## ⛔ Veredicto: **NO-GO** — no se conmuta.
>
> **Strata 0.1.94 sigue en servicio** (`strata-qwen4.service`, `127.0.0.1:8082`).
> El despliegue de prueba de PolyStrata quedó **desmontado** el 2026-12-28 (ver bloque
> *Estado* arriba): no queda ni clone, ni datos, ni unidades en el host.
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
| Servido en | `:8082` (`strata serve --profile …`) | `:8083` y `:8084` (unidades de pruebas, ya eliminadas) |
| Contexto | 262144 | 262144 |
| Estado tras la evaluación | **active** (en servicio) | **desmontado** (2026-12-28): borrados clone, datos y unidades |

## Ficheros implicados

> ⚠️ Las rutas del host marcadas como *eliminada* existieron durante la evaluación y se
> borraron en el desmontaje del 2026-12-28; se documentan para poder reproducirla.

| Fichero / ruta | Repo o sistema | Función |
|---|---|---|
| `docs/polystrata-local-stack.md` | `llm-gateway` | Este documento: evidencia, causa raíz y decisiones |
| `docs/strata-local-stack.md` | `llm-gateway` | Pila **vigente** (STRATA); no se sustituye |
| `plans/PLAN-044-ARCHIVED.md` | `llm-gateway` | Plan de la evaluación (#128) |
| `openspec/changes/archive/2026-12-28-switch-local-backend-to-polystrata/` | `llm-gateway` | Change OpenSpec archivado **sin fusionar deltas** (`--skip-specs`) |
| `/home/lorenzo/polystrata/` *(eliminada)* | host (NVMe) | Clone de PolyStrata, HEAD `fc3881b` (1 commit por detrás de `origin/main`) |
| `/home/lorenzo/polystrata-data/`, `…-data-iq4xs/` *(eliminados)* | host (NVMe) | Datos de las dos variantes probadas |
| `/home/lorenzo/strata-models-iq4xs/` *(eliminado)* | host (NVMe) | Pesos IQ4_XS (2 shards + mmproj, 31 GB) |
| `~/.config/systemd/user/polystrata-pruebas.service` *(eliminada)* | systemd de usuario | Pruebas Q4_K_XL en `:8083` (+ backup `.bak-setup`) |
| `~/.config/systemd/user/polystrata-iq4xs-pruebas.service` *(eliminada)* | systemd de usuario | Pruebas IQ4_XS en `:8084` (+ backup `.bak-setup`) |
| `/tmp/opencode/polystrata-bench/` *(eliminado)* | host (temporal) | Harness y runs: `standard-run-final/`, `bench200k-run-final.log`, `micro/` |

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

Las unidades **ya no existen** (borradas en el desmontaje del 2026-12-28). Las configs se
documentan por si se retoma el tema (ver *Cómo reproducir la evaluación*).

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

## Cómo reproducir la evaluación

El despliegue de prueba se desmontó el 2026-12-28, así que **rehacerlo requiere
reinstalar todo**. Lista concreta de lo que habría que volver a montar:

1. **Repo:** clonar `simplexai-labs/PolyStrata` (fork base Strata 0.2.20). Se probó en el
   commit `fc3881b`; usar el binario prebuilt del engine `strata-poly` 0.1.66
   (`md5 88bc6eb7dcab02abd661bf4c6a1dcab5`) o compilarlo desde ese commit.
2. **Directorios:** clone en `/home/lorenzo/polystrata/` (NVMe) y datos de prueba en
   `/home/lorenzo/polystrata-data/` (+ `…-data-iq4xs/` si se prueba IQ4_XS). Los pesos
   conviene servirlos por mmap desde NVMe: hoy viven como ficheros reales en
   `/data/strata/models/qwen4-35b-a3b/`.
3. **Unidades de prueba** (systemd de usuario, nunca habilitadas): `polystrata-pruebas.service`
   con Q4_K_XL en `:8083` y `polystrata-iq4xs-pruebas.service` con IQ4_XS en `:8084`, con
   las configs documentadas arriba.
4. **Suite:** `strata bench run --suite standard-v1` (binario `terminal/bin/strata`) contra
   cada puerto, más el needle a ~205k.
5. **Knobs ganadores** (de la tabla anterior): `--prefill-cache-bias 2` (Q4_K_XL) o
   `4` (IQ4_XS) + `--prefill-cache-bias-max 8192`; resto de knobs neutros o peores.

> ⚠️ Ocupan la VRAM y ~50 GB de RAM: **no lanzarlas con Strata cargado** si se necesita
> rendimiento representativo, ni a la vez las dos. Parar al terminar para liberar VRAM.

Antes de repetir la evaluación, comprobar si el follow-up de la **FR upstream** (enlazar
`libstrata_prefill.a`, prefill layer-major, en `strata-poly`) se resolvió: es la única vía
con recorrido para cerrar la brecha de prefill y cambiaría el veredicto.

## Seguridad del host (tarea 2.0)

Durante la evaluación, los shards Q4_K_XL y el proyector de visión se movieron temporalmente
a NVMe (`/home/lorenzo/strata-models/`) con **symlinks** en `/data/strata/models/qwen4-35b-a3b/`,
para que `strata-poly` los leyera por mmap sin descargar ~38 GB. **En el desmontaje se
revirtió**: los ficheros se devolvieron (rsync, tamaños verificados) a
`/data/strata/models/qwen4-35b-a3b/` como ficheros reales, se eliminaron los symlinks y el
directorio NVMe. `strata-qwen4.service` nunca dejó de servir.

## Estado final del host (tras el desmontaje)

| Servicio | Estado |
|---|---|
| `strata-qwen4.service` (`:8082`) | **active** — `/health` OK y petición real por `:4010` a `local-writer` → `finish_reason: stop` |
| `llm-gateway.service` (`:4010`) | **active** — config viva sin cambios |

No queda ninguna unidad de PolyStrata en el host. `gateway.yaml.example`, `tests/` y el
código Rust del gateway **no se tocaron**.

## Decisiones

- **NO-GO: no se conmuta.** Strata 0.1.94 sigue siendo el backend local. La compuerta
  go/no-go pedía prefill ≥ baseline ±5 %; se pierde 16–25 % en 4k y 16k.
- **Desmontar la instalación de prueba** (decisión posterior, 2026-12-28): se borraron
  clone, datos, pesos IQ4_XS y unidades, y se devolvieron los modelos a
  `/data/strata/models/qwen4-35b-a3b/`. Queda como antes; la documentación de este doc
  basta para reproducir la evaluación si el fork cambia la geometría del prefill.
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
- Reevaluar PolyStrata **solo** si upstream cambia la geometría del prefill (ver *Cómo
  reproducir la evaluación*). El harness del benchmark no se conservó: si se retoma,
  conviene versionarlo en el repo desde el principio.

## Evidencia

La evidencia bruta (suite `standard-v1` final, log de la pasada 205k, runs intermedios del
tuning y harness de micro-bench) vivió en `/tmp/opencode/polystrata-bench/` y se copió a
`/data/bench/polystrata-2026-12-28/`. **Ambas se eliminaron en el desmontaje del
2026-12-28**; las tablas de resultados de este documento son la referencia conservada.

| Artefacto | Estado |
|---|---|
| Suite standard-v1 final (PolyStrata Q4_K_XL) | eliminada en el desmontaje; resultados volcados a las tablas de arriba |
| Log de la pasada 205k final | eliminado en el desmontaje |
| Runs intermedios del tuning (run1…run6) | eliminados en el desmontaje |
| Harness de micro-bench y scripts de arranque | eliminados en el desmontaje; si se retoma, versionarlos |
| Baseline Strata 0.1.94 | [`docs/strata-vs-llamacpp.md`](strata-vs-llamacpp.md) (informe `/tmp/opencode/strata-bench/standard-run1/`, temporal) |

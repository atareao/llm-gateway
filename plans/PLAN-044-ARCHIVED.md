# PLAN-044 — Migrar el backend local de Strata a PolyStrata (Qwen4 en strata-poly)

- **Issue:** atareao/llm-gateway#128
- **Rama:** `feature/switch-local-backend-to-polystrata` (desde `development`)
- **Change OpenSpec:** `openspec/changes/archive/2026-12-28-switch-local-backend-to-polystrata/`
- **Fecha:** 2026-12-28
- **Estado:** **CERRADO — NO-GO** (cierre 2026-12-28). Se evaluó y **no se conmuta**: `strata-poly` 0.1.66 pierde 16–25 % de prefill frente a Strata 0.1.94 por no enlazar el prefill layer-major. Strata 0.1.94 sigue en servicio; PolyStrata queda instalado deshabilitado como artefacto de investigación. Evidencia: [`docs/polystrata-local-stack.md`](../docs/polystrata-local-stack.md).

## Objetivo

Evaluar y, si procede, sustituir el motor local **STRATA** (Strata Terminal 0.2.42 / build 0.1.94, `strata-qwen4.service`, `:8082`) por **PolyStrata** (`simplexai-labs/PolyStrata`, engine `strata-poly`, familia `qwen4`), sirviendo el mismo modelo `qwen4-35b-a3b-ud-q4_k_xl` con ≥200k tokens de contexto, sin romper el gateway ni perder el hardening del PLE.

## Contexto verificado (2026-12-28)

- Pila actual: `strata 0.2.42 (build 0.1.94)` en `/data/strata/terminal/current -> 0.1.94`; unidad `strata-qwen4.service` (`ExecStart=/data/strata/terminal/0.1.94/bin/strata serve --profile /home/lorenzo/.local/state/strata/launch/ud-q4_k_xl-256k.json --host 127.0.0.1 --port 8082`), `LimitMEMLOCK=infinity`, `STRATA_WATCHDOG_S=180`, `STRATA_WATCHDOG_IO_S=900`; perfil con `STRATA_PLE_AUTO_RAM=1`, `--conversation-cache-mib 2048`; shards en NVMe vía symlinks (`/home/lorenzo/strata-models/`); spill en `~/.local/state/strata/spill`. Nota: `/data` está en SSD SATA CT2000BX500 (contexto de escritura), `/home` está en NVMe Samsung 980 PRO (135 GB libres), por lo que el código y datos de PolyStrata irán en `/home/lorenzo/polystrata` y `/home/lorenzo/polystrata-data` para aprovechar la velocidad NVMe.
- PolyStrata: `v0.2.20-poly.18` (publicada 2026-12-24), MIT, ~3.2k estrellas, construida sobre Strata (Niko1221). Qwen4-35B-A3B soportado en engine propio `strata-poly` (`--family qwen4`): mismos GGUF Unsloth Dynamic (`UD-Q4_K_XL` = 36,2 GB + shard PLE 11,52 GB) leídos por mmap, MTP embebido por defecto, DFlash2 opcional, `--draft-vocab-file`/`--draft-head-q4`, `--basinkv` (256K con poca VRAM), `--vram-pool`, `--ram-experts-mib`, `--lock-experts`, `parallel`/`--batch`, thinking levels, tool calling, vision, API OpenAI + Anthropic (`/v1/messages`) + `/v1/responses`, `setup.sh`, `--update`, `benchmark`, `--calibrate`.
- Ficheros reutilizables sin descargar (~38 GB):
  - shard 1: `/data/strata/models/qwen4-35b-a3b/Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf` (24,7 GB, fichero real);
  - shard 2 (PLE): `/home/lorenzo/strata-models/Qwen4-35B-A3B-UD-Q4_K_XL-00002-of-00002.gguf` (11,5 GB, real; symlink desde `/data/strata/models/qwen4-35b-a3b/`);
  - proyector visión: `/data/strata/models/qwen4-35b-a3b/mmproj-BF16.gguf` (902,8 MB).
- Puertos: 8080 llama-embed/Ollama, 8081 contenedor podman, 8082 Strata actual, **8083 libre** para pruebas en paralelo.

## Alcance

- Instalación **en paralelo** de PolyStrata (sin tocar `/data/strata`, `strata-qwen4.service` ni `~/.local/bin/strata`), reutilizando los GGUF existentes con `--gguf-dir`.
- Re-verificación del hardening del PLE (`state D`, memlock, watchdog, cache/spill) sobre `strata-poly`.
- Benchmark reproducible con el protocolo de `docs/strata-vs-llamacpp.md` y criterio go/no-go antes de conmutar.
- Si procede: conmutar servicio y config viva, actualizar `gateway.yaml.example`, tests y docs.

## No-goals

- No renombrar las rutas `local-*` del gateway (consumidores dependen de ellas).
- No modificar código Rust del gateway salvo que cambie el id del modelo servido o el endpoint.
- No desinstalar Strata 0.1.94 (queda parado como rollback).
- No versionar `~/.config/opencode/gateway.yaml`.

## Tareas (TDD: RED → GREEN → REFACTOR)

### 0. Preparación
- [x] 0.1 Issue #128 creado y asignado a @atareao.
- [x] 0.2 Rama `feature/switch-local-backend-to-polystrata` desde `development`.
- [x] 0.3 `plans/PLAN-044.md` y propuesta OpenSpec `openspec/changes/switch-local-backend-to-polystrata/` creados.
- [x] 0.4 Aprobación explícita del usuario de la propuesta OpenSpec (GATE: no instalar ni tocar config hasta entonces). ("adelante", decisiones confirmadas 2026-12-28).
- [x] 1.0 Mover shard 1 y `mmproj-BF16.gguf` a `/home/lorenzo/strata-models/` (NVMe) con symlinks en `/data/strata/models/qwen4-35b-a3b/` para que el instalador de PolyStrata los lea por mmap sin descargar ~38 GB. Verificar que `strata-qwen4.service` sigue operativo tras el movimiento (comprobar `ls -l` de symlinks y que los ficheros existen; sin reiniciarlo si no hace falta).

### 1. Instalación en paralelo
- [x] 1.1 Clonar PolyStrata en `/home/lorenzo/polystrata` (`git clone https://github.com/simplexai-labs/PolyStrata`). Verificación: existe `setup.sh`.
- [x] 1.2 Ejecutar `./setup.sh --family qwen4 --model UD-Q4_K_XL --yes --no-start --data-dir /home/lorenzo/polystrata-data --port 8083 --gguf-dir /home/lorenzo/strata-models` (ajustar flags si el `--help` difiere; anotar la línea real). Verificación: genera `terminal/strata-qwen4.json`, `terminal/run-qwen4.sh` y el engine `strata-poly` sin descargar los 38 GB.
- [x] 1.3 Verificar que `/data/strata`, `~/.local/bin/strata`, `strata-qwen4.service` y `~/.config/systemd/user/` no han cambiado. (Hecho: symlinks creados y `strata-qwen4.service` inactivo/operativo; solo `ls -l` de riguro).
- [x] 1.4 Revisar `terminal/strata-qwen4.json` y `run-qwen4.sh`: ruta de modelos (shards y PLE), puerto 8083, contexto, KV, MTP, visión. (Hecho: decisiones 2026-12-28 confirmadas, aprobación usuario "adelante").

### 2. Hardening `strata-poly`
- [x] 2.1 Inventariar equivalentes en `strata-poly` de: PLE en RAM/disco (`STRATA_PLE_AUTO_RAM`, `--ple-direct`, mmap), memlock, watchdog (`STRATA_WATCHDOG_*`), cache/spill de conversaciones, `--ram-experts-mib`/`--lock-experts`. Anotar qué existe, qué cambia y qué desaparece.
- [x] 2.2 Configurar arranque de pruebas en `:8083` con PLE fuera del SSD SATA (RAM o NVMe), memlock ilimitado y watchdog holgado.
- [x] 2.3 Arrancar y verificar: `curl -s http://127.0.0.1:8083/health`, `GET /v1/models` (id del modelo y `context_length`/`max_context` 262144), ausencia de hilos en `state D` y de esperas de I/O en el log (`dmesg`/`journalctl --user -u polystrata-pruebas`). Verificación: READY y respuesta válida a una petición de humo.

### 3. Benchmark comparativo (go/no-go)
- [x] 3.1 Suite estándar n=3 (corto ~80 tok, 4K, 16K) con Strata actual parado o en turno separado; anotar fecha, condiciones y pico VRAM/RAM.
- [x] 3.2 Pasada ~205k prompt tokens con needle recall (código oculto al 50%) y decode sostenido (700 tok); verificar TTFT y recall.
- [x] 3.3 Pico RAM/VRAM durante las pasadas; sin OOM ni caídas.
- [x] 3.4 Sanity: tool calls y formato JSON estricto (mismos casos que la suite upstream).
- [x] 3.5 Veredicto: GO si decode/prefill ≥ Strata 0.1.94 (margen de ruido ±5 %), 205k OK, sin state D, RAM pico ≤ ~50 GB y tool calls no peores. Si NO-GO: documentar y cerrar issue sin conmutar. → **NO-GO**: prefill −25 % (4k) / −16 % (16k); decode +10…+26 %; needle 205k OK; sin state D. Documentado en `docs/polystrata-local-stack.md`.

### 4. Contratos y config (RED → GREEN) — solo si GO
> **NO-GO: sección no ejecutada.** No cambian ni el `model` ni el `base_url`; Strata 0.1.94
> sigue en `http://127.0.0.1:8082/v1`. Sin cambios de código Rust, tests ni config viva.
- [~] 4.1 RED: actualizar `tests/strata_route.rs` (o nuevo `tests/polystrata_route.rs`, decisión del usuario) para el modelo/URL finales y el nombre de la unidad si aplica. Ejecutar `cargo test` → ROJO. — **NO-GO: no ejecutado**.
- [~] 4.2 GREEN: `gateway.yaml.example` con `base_url` y `model` finales (solo si cambian); `cargo test`, `cargo check`, `cargo clippy -- -D warnings`, `cargo fmt --check` verdes. — **NO-GO: no ejecutado**.
- [~] 4.3 Config viva: backup `~/.config/opencode/gateway.yaml.bak-20261228` y aplicar el cambio mínimo. — **NO-GO: no ejecutado**.

### 5. Conmutación del servicio — solo si GO
> **NO-GO: sección no ejecutada.** `strata-qwen4.service` sigue **active** en `:8082`. Las
> unidades de PolyStrata (`polystrata-pruebas.service` :8083, `polystrata-iq4xs-pruebas.service`
> :8084) quedaron **disabled e inactive**: artefacto de investigación, no conmutación.
- [~] 5.1 Crear `~/.config/systemd/user/polystrata-qwen4.service` en `:8082` con las rutas de datos de `/data/polystrata-data` (mantener `strata-qwen4.service` deshabilitado, no borrado). — **NO-GO: no ejecutado**.
- [~] 5.2 Parar `strata-qwen4.service`, habilitar/arrancar `polystrata-qwen4.service`; verificar `/health` y `/v1/models`. — **NO-GO: no ejecutado**.
- [~] 5.3 Reiniciar `llm-gateway.service` y E2E real por `:4010` a `local-writer` y `local-qwen4` (cabecera `x-gateway-backend`, `finish_reason: stop`). — **NO-GO: no ejecutado**.
- [~] 5.4 Failover: parar PolyStrata y confirmar respuesta desde OpenRouter; relanzar y esperar health. — **NO-GO: no ejecutado**.

### 6. Refactor y documentación
> Sin refactor de código: no hubo cambios Rust ni de config (ver secciones 4 y 5).
- [x] 6.1 `cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.
- [x] 6.2 `docs/polystrata-local-stack.md` creado (evidencia, causa raíz, configs, decisiones, follow-ups). `docs/strata-local-stack.md` **no** se marca como sustituido: sigue siendo la pila vigente. Sin punteros en los demás docs (un NO-GO no induce a error).
- [x] 6.3 `HANDOFF.md` actualizado (estado, rollback, siguiente tema abierto).

### 7. Cierre
- [x] 7.1 `openspec archive switch-local-backend-to-polystrata --skip-specs -y` — **los deltas NO se fusionan** en `openspec/specs/`: la decisión es NO-GO y las specs vigentes describen la situación real.
- [x] 7.2 PR a `development` con `gh pr create` (conventional commit + gitmoji).
- [x] 7.3 Renombrar `plans/PLAN-044.md` → `plans/PLAN-044-ARCHIVED.md`.

## Criterios de aceptación

- PolyStrata sirve `qwen4-35b-a3b-ud-q4_k_xl` con ≥262144 de contexto y needle recall a ~205k.
- Sin `state D` ni esperas de I/O por PLE en el log.
- Benchmark no peor que Strata 0.1.94 (mismo protocolo).
- Gateway: `local-*` sin cambios de nombre; failsafe OpenRouter verificado.
- Tests, fmt y clippy verdes; docs y HANDOFF actualizados.

## Riesgos y rollback

- **PLE state D** (ya estabilizado en 0.1.94): instalación en paralelo y verificación antes de conmutar.
- **Descarga duplicada de ~38 GB**: mitigar con `--gguf-dir` (shards 1 y 2 + mmproj ya presentes).
- **Cambio de id del modelo**: cubierto por tests del gateway si ocurre.
- **Fork de terceros**: Strata upstream queda instalado como rollback (`strata-qwen4.service` deshabilitado).
- **Rollback completo:** `systemctl --user disable --now polystrata-qwen4.service && systemctl --user enable --now strata-qwen4.service`, restaurar backup de `gateway.yaml`, reiniciar `llm-gateway`.

## Decisiones confirmadas (2026-12-28)

1. Rutas NVMe: código PolyStrata en `/home/lorenzo/polystrata`, datos en `/home/lorenzo/polystrata-data` (Samsung 980 PRO, 135 GB libres); `/data` (SATA CT2000BX500) solo para Strata 0.1.94 rollback.
2. Unidad final: `polystrata.service` (systemd user); durante pruebas en `:8083` se usará `polystrata-pruebas.service` o `terminal/run-qwen4.sh`, que se borra al conmutar. Strata 0.1.94 queda deshabilitado pero no borrado como rollback.
3. Conservar Strata 0.1.94 instalado y parado como rollback tras conmutar.
4. Si el id del modelo servido cambia: nombre final `qwen4-35b-a3b-ud-q4_k_xl` en `gateway.yaml` y docs; si coincide, sin cambios en el esquema `kind: static`.
## Resultado final — NO-GO (2026-12-28)

**No se conmuta.** Strata 0.1.94 (`strata-qwen4.service`, `:8082`) sigue en servicio; el
gateway y la config viva no cambian. PolyStrata queda instalado **deshabilitado** como
artefacto de investigación.

### Evidencia (suite `standard-v1`, mismo protocolo que `docs/strata-vs-llamacpp.md`)

| Caso | Strata 0.1.94 | PolyStrata Q4_K_XL | Δ |
|---|---:|---:|---:|
| short decode | 89,8 tok/s (TTFT 0,29 s) | 99,2 tok/s (TTFT 0,35 s) | ✅ +10 % |
| 4k prompt | 2515 tok/s (TTFT 1,64 s) | 1896,9 tok/s (TTFT 2,15 s) | ❌ −25 % |
| 4k decode | 85,3 tok/s | 93,7 tok/s | ✅ +10 % |
| 16k prompt | 2727 tok/s (TTFT 6,03 s) | 2280,8 tok/s (TTFT 7,19 s) | ❌ −16 % |
| 16k decode | 75,6 tok/s | 95,6 tok/s | ✅ +26 % |
| ~205k prompt | 2349–2583 tok/s | 2636–2662 tok/s | ≈ paridad |
| ~205k decode | 65–75 tok/s | 75–104 tok/s | ✅ mejor |
| needle 205k | ZULU-7741 ✅ | ZULU-7741 ✅ | igual |
| sanity standard-v1 | 10/12 | 8/12 (run previo 11/12) | ≈ ruido |

### Causa raíz

`strata-poly` es **chunk-major** y **no enlaza** `libstrata_prefill.a` (prefill layer-major
con super-chunks de 32K, que es lo que hace rápido a Strata con pack+trunk40):
`cmake/strata_poly.cmake:813-825`. `/v1/trace` muestra `route_wait` ≈ 80 % del prefill y
staging host→VRAM a ~4 GB/s (PCIe mide 13,3 GB/s). No es recompilable: el binario prebuilt
es byte-idéntico (`md5 88bc6eb7dcab02abd661bf4c6a1dcab5`).

Detalle completo, configs finales de las unidades de pruebas y follow-ups en
[`docs/polystrata-local-stack.md`](../docs/polystrata-local-stack.md).

### Follow-ups derivados

- FR upstream a PolyStrata/Strata: enlazar el prefill layer-major en `strata-poly` o exponer pack+trunk para GGUF directos.
- IQ4_XS como opción futura solo si se acepta el cambio de quant **y** PolyStrata arregla el prefill.
- **#129** (concurrencia de Strata: 1 slot + cola) sigue abierto — siguiente tema real de la pila local.
- **#115** queda obsoleto (describe la fase llama-swap).

# Tasks

> Checklist TDD (red → green → refactor). Alineado con `plans/PLAN-044-ARCHIVED.md` e issue [#128](https://github.com/atareao/llm-gateway/issues/128).
>
> **Resultado final: NO-GO** (2026-12-28). Se evaluó y **no se conmuta**: `strata-poly` 0.1.66
> pierde 16–25 % de prefill frente a Strata 0.1.94 por no enlazar el prefill layer-major.
> Evidencia y causa raíz: [`docs/polystrata-local-stack.md`](../../../docs/polystrata-local-stack.md).
> Las secciones **5** (contratos/config) y **6** (conmutación) **no se ejecutan**.

## 1. Preparación (Fase 0)

- [x] 1.1 Crear rama `feature/switch-local-backend-to-polystrata` desde `development`.
- [x] 1.2 Crear propuesta OpenSpec `switch-local-backend-to-polystrata` (proposal, design, specs, tasks).
- [x] 1.3 Aprobación explícita del usuario antes de instalar o tocar configuración (GATE SDD). (adelante + decisiones 2026-12-28 confirmadas).
- [x] 1.4 Confirmar decisiones: `/home/lorenzo/polystrata` + `/home/lorenzo/polystrata-data`, unidad `polystrata.service`, conservar Strata como rollback.

## 2. Instalación en paralelo

- [x] 2.0 Mover `Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf` (shard 1, 24,7 GB) y `mmproj-BF16.gguf` (902,8 MB) a `/home/lorenzo/strata-models/` (NVMe); crear symlinks en `/data/strata/models/qwen4-35b-a3b/`. Verificado: ficheros presentes y `strata-qwen4.service` activo y sirviendo tras el movimiento (sin reiniciarlo).
- [x] 2.1 Clonar PolyStrata en `/home/lorenzo/polystrata`. (HEAD `fc3881b`, 1 commit por detrás de `origin/main`; existe `setup.sh` y `terminal/`).
- [x] 2.2 Ejecutar `./setup.sh --family qwen4 --model UD-Q4_K_XL --yes --no-start --data-dir /home/lorenzo/polystrata-data --port 8083 --gguf-dir /home/lorenzo/strata-models`. (Engine `strata-poly` 0.1.66 y config generadas; sin descarga de 38 GB).
- [x] 2.3 Verificar intactos `/data/strata`, `strata-qwen4.service`, `~/.local/bin/strata` y la config del gateway. (`systemctl --user is-active strata-qwen4.service llm-gateway.service` → active; `gateway.yaml` sin cambios).
- [x] 2.4 Revisar la config generada: rutas de shards y PLE, puerto 8083, contexto 256k, KV, MTP, visión. (Se retuneó a mano; backups `*.bak-setup`/`*.bak-auto`).

## 3. Hardening `strata-poly`

- [x] 3.1 Inventariar flags/env equivalentes de PLE, memlock, watchdog, cache/spill y memoria de expertos en `strata-poly --help` y docs. (Mapeo anotado: varios env documentados del fork — `STRATA_PF_*`, `STRATA_IO_PF_*`, `STRATA_PREFILL_*` — **no existen** en 0.1.66).
- [x] 3.2 Configurar arranque de pruebas en `:8083` con hardening equivalente. (`polystrata-pruebas.service`: `LimitMEMLOCK=infinity`, `STRATA_WATCHDOG_S=180`, `STRATA_WATCHDOG_IO_S=900`; segunda unidad `polystrata-iq4xs-pruebas.service` en `:8084`).
- [x] 3.3 Arrancar y verificar `/health`, `/v1/models` (id y contexto 262144), petición de humo, sin `state D` ni esperas de I/O en log. (`curl` 200 en ambas unidades; logs limpios).

## 4. Benchmark comparativo (go/no-go)

- [x] 4.1 Suite standard-v1 n=3 (corto, 4K, 16K) con condiciones anotadas. (Runs `standard-run1..6` + `standard-run-final`; mismo protocolo que `docs/strata-vs-llamacpp.md`, misma máquina).
- [x] 4.2 Pasada ~205k prompt tokens con needle recall y decode sostenido. (`bench200k-run-final.log`; needle **ZULU-7741** recuperado ✅, igual que el baseline).
- [x] 4.3 Medir pico RAM/VRAM, sin OOM. (Sin OOM; techo VRAM 15,6 GiB → ~5919/10496 expertos residentes en Q4_K_XL, ~7696 en IQ4_XS).
- [x] 4.4 Sanity JSON estricto y tool calls. (8/12; run previo 11/12 — con `temp=1.0`/`xhigh` la variabilidad entre runs supera la diferencia, ≈ ruido respecto al baseline 10/12).
- [x] 4.5 Veredicto GO/NO-GO documentado en `docs/`/`HANDOFF.md`. → **NO-GO**: prefill −25 % (4k) y −16 % (16k) frente a Strata 0.1.94; decode +10…+26 %; paridad a ~205k. Causa raíz: `strata-poly` es chunk-major y no enlaza `libstrata_prefill.a` (layer-major) — `cmake/strata_poly.cmake:813-825`. Documentado en [`docs/polystrata-local-stack.md`](../../../docs/polystrata-local-stack.md). Issue #128 se cierra tras el merge del PR.

## 5. Contratos y config (RED → GREEN) — solo si GO

> **NO-GO: no ejecutado.** No cambia ni el `model` ni el `base_url`: Strata 0.1.94 sigue
> sirviendo en `http://127.0.0.1:8082/v1`. Sin cambios en tests, `gateway.yaml.example` ni
> config viva; no se tocó código Rust.

- [ ] 5.1 RED: tests de la ruta local y del example para el `model`/`base_url` finales (`tests/strata_route.rs` o `tests/polystrata_route.rs`). — NO-GO: no ejecutado.
- [ ] 5.2 GREEN: `gateway.yaml.example` actualizado si cambia el modelo/URL. — NO-GO: no ejecutado (no cambia).
- [ ] 5.3 `cargo check`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` limpios. — NO-GO: no aplicable (sin cambios de código).
- [ ] 5.4 Backup de `~/.config/opencode/gateway.yaml` (`gateway.yaml.bak-20261228`) y aplicar el cambio mínimo. — NO-GO: no ejecutado (config viva intacta).

## 6. Conmutación del servicio — solo si GO

> **NO-GO: no ejecutado.** `strata-qwen4.service` sigue **active** en `:8082`. Las unidades
> de PolyStrata (`polystrata-pruebas.service` :8083, `polystrata-iq4xs-pruebas.service`
> :8084) quedaron **disabled e inactive**: se conservan como artefacto de investigación.

- [ ] 6.1 Crear `~/.config/systemd/user/polystrata-qwen4.service` en `:8082`; deshabilitar `strata-qwen4.service`. — NO-GO: no ejecutado.
- [ ] 6.2 Parar Strata, arrancar PolyStrata, verificar `/health` y `/v1/models`. — NO-GO: no ejecutado.
- [ ] 6.3 Reiniciar `llm-gateway.service`; petición real por `:4010` a `local-writer` y `local-qwen4`. — NO-GO: no ejecutado (verificación de no-regresión hecha igualmente: `local-writer` → `finish_reason: stop` vía Strata).
- [ ] 6.4 Failover: parar PolyStrata y confirmar respuesta OpenRouter; relanzar y esperar health. — NO-GO: no ejecutado.

## 7. Documentación

- [x] 7.1 Crear `docs/polystrata-local-stack.md`. (`docs/strata-local-stack.md` **no** se marca como sustituido: sigue siendo la pila vigente).
- [x] 7.2 Actualizar referencias en `docs/strata-vs-llamacpp.md`, `docs/qwen4-concurrency.md`, `docs/llama-swap-local-stack.md`, `docs/retirar-ollama-fase2.md`. (Sin punteros: esos docs describen la pila Strata vigente y no quedan inducidos a error por un NO-GO).
- [x] 7.3 Actualizar `HANDOFF.md` (estado, rollback, pendiente de concurrencia).

## 8. Cierre

- [x] 8.1 `openspec archive switch-local-backend-to-polystrata --skip-specs`. (**NO** se fusionan los deltas en `openspec/specs/`: la decisión es NO-GO y las specs vigentes describen la situación real).
- [x] 8.2 Abrir PR a `development` (conventional commit + gitmoji, `gh pr create`).
- [x] 8.3 Renombrar `plans/PLAN-044.md` → `plans/PLAN-044-ARCHIVED.md`.
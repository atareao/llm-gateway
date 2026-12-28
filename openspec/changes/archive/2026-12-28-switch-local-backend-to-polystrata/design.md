# Design

> **Resultado: NO-GO (2026-12-28).** La compuerta go/no-go de la **Decisión 5** no se
> superó: prefill −25 % en 4k y −16 % en 16k frente a Strata 0.1.94 (criterio: ±5 %).
> El plan se detuvo en el paso 3 del *Migration Plan*; los pasos 4 y 5 (conmutación,
> config viva) no se ejecutaron. Causa raíz y evidencia:
> [`docs/polystrata-local-stack.md`](../../../docs/polystrata-local-stack.md).

## Context

El backend local actual es STRATA (Strata Terminal 0.2.42 / build 0.1.94): `strata-qwen4.service` en `127.0.0.1:8082`, perfil `~/.local/state/strata/launch/ud-q4_k_xl-256k.json` con `STRATA_PLE_AUTO_RAM=1` y `--conversation-cache-mib 2048`, `LimitMEMLOCK=infinity`, `STRATA_WATCHDOG_S=180`, `STRATA_WATCHDOG_IO_S=900`, shards en NVMe vía symlinks en `/home/lorenzo/strata-models/` y spill en `~/.local/state/strata/spill`. El hardening responde al bug de esperas de disco (`state D`) causadas por lecturas aleatorias de la tabla PLE en el SSD SATA. **Nota de decisión NVMe: `/data` está en SSD SATA CT2000BX500 (contexto de escritura), `/home` está en NVMe Samsung 980 PRO con 135 GB libres; por lo que el código y datos de PolyStrata irán en `/home/lorenzo/polystrata` y `/home/lorenzo/polystrata-data` para aprovechar la velocidad NVMe, y shard 1 + `mmproj-BF16.gguf` se mueven a `/home/lorenzo/strata-models/` con symlinks en `/data/strata/models/qwen4-35b-a3b/` para que el instalador los lea por mmap sin descargar ~38 GB.**"

PolyStrata (`simplexai-labs/PolyStrata`, `v0.2.20-poly.18`, MIT) es un proyecto construido sobre Strata que añade un segundo engine (`strata-poly`) con soporte para Qwen4-35B-A3B (`--family qwen4`) sobre los GGUF Unsloth Dynamic originales (shard 1 + shard 2 PLE, mmap directo), MTP embebido, DFlash2, `--basinkv`, batching (`parallel`/`--batch`) y API OpenAI/Anthropic/Responses. Su instalador escribe `terminal/strata-<model>.json` y `terminal/run-<model>.sh` y el servidor se arranca con `terminal/serve/server.py` (distinto del `strata serve --profile` actual).

El gateway expone rutas `local-*` con `kind: static` apuntando a `:8082/v1` y modelo `qwen4-35b-a3b-ud-q4_k_xl`, con fallback OpenRouter `deepseek/deepseek-v4.1-flash`. El contrato está fijado en `tests/strata_route.rs`.

## Goals / Non-Goals

**Goals:**
- Instalar PolyStrata en paralelo sin tocar la pila Strata actual.
- Reutilizar los GGUF existentes (shards 1 y 2 + `mmproj-BF16.gguf`) sin descargar ~38 GB.
- Verificar que `strata-poly` mantiene el hardening del PLE (sin `state D`, memlock, watchdog) y el rendimiento de Strata 0.1.94 en el protocolo de benchmark.
- Conmutar el servicio local con rollback inmediato y sin cambiar rutas del gateway.

**Non-Goals:**
- Modelos distintos de Qwen4-35B-A3B.
- Cambios de código Rust del gateway no exigidos por modelo/endpoint.
- Renombrar rutas `local-*` o consumidores.

## Decisions

**Decisión 1: instalación en paralelo en `/data/polystrata` (código) y `/data/polystrata-data` (datos), pruebas en `:8083`.**
**Razón:** aísla el experimento del servicio productivo y del layout `/data/strata`; permite benchmark A/B y rollback trivial.
**Alternativas:** instalar sobre `/data/strata` (rechazado: mezcla layouts y rompe el rollback); usar el puerto 8082 durante pruebas (rechazado: colisiona con el servicio vivo).

**Decisión 2: reutilizar los GGUF con `--gguf-dir /home/lorenzo/strata-models`.**
**Razón:** shard 1 (`Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf`, 24,7 GB) se mueve desde `/data/strata/models/qwen4-35b-a3b/` a `/home/lorenzo/strata-models/` (NVMe), dejando un symlink en su ubicación original para no romper Strata 0.1.94; shard 2 ya está en `/home/lorenzo/strata-models/`; `mmproj-BF16.gguf` (902,8 MB) también se mueve a `/home/lorenzo/strata-models/` con symlink si hay espacio (135 GB libres). `strata-poly` los lee por mmap sin repack.
**Alternativas:** descarga limpia (rechazado: ~38 GB innecesarios).

**Decisión 3: el servicio final mantiene `base_url: http://127.0.0.1:8082/v1` y el id del modelo servido si coincide; si cambia, se actualizan config y tests (RED→GREEN).**
**Razón:** minimizar el impacto en consumidores y en el contrato del gateway (`kind: static`).

**Decisión 4: unidad systemd nueva `polystrata.service`; `strata-qwen4.service` se deshabilita pero no se borra.**
**Razón:** rollback de un comando y trazabilidad de la pila anterior.

**Decisión 5: compuerta go/no-go antes de conmutar.**
Criterio: decode/prefill ≥ Strata 0.1.94 (margen ±5 %), needle recall OK a ~205k, sin `state D` ni esperas de I/O en log, RAM pico ≤ ~50 GB, tool calls/JSON no peores. Si no se cumple, se cierra el issue sin conmutar.

## Risks / Trade-offs

- [Risk] El bug de `state D` por PLE reaparece con `strata-poly` (su PLE es mmap por defecto, `--ple-direct` opt-in, flags de hardening posiblemente distintos). → [Mitigation] inventariar flags/env en `strata-poly --help` y docs antes de arrancar; pruebas en `:8083` con vigilancia de `state D` y uso de NVMe/RAM para la tabla.
- [Risk] La descarga de ~38 GB se repite si `--gguf-dir` no reconoce los ficheros. → [Mitigation] verificar con `--inspect` y revisar `terminal/strata-qwen4.json` antes de descargar.
- [Risk] Cambio del id de modelo servido → rompe tests y consumidores. → [Mitigation] TDD en `tests/*route*` y actualización de `gateway.yaml.example` antes de conmutar.
- [Risk] Dependencia de un fork de terceros. → [Mitigation] Strata upstream queda instalado como rollback; PolyStrata es MIT y muy activo (`v0.2.20-poly.18`, 2026-12-24).

## Migration Plan

1. Instalar PolyStrata en paralelo (`/data/polystrata`, `--data-dir /data/polystrata-data`, `--port 8083`, `--gguf-dir`).
2. Hardening y humo en `:8083`.
3. Benchmark comparativo y veredicto go/no-go.
4. Si GO: tests/config (RED→GREEN), `polystrata.service` en `:8082`, config viva, reinicio del gateway, E2E y failover.
5. Docs, `openspec archive`, PR a `development`, archivar `plans/PLAN-044.md`.

Rollback: `systemctl --user disable --now polystrata.service`, `systemctl --user enable --now strata-qwen4.service`, restaurar `~/.config/opencode/gateway.yaml.bak-20261228`, `systemctl --user restart llm-gateway.service`.

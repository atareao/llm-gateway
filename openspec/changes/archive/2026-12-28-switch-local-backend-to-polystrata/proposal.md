# Proposal

> ## ⛔ Resultado: NO-GO (2026-12-28)
>
> La evaluación se completó y **no se conmuta**: `strata-poly` 0.1.66 pierde un 16–25 % de
> prefill frente a Strata 0.1.94 (4k y 16k) por no enlazar el prefill layer-major
> (`cmake/strata_poly.cmake:813-825`). **Strata 0.1.94 sigue en servicio** en `:8082`.
>
> Consecuencia sobre esta propuesta: las secciones "Si procede (GO)" **no se ejecutan** —
> ni conmutación de servicio, ni cambios en `gateway.yaml.example`, tests o config viva.
> Los deltas de spec (`local-inference/polystrata` ADDED, `local-inference/strata` REMOVED,
> `gateway` MODIFIED) **no se fusionan** en `openspec/specs/`: el change se archivó con
> `--skip-specs`. Evidencia completa: [`docs/polystrata-local-stack.md`](../../../docs/polystrata-local-stack.md).

## Why

El backend local de inferencia es **STRATA** (Strata Terminal 0.2.42 / build 0.1.94) sirviendo `qwen4-35b-a3b-ud-q4_k_xl` en `http://127.0.0.1:8082/v1` con 262144 tokens de contexto (`docs/strata-local-stack.md`, issue #120).

Existe **PolyStrata** (`https://github.com/simplexai-labs/PolyStrata`), construida sobre Strata (Niko1221) y con soporte explícito de Qwen4-35B-A3B (`--family qwen4`) en su engine propio `strata-poly`: lee los mismos GGUF Unsloth Dynamic (`UD-Q4_K_XL`, 36,2 GB + shard PLE de 11,52 GB) por mmap, trae MTP embebido por defecto, DFlash2 y vocabulario de draft opcionales, `--basinkv` (offload sparse de KV para 256K con poca VRAM), `--vram-pool`, `parallel`/`--batch` (pendiente de concurrencia abierto en `HANDOFF.md`), thinking levels, tool calling, visión, API OpenAI + Anthropic (`/v1/messages`) + `/v1/responses`, y herramientas propias de instalación, actualización y benchmark (`setup.sh`, `--update`, `benchmark`, `--calibrate`).

La motivación es evaluar y, si procede, sustituir el motor local por PolyStrata manteniendo el modelo, el endpoint OpenAI-compatible y las rutas `local-*` del gateway, con rollback trivial y sin repetir la descarga de ~38 GB.

## What Changes

- Instalación **en paralelo** de PolyStrata en `/data/polystrata` con datos en `/data/polystrata-data` y puerto de pruebas `8083`, reutilizando los GGUF ya descargados (`--gguf-dir`).
- Re-verificación del hardening del PLE sobre `strata-poly` (`state D`, memlock, watchdog, cache/spill).
- Benchmark reproducible con el protocolo de `docs/strata-vs-llamacpp.md` (corto/4K/16K, ~205k con needle recall, RAM/VRAM pico, sanity JSON/tool calls) y compuerta go/no-go.
- Si procede (GO): conmutar el servicio local a `polystrata.service` en `127.0.0.1:8082`, actualizar config viva y `gateway.yaml.example`, tests del gateway y documentación.
- Mantener `strata-qwen4.service` y `/data/strata` intactos (parados, no borrados) como rollback.

## Capabilities

### New Capabilities
- `local-inference/polystrata`: Motor de inferencia local PolyStrata (`strata-poly`) en `127.0.0.1:8082/v1`, OpenAI-compatible, sirviendo `qwen4-35b-a3b-ud-q4_k_xl` con 262144 tokens de contexto, con hardening de PLE sin esperas de disco y sin regresión de rendimiento frente a Strata 0.1.94.

### Modified Capabilities
- `gateway`: La ruta local de Qwen4 (`local-qwen4` y las rutas `local-*` consolidadas) pasa a tener como primario el servicio PolyStrata en `127.0.0.1:8082/v1` con el modelo servido, conservando el respaldo OpenRouter. Sin cambios en el esquema de configuración (`kind: static`).

### Removed Capabilities
- `local-inference/strata`: Sustituida por `local-inference/polystrata` al conmutar el servicio el 2026-12-28 (issue #128).

## Non-goals

- Renombrar las rutas `local-*` del gateway (consumidores como `opencode` dependen de ellas).
- Desinstalar Strata 0.1.94 o borrar `/data/strata`.
- Añadir un `kind` nuevo o cambios de código Rust no exigidos por un cambio de modelo/endpoint.
- Versionar la config viva `~/.config/opencode/gateway.yaml`.
- Adoptar modelos distintos de Qwen4-35B-A3B en esta iteración.

## Impact

- **Config:** `gateway.yaml.example` (versionado) y `~/.config/opencode/gateway.yaml` (vivo, no versionado; backup previo).
- **Tests:** `tests/strata_route.rs` o nuevo `tests/polystrata_route.rs` si cambian modelo, URL o unidad.
- **Docs:** `docs/polystrata-local-stack.md` (nuevo) o nota de sustitución en `docs/strata-local-stack.md`; referencias en `docs/strata-vs-llamacpp.md`, `docs/qwen4-concurrency.md`, `docs/llama-swap-local-stack.md`, `docs/retirar-ollama-fase2.md`; `HANDOFF.md`.
- **Sistemas:** PolyStrata en `/data/polystrata` + `/data/polystrata-data`; unidad systemd de usuario `polystrata.service`; Strata 0.1.94 queda deshabilitado como rollback.
- **Puertos:** 8083 para pruebas en paralelo; 8082 sigue siendo el puerto del servicio local final.

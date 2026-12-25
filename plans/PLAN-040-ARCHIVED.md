# PLAN-040 — Switch del backend local a Strata (Qwen4) y retirada de rutas llama-swap

- **Issue:** [atareao/llm-gateway#120](https://github.com/atareao/llm-gateway/issues/120)
- **OpenSpec change:** `openspec/changes/switch-local-backend-to-strata/`
- **Rama propuesta:** `feature/switch-local-backend-to-strata` (desde `development`)
- **Estado:** DRAFT — pendiente de aprobación de la spec por el usuario.

## Objetivo

Sustituir el backend de inferencia local basado en **llama-swap** (`127.0.0.1:9292`) por **STRATA** (`http://127.0.0.1:8082/v1`, OpenAI-compatible, modelo `qwen4-35b-a3b-ud-q4_k_xl`, contexto 262144), reapuntando la ruta de Qwen4 y retirando o convirtiendo a cloud las rutas `local-*` de `:9292`.

## Alcance

- Reapuntar `local-qwen4` → backend estático Strata `http://127.0.0.1:8082/v1`, `model: qwen4-35b-a3b-ud-q4_k_xl`.
- Retirar o convertir a solo-cloud las rutas: `local-fast`, `local-nemotron`, `nemotron-local`, `local-writer`, `local-coder`, `local-deepseek`, `local-agent`, `local-dime`, `local-oneshot`.
- Garantizar cobertura de **`nemotron-local`** (hoy sin fallback): eliminarla o darle backend cloud de respaldo.
- Actualizar `gateway.yaml.example` y la documentación afectada.
- Registrar el cambio en OpenSpec (`gateway`, `local-inference`).

## No-objetivos

- **No tocar** la ruta `localai` (`:9090`, LocalAI) ni sus docs (`docs/localai-upstream.md`).
- No modificar el código Rust de enrutado ni añadir `kind` nuevos: se reutiliza `kind: static`.
- No desinstalar llama-swap aquí (tarea paralela en curso).
- No desplegar el servicio `strata-qwen4.service` (tarea paralela en curso).
- No tocar la config viva `~/.config/opencode/gateway.yaml` desde el repo (se edita a mano, no versionada).

## Mapa de ficheros afectados

| Fichero | Acción |
|---|---|
| `gateway.yaml.example` | Actualizar/añadir ruta de ejemplo apuntando a Strata `:8082`; quitar referencias a `:9292` si las hubiera. |
| `~/.config/opencode/gateway.yaml` (no versionado) | Reapuntar `local-qwen4` a `:8082`; retirar/convertir rutas `:9292`; cubrir `nemotron-local`. |
| `docs/llama-swap-local-stack.md` | Marcar obsoleto / reescribir hacia Strata. |
| `docs/qwen4-concurrency.md` | Actualizar pila local (`llama-swap` → Strata). |
| `docs/retirar-ollama-fase2.md` | Nota de continuidad: `:9292` en retirada. |
| `docs/strata-local-stack.md` (nuevo) | Documentar la pila Strata (`:8082`, `strata-qwen4.service`). |
| `openspec/specs/gateway/spec.md` | Delta del change (config/routing). |
| `openspec/specs/local-inference/…` | Delta del change (motor local Strata). |

## Tareas TDD (red → green → refactor)

### 0. Preparación
- [ ] 0.1 Crear rama `feature/switch-local-backend-to-strata` desde `development`.
- [ ] 0.2 Verificar nombre de modelo servido: `curl -s http://127.0.0.1:8082/v1/models` (esperado `qwen4-35b-a3b-ud-q4_k_xl`).

### 1. Contratos y config (RED)
- [ ] 1.1 Escribir test que carga un `gateway.yaml` con `local-qwen4` → backend estático `http://127.0.0.1:8082/v1` y `model: qwen4-35b-a3b-ud-q4_k_xl`. Verificación: `cargo test` en ROJO.
- [ ] 1.2 Escribir test que valida que **ninguna** ruta del ejemplo apunta a `:9292`. Verificación: ROJO (o verde si ya no hay rutas; documentar).
- [ ] 1.3 Escribir test de cobertura de `nemotron-local` (existe con fallback cloud, o no existe). Verificación: ROJO.

### 2. Implementación de config (GREEN)
- [ ] 2.1 Reapuntar `local-qwen4` a Strata en `gateway.yaml.example` y en la config viva. Verificación: `cargo test` VERDE.
- [ ] 2.2 Retirar/convertir a cloud las rutas `local-*` de `:9292`. Verificación: `rg 9292 gateway.yaml.example` sin resultados.
- [ ] 2.3 Cubrir `nemotron-local` (eliminar o añadir fallback cloud). Verificación: test 1.3 VERDE.
- [ ] 2.4 `cargo check` y `cargo clippy -- -D warnings` sin errores.

### 3. Refactor y verificación
- [ ] 3.1 `cargo fmt --check` y `cargo clippy -- -D warnings` limpios.
- [ ] 3.2 Petición real: `curl` a `:4010` ruta `local-qwen4` → 200 con `x-gateway-backend: http://127.0.0.1:8082/v1#qwen4-35b-a3b-ud-q4_k_xl`.

### 4. Documentación
- [ ] 4.1 Crear/actualizar `docs/strata-local-stack.md`.
- [ ] 4.2 Actualizar `docs/llama-swap-local-stack.md`, `docs/qwen4-concurrency.md`, `docs/retirar-ollama-fase2.md`.

### 5. Cierre
- [ ] 5.1 `openspec archive switch-local-backend-to-strata` (tras aprobación/config).
- [ ] 5.2 PR a `development` y renombrar este plan a `plans/PLAN-040-ARCHIVED.md`.

## Criterios de aceptación

1. La ruta `local-qwen4` resuelve contra `http://127.0.0.1:8082/v1` con el nombre exacto del modelo de Strata.
2. Ninguna ruta (example ni config viva) apunta a `127.0.0.1:9292`.
3. `nemotron-local` queda cubierta (eliminada o con fallback cloud).
4. La ruta `localai` (`:9090`) permanece intacta.
5. Contexto local ≥200k tokens disponible (262144).
6. Documentación actualizada y OpenSpec archivado.
7. `cargo test` / `clippy -- -D warnings` / `fmt --check` en verde.

## Riesgos

- **Servicio systemd aún en despliegue:** `strata-qwen4.service` puede no estar activo; el failover a OpenRouter debe mantenerse operativo durante la transición.
- **Nombre exacto del modelo:** Strata exige el nombre servido literal (`qwen4-35b-a3b-ud-q4_k_xl`); un nombre incorrecto rompe el enrutado. Verificar con `curl`.
- **Config viva no versionada:** el cambio real en `~/.config/opencode/gateway.yaml` no queda en el repo; documentar el diff en `docs/`.
- **Retirada de llama-swap en paralelo:** riesgo de ventana sin backend local si ambos cambios no se coordinan.

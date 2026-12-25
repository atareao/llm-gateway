# Design

## Context

La pila local actual es `llama-swap` (`127.0.0.1:9292`) + `llama-server` bajo demanda, documentada en `docs/llama-swap-local-stack.md`. El gateway (`llm-gateway`) expone rutas `local-*` con primer backend `static` apuntando a `:9292` y, en general, un fallback OpenRouter `deepseek/deepseek-v4.1-flash`. La ruta `nemotron-local` es la excepción: no tiene fallback. La ruta `localai` (`:9090`) es independiente y no se toca.

STRATA es un motor propio OpenAI-compatible en `http://127.0.0.1:8082/v1`, que expone `GET /v1/models` y sirve `qwen4-35b-a3b-ud-q4_k_xl` con 262144 tokens de contexto. Se ejecutará como servicio systemd de usuario `strata-qwen4.service` (despliegue en curso, tarea paralela).

## Goals / Non-Goals

**Goals:**
- La ruta `local-qwen4` resuelve contra Strata (`:8082`) conservando failover a OpenRouter.
- Ninguna ruta apunta a `127.0.0.1:9292`.
- La ruta `nemotron-local` queda cubierta (eliminada o con fallback cloud).
- Contexto local ≥200k tokens disponible (262144).
- Documentación y OpenSpec actualizados.

**Non-Goals:**
- Modificar el código Rust de enrutado o añadir nuevos `kind`.
- Desinstalar `llama-swap` (tarea paralela).
- Desplegar `strata-qwen4.service` (tarea paralela).
- Tocar la ruta `localai` (`:9090`) ni `docs/localai-upstream.md`.
- Versionar la config viva `~/.config/opencode/gateway.yaml`.

## Decisions

**Decisión:** Strata se integra como backend `kind: static` (`base_url: http://127.0.0.1:8082/v1`, `model: qwen4-35b-a3b-ud-q4_k_xl`), reutilizando la ruta `local-qwen4` existente y su fallback OpenRouter.
**Razón:** Strata ya habla la API de OpenAI, así que el gateway no necesita código nuevo; solo cambia la config. Mantener la ruta y su fallback minimiza el riesgo y preserva el comportamiento de clientes (`opencode`, subagentes).
**Alternativas consideradas:** Añadir un `kind: strata` dedicado (rechazado: no aporta valor y amplía superficie de código); crear una ruta nueva `strata-qwen4` (rechazado: rompe consumidores que referencian `local-qwen4`).

**Decisión:** Las rutas `local-*` que apuntan a `:9292` se **retiran** salvo que un consumidor las necesite; las que se conserven quedan **solo-cloud** (sin backend local).
**Razón:** llama-swap desaparece; dejar backends `:9292` provoca fallos de conexión innecesarios y ruido de failover.

**Decisión:** `nemotron-local` se elimina o se le añade un backend cloud de respaldo.
**Razón:** Es una ruta sin fallback; apuntando a `:9292` (en retirada) quedaría inservible.

## Risks / Trade-offs

[Risk] `strata-qwen4.service` aún no está activo durante la transición.
→ [Mitigation] Mantener el fallback OpenRouter en `local-qwen4`; verificar `curl -s http://127.0.0.1:8082/v1/models` antes de dar por bueno el cambio.

[Risk] El nombre del modelo servido por Strata debe ser exacto (`qwen4-35b-a3b-ud-q4_k_xl`); un nombre incorrecto rompe el enrutado.
→ [Mitigation] Verificar con `GET /v1/models` y fijarlo como contrato en el spec.

[Risk] Coordinación con la retirada de llama-swap (tarea paralela): ventana sin backend local.
→ [Mitigation] El failover a OpenRouter cubre la ventana; retirar rutas `:9292` solo tras confirmar Strata operativo.

[Risk] La config viva no está versionada; el cambio real no queda en el repo.
→ [Mitigation] Documentar el diff de `~/.config/opencode/gateway.yaml` en `docs/strata-local-stack.md`.

## Migration Plan

1. Confirmar Strata operativo (`curl -s http://127.0.0.1:8082/v1/models`).
2. Reapuntar `local-qwen4` en `gateway.yaml.example` y en la config viva.
3. Retirar/convertir a cloud las rutas `:9292`; cubrir `nemotron-local`.
4. Verificar con `rg 9292` que no quedan referencias y hacer una petición real por `:4010`.
5. Actualizar documentación y archivar el change.

## Open Questions

- ¿Algún consumidor referencia rutas `local-*` distintas de `local-qwen4` (p. ej. `local-coder`)? Se resolverá al inventariar consumidores durante la implementación.

## Decisión de aplicación (0.3)

**Inventario de consumidores (2026-12-25):** sí existen consumidores de los nombres de ruta. `~/.config/opencode/opencode.jsonc` declara el mapa de modelos del provider `gateway` con `local-fast`, `local-nemotron`, `local-writer`, `local-coder`, `local-agent`, `local-deepseek`, `local-dime`, `local-oneshot`, `local-qwen4` y `localai`, y varios subagentes en `~/.config/opencode/agents/*.md` usan `model: gateway/local-qwen4` (16 agentes) y `gateway/local-nemotron` (`bench-nemotron.md`). `nemotron-local` no aparece referenciada en ficheros no-bak.

**Decisión aplicada:** al haber consumidores, las rutas que apuntaban a `:9292` **se conservan por nombre y se convierten a solo-cloud** (un único backend OpenRouter `deepseek/deepseek-v4.1-flash`): `local-fast`, `local-nemotron`, `local-writer`, `local-coder`, `local-deepseek`, `local-agent`, `local-dime`, `local-oneshot`. `nemotron-local`, aunque sin consumidores, se trata igual (solo-cloud) para no dejar ninguna ruta huérfana ni un nombre históricamente solo-local roto. `local-qwen4` se reapunta a Strata conservando su fallback. `localai` (`:9090`) queda intacta. El resultado se aplica a `gateway.yaml.example` (versionado) y a la config viva `~/.config/opencode/gateway.yaml` (backup `gateway.yaml.bak-20261225`).


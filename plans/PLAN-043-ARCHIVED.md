# PLAN-043 — Consolidar rutas `local-*` sobre Strata y retirar 4 rutas (issue #125)

- **Issue:** atareao/llm-gateway#125
- **Rama:** `feature/consolidate-local-routes` (base `development`, stacked tras PR de #124 si sigue abierto)
- **Tipo:** chore con config runtime + consumers + ejemplo + tests + docs.

## Objetivo

Retirar `local-fast`, `local-nemotron`, `nemotron-local`, `local-deepseek` y hacer que todas las `local-*` restantes (`local-writer`, `local-coder`, `local-agent`, `local-dime`, `local-oneshot`, `local-qwen4`) compartan el contrato **Strata `:8082` (modelo `qwen4-35b-a3b-ud-q4_k_xl`, timeout 600 s) + fallback OpenRouter `deepseek/deepseek-v4.1-flash`**. Rutas finales: **9**.

## Antecedentes (2026-12-26)

- Tras #120 las 8 `local-*` antiguas quedaron solo-cloud; tras #124 se eliminó `localai`. El usuario decide consolidar: 4 rutas fuera, el resto a Strata.
- Consumidores actuales: `opencode.jsonc` (mapa de modelos), `bench-nemotron.md` (agente con `model: gateway/local-nemotron`), `docs/ollama-local.md`. Los agentes activos usan `gateway/local-qwen4` (5 refs en opencode.jsonc) — no se tocan.
- `tests/strata_route.rs` fija hoy `CLOUD_ONLY_LOCAL_ROUTES` (8 nombres) y exige que todas sean `https://`; hay que actualizarlo (TDD).

## Tareas (TDD)

- [x] 1. **RED**: en `tests/strata_route.rs`, sustituir `CLOUD_ONLY_LOCAL_ROUTES` por `LOCAL_STRATA_ROUTES` (5: writer, coder, agent, dime, oneshot): cada una debe tener `backend[0]` con `base_url == STRATA_BASE_URL` y `model == STRATA_MODEL`, y un fallback `https://`. Añadir test de que las 4 retiradas y `localai` no existen en el example. `cargo test --test strata_route` → falla (RED).
- [x] 2. **GREEN**: `gateway.yaml.example` espejo: quitar bloques de las 4 rutas retiradas; reescribir las 5 `local-*` al patrón Strata+fallback. `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` → verde.
- [x] 3. **Vivo** (`~/.config/opencode/`): backup `gateway.yaml.bak-20261226-consolidate`; mismo cambio en `gateway.yaml` (13 → 9 rutas); restart + `/healthz` + `/v1/models` (9) + petición real a `local-writer` (max_tokens ≥ 256); `opencode.jsonc` (fuera entradas de las 3 rutas con modelo + renombrar las 5 restantes a sabor Qwen4); `bench-nemotron.md` → `gateway/local-qwen4`; `docs/ollama-local.md` tabla.
- [x] 4. `docs/strata-local-stack.md`: tabla de rutas actualizada (9).
- [x] 5. Commits gitmoji, push, PR a `development`; cierre MANUAL de #125 al mergear; HANDOFF.
- [x] 6. Archivar plan como `plans/PLAN-043-ARCHIVED.md`.

## Riesgos

- Cambio en config viva: backup + validar parseo antes de reiniciar; rollback = restaurar backup.
- Agente `bench-nemotron.md` quedaría con ruta inexistente si no se repunta.
- Tests de `strata_route.rs` fallan si no se actualizan junto al example.

## Follow-ups

- Concurrencia multi-cliente con Strata (backpressure 429→failover vs entorno de cola): issue aparte.
- Externo: Niko1221/Strata#11648.

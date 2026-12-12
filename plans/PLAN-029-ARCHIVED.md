---
# PLAN-029 — Deduplicar alias de catálogo OpenRouter por canonical_slug

- Issue: #94
- Change OpenSpec: `openspec/changes/dedup-openrouter-aliases`
- Fecha: 2026-12-08
- Rama: `feature/dedup-openrouter-aliases` (desde `development`)

## Problema

El catálogo de OpenRouter publica alias equivalentes (`z-ai/glm-flash-latest` ≈ `z-ai/glm-5.3-flash`). El parser solo lee `id` (`ModelEntry`, `src/discovery.rs:57`; `provider_model`, `src/providers/openrouter.rs:78`) e ignora `canonical_slug`. La única dedup es por id exacto (`src/discovery.rs:1953-1974`). Con `allow: ["z-ai/glm-5.*-flash"]`, dos alias ocupan dos posiciones del failover.

## Objetivo

Deduplicar por **identidad canónica** del modelo en la expansión del catálogo: dos entradas cuyo `canonical_slug` coincide (o `id` cuando no hay slug) son un solo candidato. Determinista y estable entre refrescos.

## Alcance

- `src/discovery.rs`: añadir `canonical_slug: Option<String>` a `ModelEntry` (`#[serde(default)]`); helper `canonical_identity(entry)`; dedup estable aplicada a la expansión free, la de pago y al listado `/v1/models`.
- `src/providers/openrouter.rs`: sin cambios de contrato (el campo viaja en `ModelEntry`).
- Tests de integración con un catálogo que declare dos ids con el mismo `canonical_slug`.

## Decisiones

- **Identidad canónica** = `canonical_slug` si presente y no vacío; si no, el propio `id`. Modelos free y de pago pueden compartir slug; el dedup es por identidad, no por tier.
- **Representante estable**: si una entrada tiene `id == canonical_slug`, se prefiere esa; si no, la primera por orden de catálogo. Conserva el orden de primera aparición.

## Non-goals

- No deduplicar por similitud difusa de nombres (solo identidad canónica declarada por el proveedor).
- No tocar la selección pegajosa ni la blacklist.

## Tareas (TDD)

### RED
- [ ] Test de integración: catálogo con `z-ai/glm-flash-latest` y `z-ai/glm-5.3-flash` (mismo `canonical_slug`) → la expansión devuelve un único candidato.
- [ ] Test: dos modelos con distinto `canonical_slug` → ambos candidatos.
- [ ] Test: sin `canonical_slug` → comportamiento actual (se usa `id`).

### GREEN
- [ ] `canonical_slug` en `ModelEntry` + helper de identidad + dedup estable en la expansión.

### Verificación
- [ ] `cargo test`
- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`

### Cierre
- [ ] PR a `development` (gitmoji ✨).
- [ ] `openspec archive dedup-openrouter-aliases`.
- [ ] Renombrar este plan a `plans/PLAN-029-ARCHIVED.md`.

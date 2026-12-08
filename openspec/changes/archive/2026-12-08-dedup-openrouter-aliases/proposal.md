# Change Proposal: deduplicar alias de catálogo OpenRouter por canonical_slug

## Why

El catálogo de OpenRouter publica alias equivalentes que apuntan al mismo modelo (`z-ai/glm-flash-latest` ≈ `z-ai/glm-5.3-flash`, entre otros). El parser solo lee el campo `id` (`ModelEntry`, `src/discovery.rs:57`) e ignora `canonical_slug`; la única deduplicación existente es por id exacto (`src/discovery.rs:1953-1974`). Con listas curadas (`allow: ["z-ai/glm-5.*-flash"]`), dos alias del mismo modelo aparecen como dos candidatos y ocupan dos posiciones del failover, gastando intentos en un modelo ya probado.

Issue: #94.

## What Changes

- Añadir `canonical_slug: Option<String>` a `ModelEntry` (`src/discovery.rs`), con `#[serde(default)]`.
- Definir la **identidad canónica** de una entrada: `canonical_slug` si presente y no vacío; en su defecto, el propio `id`.
- Deduplicar de forma estable la expansión del catálogo (tier free, tier de pago y listado `/v1/models`) por identidad canónica, conservando un representante: preferir la entrada cuyo `id == canonical_slug`; si no, la primera por orden de catálogo.

## Objetivo

Que dos entradas equivalentes del catálogo produzcan un único candidato, de forma determinista y estable entre refrescos, sin afectar a modelos distintos.

## Alcance

- `src/discovery.rs` (tipos + dedup en expansión).
- `src/providers/openrouter.rs`: sin cambio de contrato.

## Non-goals

- No deduplicar por similitud difusa de nombres.
- No alterar la selección pegajosa ni la blacklist.

## Impacto

`src/discovery.rs` y tests asociados.

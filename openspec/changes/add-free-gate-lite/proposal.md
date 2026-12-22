# Change Proposal: Free-Gate-Lite — suelo de calidad y ordenación por idx en openrouter_free

## Why

El tier paid ya tiene un quality gate data-driven (change `add-quality-gate-paid-tier`, v0.10.1): suelo de `coding_agent_index` con clamp P25, techo de blend y escalera anti-desierto. La ruta `openrouter_free`, en cambio, elige candidatos sin criterio de calidad: no filtra por índice ni los ordena. Con el scoring free aún escaso (2026-12-22: único modelo free puntuado en catálogo, `z-ai/glm-5.3:free`), se acordó un gate deliberadamente **lite**: suelo absoluto estático y tolerancia total con los modelos no puntuados, reutilizando structs y métricas del gate paid donde sea posible. Issue de entrada: #111.

## What Changes

- Nuevo bloque de configuración opcional `free_quality_gate` en backends `kind: openrouter_free`: `min_index` (default 30, válido 0..=100), `exclude_unscored` (default false), `bypass` (globs, default []; exime solo del suelo de idx). Sin percentiles ni recálculo periódico.
- **MODIFICADO** el comportamiento de selección del backend `openrouter_free`: tras los filtros vigentes (tool-calling, precio cero, `discovery.overrides.exclude`, blacklist persistente), los candidatos puntuados con `coding_agent_index < min_index` y sin `bypass` SHALL excluirse; con `exclude_unscored: true` los no puntuados SHALL excluirse también.
- Ordenación SHALL ser: puntuados por `coding_agent_index` descendente primero, no puntuados al final, con desempate por las preferencias existentes del gate free dinámico (implicit-caching, salud reciente, latencia). Ordenación estable.
- Escalera anti-desierto de paso único: si el gate vacía el pool (solo posible con `exclude_unscored: true`), se admiten los excluidos ordenados por idx descendente, con warning y métrica `quality_gate_relaxed`. El gate SHALL NOT producir 429/502 por sí solo.
- Degradación: si el catálogo no trae ningún `coding_agent_index`, el gate queda inactivo y la ruta free conserva su comportamiento actual.
- Métricas: se reutiliza `llm_gateway_candidate_exclusions_total` con los reasons `quality_index`, `unscored` y `quality_gate_relaxed` (mismo vocabulario que el gate paid; sin dimensión nueva).
- No cambia el tier paid ni los backends estáticos/locales. No añade rotación round-robin.
- Tests unitarios (suelo, bypass, ordenación, escalera, degradación, config) e integración de ruta completa (`tests/free_gate_lite.rs`).
- Doc `docs/free-gate-lite.md` y ejemplo en `gateway.yaml.example`.

## Impacto

- Specs afectadas: `gateway` (nuevo requirement «Gate de calidad lite del tier free»).
- Config: retrocompatible — la ausencia de `free_quality_gate` activa defaults (suelo 30, sin exclusión de no puntuados).
- Operativa: la limpieza de excludes zombie en la config viva (`particle-ai/particle-1:free`, `stealth/tinsel-alpha`) queda como tarea aparte, fuera de este change.

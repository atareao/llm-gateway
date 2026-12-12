# PLAN-026 — Exclusión de modelos free del backend CheaperInference

- **Issue:** https://github.com/atareao/llm-gateway/issues/86
- **Change OpenSpec:** `add-cheaperinference-model-exclusions`
- **Fecha:** 2026-12-08

## Objetivo

Permitir excluir modelos concretos de un backend `kind: cheaperinference` por
configuración, para descartar `beam-contributor` (que anuncia `tool-use` pero
rechaza las conversaciones con historial de tool-calls con HTTP 400) y restaurar
el routing del agente que usa `gateway/code`.

## Contexto

- Causa raíz: bug de CheaperInference — `beam-contributor` rechaza
  `assistant.tool_calls` + `role:"tool"` (verificado contra la API en vivo).
- `expand_cheaperinference` (`src/proxy.rs`) ignora `discovery.overrides.exclude`.
- `discovery.overrides.exclude` (`src/config.rs`) es igualdad exacta de id
  (aplicada en `src/classify.rs`) y ya existe: no hace falta cambiar el esquema.
- El `400` no es reintentable (`is_retryable`), por eso no hubo failover a pago.

## Alcance

- Aplicar `discovery.overrides.exclude` en `expand_cheaperinference`.
- Nuevo motivo de exclusión `config_exclude` en `free_gate::reasons`.
- Config de producción: excluir `beam-contributor` en los backends CI.

## Tareas

Ver `openspec/changes/add-cheaperinference-model-exclusions/tasks.md`.

1. Spec (1.1–1.2).
2. TDD (2.1–2.6): RED → GREEN → REFACTOR.
3. Despliegue (3.1–3.3).
4. Cierre (4.1–4.4): PR, docs, archivo del change, archivo del plan.

## Non-goals

- No se toca `is_retryable` ni se añade failover ante `400`.
- No se excluye ningún modelo por defecto en el código.

## Riesgos

- `beam-contributor` podría recibir otro id/cambiar; revisar el catálogo CI si
  reaparece el fallo.
- Cobertura: no había tests de `expand_cheaperinference`; crear un helper puro
  testable además del cableado.

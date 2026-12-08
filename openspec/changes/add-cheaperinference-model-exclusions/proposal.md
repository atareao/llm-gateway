# Change Proposal: Exclusión de modelos por backend dinámico (CheaperInference)

## Why

El backend `kind: cheaperinference` expande su catálogo y filtra por elegibilidad,
pero **no ofrece forma de excluir un modelo concreto por configuración**. Algunos
modelos free de CheaperInference son inservibles en la práctica pese a anunciarlo
en su ficha: `beam-contributor` declara `features: ["reasoning","tool-use",...]`
pero **rechaza cualquier conversación con historial de tool-calls**
(`assistant.tool_calls` + `role:"tool"`) con HTTP 400 `request_rejected`
(«Every route for beam-contributor rejected this request as invalid»), verificado
contra la API en vivo.

Con el gate free dinámico (change `add-dynamic-free-gate`), agotada la cuota free
de OpenRouter la petición salta al free de CI y elige `beam-contributor` (selección
pegajosa). Como un `400` **no es reintentable** (`is_retryable`), no hay failover al
tier de pago y el cliente recibe el 400. El resultado: el agente de opencode que usa
`gateway/code` se rompe.

El gateway **no puede mitigar esto hoy**: `expand_cheaperinference` ignora
`discovery.overrides.exclude` (que sí se aplica a los backends OpenRouter vía
`classify`).

## Objetivo

Permitir excluir modelos concretos de un backend `kind: cheaperinference` por
configuración, reutilizando `discovery.overrides.exclude` (igualdad exacta de id),
y aplicar la exclusión durante la expansión del catálogo CI. En producción se
excluirá `beam-contributor`.

## Alcance

- **Exclusión por id en CI**: `expand_cheaperinference` descarta los modelos cuyo
  `id` figure en `backend.discovery.overrides.exclude`.
- **Contabilidad**: cada modelo descartado por config cuenta con un motivo nuevo
  (`config_exclude`) en las métricas de exclusión, junto a `capabilities`,
  `min_context`, etc.
- **Sin cambios de semántica en OpenRouter**: la exclusión de `openrouter_free`/
  `openrouter_paid` sigue aplicándose en `classify` (ya existía).
- **Config de producción**: añadir `beam-contributor` al `exclude` de los tres
  backends CI (`code`, `architect`, `writer`) en `~/.config/opencode/gateway.yaml`.

## Non-goals

- No se cambia el comportamiento de `is_retryable` ni se añade failover ante `400`.
- No se excluye ningún modelo por defecto en el código (la curación vive en la
  config).
- No se toca el gate de cuota ni el arbitraje de precio.

## Impacto

- `src/proxy.rs` (`expand_cheaperinference`) y `src/free_gate.rs` (motivo nuevo).
- Sin cambios de esquema de config: `discovery.overrides.exclude` ya existe.
- Tests nuevos (no había cobertura de `expand_cheaperinference`).

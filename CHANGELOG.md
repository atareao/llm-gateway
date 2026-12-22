# Changelog
## [0.11.1] - 2026-12-22

### Miscellaneous Tasks

- *(plans)* Archivar PLAN-037 (#115)
## [0.11.0] - 2026-12-22

### Bug Fixes

- *(metrics)* Etiqueta route en llm_gateway_candidate_exclusions_total (#114)

### Documentation

- *(qwen4)* Concurrencia y backpressure local→cloud

### Features

- *(free-gate)* Gate de calidad lite para openrouter_free (#111) (#112)

### Miscellaneous Tasks

- *(openspec)* Archivar add-free-gate-lite + PLAN-036-ARCHIVED (#113)
## [0.10.1] - 2026-12-22

### Other

- V0.11.0 — quality gate paid (#108) + failover 404 free (#105) (#110)
## [0.10.0] - 2026-12-12

### Bug Fixes

- *(free-gate)* Hallazgos de auditoría (precio desconocido excluye, race de gauge, spec de blacklist)
- *(free-gate)* Marca persistente condicionada a capacidad declarada + ajustes de auditoría
- *(proxy)* Blacklist transitoria de modelos dinámicos ante timeout de primer byte y errores de transporte
- *(discovery)* Conservar grupo canónico de pago si el representante está bloqueado (#100)

### Documentation

- *(openspec)* Change add-dynamic-free-gate (issue #83)
- *(openspec)* Criterios globales, min_context 128k y blacklist global en add-dynamic-free-gate (issue #83)
- *(free-gate)* Documentación, ejemplos de config y README
- *(openspec)* Marcar tasks completadas de add-dynamic-free-gate (issue #83)
- *(free-gate)* Follow-ups de auditoría
- *(openspec)* Proposal, tasks y plan del fix de flakiness del gauge (#89)
- *(openspec)* Propuesta add-cheaperinference-model-exclusions (issue #86)
- *(gateway)* Exclusión de modelos por backend CheaperInference (issue #86)
- *(openspec)* Propuesta y plan para blacklist ante timeouts de transporte (#87)
- *(proxy)* Documentar blacklist transitoria ante fallos de transporte (#87)
- *(openspec)* Propuesta y plan para dedup de alias de catálogo (#94)
- *(discovery)* Documentar dedup de alias de catálogo (#94)

### Features

- *(free-gate)* Criterios de elegibilidad globales, tier free y gate por proveedor (issue #83)
- *(free-gate)* Blacklist persistente global y métricas
- *(gateway)* Excluir modelos de cheaperinference vía discovery.overrides.exclude
- *(discovery)* Deduplicar alias de catálogo por canonical_slug
- *(routing)* Aplicar markup de coste por proveedor en la selección (#99)

### Miscellaneous Tasks

- *(openspec)* Archive add-dynamic-free-gate (issue #83)
- *(openspec)* Archivar changes #86 y #89 y sus planes (PLAN-026, PLAN-027)
- *(openspec)* Archivar change #87 y PLAN-028
- *(openspec)* Archivar change #94 y PLAN-029

### Refactor

- *(discovery)* Dedup tras elegibilidad y sticky estable por canonical_slug

### Testing

- *(free-gate)* Tests RED de criterios, prioridad y gate por proveedor
- *(free-gate)* Tests RED de blacklist persistente y métricas
- *(free-gate)* E2e de blacklist persistente
- *(gateway)* Serializar tests del gauge global de blacklist (issue #89)
- *(gateway)* Casos RED para exclusión de modelos en cheaperinference
- *(gateway)* Aislar caso sin exclusión de la métrica global
- *(gateway)* Cubrir escenarios 3-4 de la spec (aislamiento por backend y coincidencia exacta)
- *(proxy)* Cubrir SendError::Transport, backend estático y env var sin carrera (#87)
## [0.9.0] - 2026-12-07

### Bug Fixes

- *(budget)* Hallazgos de auditoría (snapshot tmp, métricas de degrade, tier static)

### Documentation

- *(openspec)* Change add-budget-watchdog (issue #80)
- *(budget)* Documentación de watchdog y notificaciones

### Features

- *(budget)* Watchdog de presupuesto diario con degrade opcional
- *(notifications)* Notificaciones de escritorio de eventos

### Miscellaneous Tasks

- *(openspec)* Archive add-budget-watchdog (issue #80)

### Testing

- *(budget)* Tests RED de watchdog y notificaciones
- *(notifications)* Tests RED de eventos de notificación
## [0.8.0] - 2026-12-07

### Documentation

- Documentación del proveedor y ejemplo de config

### Features

- *(providers)* Trait Provider + proveedores OpenRouter y CheaperInference
- *(proxy)* Arbitraje de precio por identidad canónica en expand_backends

### Miscellaneous Tasks

- *(openspec)* Archive add-cheaperinference-provider (issue #77)
- *(openspec)* Archive add-cheaperinference-provider (issue #77)

### Testing

- Suite providers/cheaperinference/arbitraje + regresión de rutas
## [0.7.0] - 2026-12-07

### Features

- *(observability)* Distinguir upstream_error en respuestas no reintentables

### Miscellaneous Tasks

- *(plans)* Archivar PLAN-025 (upstream_error, PR #74)
## [0.6.2] - 2026-12-06

### Bug Fixes

- *(gateway)* Límite de cuerpo configurable en /v1/chat/completions

### Documentation

- *(llama)* Alertas por inactividad y contexto de nemotron a 96k
- *(llama)* Nemotron a 96k y model_stuck por inactividad
- *(llama)* Nemotron a 96k y model_stuck sin reformatear
- *(llama)* Sathi 1.26 con provider openai legacy_ollama
## [0.6.1] - 2026-12-05

### Documentation

- *(local)* Backend local sobre llama-swap y plan del cambio (#57)
- *(local)* Retirada de Ollama con embeddings dedicados (#58)
- Alertas de llama-swap (PLAN-023) y archivo de planes cerrados
- Ruta correcta de las unidades de alertas

### Miscellaneous Tasks

- *(openspec)* Archivar retire-ollama-phase2 y cerrar PLAN-022 (#58)
- Archivar PLAN-023 (alertas llama-swap)
- Corregir PLAN-023 archivado
## [0.6.0] - 2026-12-05

### Bug Fixes

- *(discovery)* Timeout total en el fetch del catálogo
- *(discovery)* Evita refrescos del catálogo concurrentes
- *(telemetry)* Instala el MeterProvider global antes de publicarlo
- *(discovery)* Actualiza el gauge de blacklist al purgar expirados
- *(proxy)* Interpreta Retry-After como fecha HTTP
- *(proxy)* No blacklistear por Retry-After pasado y acotar el cooldown
- *(discovery)* Evita tareas de refresco redundantes en el catálogo
- *(observability)* Endurece StreamUsage y cierra hallazgos de auditoría (#39)
- *(observability)* Retiene snapshot ante precio no parseable en gateway_catalog (#39)
- *(observability)* Emite gateway_requests solo al fin real del stream (#39)
- *(discovery)* Gate cuota free usa SystemTime para sobrevivir suspend/resume (Issue #47) (#48)
- *(proxy)* Reintentar 403 en tier free y blacklistear el modelo (#54)

### Documentation

- *(sdd)* Propuesta OpenSpec y PLAN-008 para rutas dinámicas OpenRouter free (#31)
- *(openrouter-free)* Rutas dinámicas free por perfil (#31)
- *(sdd)* Archiva change add-openrouter-free-routing y PLAN-008 (#31)
- *(plans)* Archiva PLAN-007 tras integrar ruta localai (#29)
- *(openspec)* Ledger de precios, selecciones y resultados en OpenObserve (#39)
- *(openspec)* Propone gate de cuota free de OpenRouter (#37)
- *(openspec)* Respaldo de pago dinámico en el gate de cuota free (#37)
- *(observability)* Corrige comentario del centinela SSE (DATA vacío en h2) (#39)
- *(observability)* Limitaciones de emisión del ledger en streaming (#39)
- *(observability)* Guía del ledger con eventos, retención y consultas (#39)
- *(openspec)* Anota 6.4 parcial y caveat del join request-selección (#39)
- *(plans)* PLAN-011 implementado y auditado, PR #40 a review (#39)
- *(otlp-stream-name)* Document OTLP stream-name header feature
- *(plans)* Archivar el plan del dashboard como PLAN-016 (#45)
- *(openspec)* Cerrar tareas 5.1–5.3 de selección pegajosa (#46)
- *(plans)* Archivar PLAN-015 selección pegajosa del tier free
- *(openspec)* Aplicar delta sticky-free-selection a la spec principal
- *(openspec)* Archivar change sticky-free-selection (2026-12-04)
- *(openspec)* Archivar change sticky-free-selection y aplicar delta a spec principal
- *(openspec)* Archivar change quota-gate-clock-hygiene

### Features

- *(routing)* Añadir ruta dedicada localai (upstream LocalAI :9090)
- *(routing)* Activar warmup en la ruta localai y retirarlo de local-dime
- *(config)* Backend kind openrouter_free, profile y discovery
- *(discovery)* Catálogo free de OpenRouter con caché TTL y refresco
- *(classify)* Clasificación de modelos free por perfil
- *(routing)* Expansión dinámica, blacklist global y list_models
- *(metrics)* Métricas llm_gateway_discovery_* (#31)
- *(quota)* Gate global de cuota free y respaldo de pago dinámico (#37)
- *(observability)* Extrae usage de respuestas y chunks finales (#39)
- *(observability)* Emite gateway_catalog con dedup y blend (#39)
- *(observability)* Emite gateway_selection en cambios de modelo (#39)
- *(observability)* Emite gateway_requests con coste y usage (#39)
- *(observability)* Métricas de tokens, coste y selección (#39)
- *(observability)* Bloque observability y opt-out de eventos (#39)
- *(telemetry)* Cabecera stream-name en exportadores OTLP
- Add PLAN.md and update proxy.rs for OpenObserve dashboard fix
- *(discovery)* Selección pegajosa del tier free con rotación opt-in (#44)

### Miscellaneous Tasks

- *(repo)* Ignora HANDOFF.md y limpia artefactos accidentales
- *(observability)* Integra el gate de cuota free (#37) como base del ledger (#39)
- *(observability)* Marca tareas del grupo 6 y cierra E2E local (#39)
- *(openspec)* Archive add-observability-ledger y add-openrouter-free-quota-guard (#39, #37)
- *(plans)* Archiva PLAN-010 y PLAN-011 (#39, #37)
- Archive completed plans PLAN-012 to PLAN-014

### Refactor

- *(routing)* Cierra follow-ups de rutas dinámicas OpenRouter free
- *(discovery)* Higiene temporal del gate de cuota free (#50)
- *(proxy)* Helper determinista de cuota y retirada de API sin uso (#52)

### Testing

- *(e2e)* Verificación local end-to-end de rutas dinámicas (#31)
- *(e2e)* Cierra verificación end-to-end de rutas dinámicas (#31)
- *(quota)* Marca tareas 1-4 del gate de cuota free (#37)
- *(quota)* Cierra la verificación E2E del gate de cuota free (#37)
- *(observability)* Parseo de usage y include_usage para el ledger (#39)
- *(observability)* Marca tareas 1.1-1.3 del ledger de observabilidad (#39)
- *(observability)* Transiciones de precios para gateway_catalog (#39)
- *(observability)* Marca tareas 2.1-2.3 del ledger (#39)
- *(observability)* Transiciones de selección para gateway_selection (#39)
- *(observability)* Marca tareas 3.1-3.2 del ledger (#39)
- *(observability)* Contrato y fallo de exportador para gateway_requests (#39)
- *(observability)* Marca tareas 4.1-4.3 del ledger (#39)
- *(observability)* Cubre streaming sin usage y streaming con failover (#39)
- *(observability)* Contrato de métricas del ledger (#39)
- *(observability)* Marca tareas 5.1-5.2 del ledger (#39)
- *(observability)* Opt-out de eventos del ledger (#39)
## [0.5.0] - 2026-11-17

### Documentation

- Alinea README con el failover post-respuesta sin tool_calls (#21)
- *(openspec)* Propone add-otlp-observability y PLAN-006 (#25)
- *(openspec)* Archiva add-otlp-observability y PLAN-006 (#25)

### Features

- *(observability)* Exporta métricas, logs y trazas por OTLP a OpenObserve (#25)
## [0.4.0] - 2026-11-13

### Documentation

- *(openspec)* Propuesta y plan para failover ante respuesta sin tool_calls (#21)
- Documenta el failover sin tool_calls (#21)
- *(openspec)* Archiva add-toolcall-failover (#21)

### Features

- *(proxy)* Failover cuando la respuesta no trae tool_calls (#21)
## [0.3.3] - 2026-11-07

### Documentation

- *(release)* Documenta release-automation y publish-crate + badge/install (#17)
- *(plans)* Archiva PLAN-004 (#18)
## [0.3.2] - 2026-11-07

### Miscellaneous Tasks

- *(publish)* Renombra el paquete a llm-gateway-rs y añade metadata para crates.io (#15)
## [0.3.1] - 2026-11-07

### Miscellaneous Tasks

- *(release)* Automatiza versionado y publicación (vampus + git-cliff + Actions) (#12)
- *(release)* Workflow único sin GH_PAT (#13)
## [0.3.0] - 2026-11-07

### Documentation

- *(warmup)* Marcar tarea 5.1 verificada con Ollama real (#9)

### Features

- *(warmup)* Keep-alive de backends con prewarm y heartbeat (#8)
- *(warmup)* Hardening del keep-alive (#10)
## [0.2.0] - 2026-11-02

### Documentation

- *(openspec)* Documentar y archivar add-non-stream-default-timeout
- *(openspec)* Propone fix-flaky-dead-backend-tests
- *(openspec)* Archiva fix-flaky-dead-backend-tests
- *(openspec)* Propone add-observability
- *(openspec)* Archiva add-observability

### Features

- *(proxy)* Timeout total por defecto (120 s) en peticiones no-stream
- *(observability)* Métricas Prometheus, logs correlacionados y x-request-id

### Miscellaneous Tasks

- *(openspec)* Marca la tarea de PR como completada

### Testing

- *(proxy)* Cubrir timeout por defecto en no-stream y de primer byte
- *(harness)* Elimina la carrera de puertos en dead_backend
## [0.1.0] - 2026-10-31

### Bug Fixes

- *(gateway)* Timeout de primer byte en streaming y test de corte a mitad de stream

### Documentation

- *(gateway)* Cambia la config de rutas de TOML a YAML (serde-saphyr)
- *(gateway)* Archiva el change add-llm-gateway y consolida la spec

### Features

- *(gateway)* Config YAML de rutas con validación (TDD rojo-verde)
- *(gateway)* Endpoint /v1/chat/completions no-streaming con reescritura de model (TDD)
- *(gateway)* Failover antes del primer token con cabecera x-gateway-backend (TDD)
- *(gateway)* Streaming SSE y endpoints /v1/models y /healthz (TDD)
- *(gateway)* Secretos por entorno, integración, refactor y docs (TDD)

### Miscellaneous Tasks

- Scaffold del repo y change OpenSpec add-llm-gateway
- Añade LICENSE MIT, README y andamiaje Git Flow + CI

### Testing

- *(gateway)* Verificación e2e con Ollama real y failover

# PLAN-016 — Dashboard «LLM Gateway — Nemotron» vacío

> **Estado:** cerrado el 2026-12-01. El dashboard se recreó por API (nuevo ID `7533412240611868672`, 6 paneles verificados con datos). Se archivó el 2026-12-03 al mover el plan de la raíz a `plans/`. Lecciones: el problema era el renderizado/time-range del dashboard v8, no la ausencia de datos ni el export OTLP.

## PROBLEMA
El dashboard "LLM Gateway — Nemotron" (ID 7533258695396818944) en OpenObserve muestra paneles vacíos aunque los datos existen y las queries SQL devuelven resultados correctos por API. Las 6 queries del dashboard devuelven filas completas cuando se ejecutan manualmente.

## RAÍZ PROBABLE
No es ausencia de datos, sino un problema de renderizado UI / configuración de time-range en el dashboard v8, o el dashboard necesita recreación/refresh tras cambios de configuración OTLP. Verificado:
- API `/api/default/_search` con todas las 6 SQLs devuelve datos (size=0 y size=50) ✓
- Datos: últimos eventos 2026-12-01 05:59 UTC (ahora mismo) ✓  
- 136 eventos request en la última hora ✓  
- Dashboard defaultDatetimeDuration = 24h ✓
- Sin errores en logs del servidor OpenObserve ✓
- Panel structure idéntica a dashboard Gitea (que funciona) ✓

## TAREAS TÉCNICAS
1. **Recrear dashboard via API OpenObserve**: POST /api/default/dashboards con definición v8 limpia que asegure que los paneles rendericen correctamente.
2. **Verificar queries post-recreación**: ejecutar las 6 SQLs del dashboard tras recreación y confirmar filas > 0.
3. **Instrucciones al usuario**: resetear tiempo en UI, actualizar navegador, o login/logout si es necesario.
4. **Confirmar pipeline OTLP**: ya verificado — `stream_name: llm_gateway` header añadido, credenciales root OK, eventos request con fields route/outcome/model_id/tokens_in/tokens_out/latency_ms/failover/cost_usd ✓.

## ENTREGABLES
- `PLAN.md` creado en raíz proyecto con plan anterior.
- Dashboard OpenObserve recreado/actualizado y verificado.
- Instrucción breve al usuario para refrescar vista.

## CONTEXTO ADICIONAL
- Gateway Rust backend emite eventos `request` tipo `event_type=request` con fields: route, outcome, model_id, tokens_in, tokens_out, latency_ms, failover, cost_usd
- OTLP exporter config: `stream_name: llm_gateway`, `endpoint`, `username`, `token_env`, `service_name: llm-gateway` — todo correcto.
- Credenciales de lectura OpenObserve: usuario atareao@atareao.es / password qyVFcSxVQ52AaG%kSx (role root/admin).
- Dashboard creado el 2026-11-30 vía API, 6 paneles, defaultDatetimeDuration 24h.
# Design: sticky-free-selection

## Context

Ver `proposal.md` — Why. El estado actual relevante:

- `Registry::expand(route, backend)` obtiene el catálogo cacheado y delega en `expand_free` o `expand_paid`.
- `expand_free` clasifica, excluye blacklist y rota `candidates` con un `AtomicUsize` por `DynamicBackend`.
- `expand_paid` ya mantiene una selección pegajosa por `(route, backend)` en `paid_selections`.
- El contrato `gateway_selection` es hoy exclusivo del tier de pago; no se toca en este cambio.

## Goals / Non-Goals

**Goals**
- Selección estable por defecto en `openrouter_free`: mismo primer candidato entre peticiones mientras sea elegible.
- Rotación opt-in sin romper el motor de failover ni la blacklist existentes.
- Estado mínimo y sin persistencia.

**Non-Goals**
- No se añade `gateway_selection` para el tier free (se observa vía `gateway_requests.model_id`).
- No se añade histéresis de precio ni cadencia de reselección al free (no hay precio que comparar).
- No se cambia el tier de pago ni su contrato.
- No se persiste el estado entre reinicios.

## Decisions

1. **Estado separado del de pago: `free_selections: RwLock<HashMap<(usize, usize), String>>`.**
   - Rationale: el free solo necesita recordar el modelo elegido; reutilizar `PaidSelection` (con `blend` y `chosen_at`) añadiría campos sin uso y acoplaría dos políticas distintas.
   - Alternativa descartada: generalizar `PaidSelection` con un enum de política; más complejo para el mismo resultado.

2. **Firma `expand_free(route, backend, entry, catalog)` y `expand` pasa los índices.**
   - Rationale: la clave del estado es `(route, backend)`, igual que en pago. `expand` ya recibe ambos índices.

3. **Pegajoso = primer modelo elegible de la clasificación, no "el más barato".**
   - Rationale: `classify` ya codifica la preferencia del perfil (razonamiento, coder, general). Mantener el primero respeta esa decisión y evita introducir un segundo criterio.
   - Alternativa descartada: mantener el último modelo usado globalmente; mezclaría perfiles.

4. **Cambio de pegajoso solo por inelegibilidad (blacklist o baja del catálogo).**
   - Rationale: máxima estabilidad; el refresco del catálogo no debe cambiar el modelo por sí solo.
   - Alternativa descartada: reselección periódica del free; añade varianza sin una métrica de calidad objetiva.

5. **Rotación opt-in con `discovery.rotation` (default `false`).**
   - Rationale: conserva el modo antiguo para cargas batch o pruebas de catálogo sin duplicar código; el default prioriza consistencia.
   - Alternativa descartada: eliminar la rotación por completo; perdería el caso de uso de reparto de carga.

6. **Sin evento `gateway_selection` para free.**
   - Rationale: el contrato actual está definido para pago y sus precios/gauge; el free se puede verificar con `gateway_requests.model_id`. Añadirlo sería un cambio de contrato aparte.
   - Alternativa descartada: emitir `selection` con `pin=0`; contamina el gauge de precio y el vocabulario `cheaper`.

## Risks / Trade-offs

- **[Un solo modelo free puede agotar su rate limit de proveedor]** → La blacklist + failover siguen actuando: si el pegajoso devuelve `429`/`5xx`, se marca y la siguiente expansión pasa al siguiente elegible.
- **[El "mejor" modelo free puede ser peor que otro para una tarea concreta]** → Es una decisión de estabilidad; el operador puede ajustar `overrides.include`/`exclude` o activar `rotation: true`.
- **[Cambio de comportamiento por defecto]** → Se marca **BREAKING** en el proposal; se documenta la migración (`rotation: true`) y se actualiza `gateway.yaml.example`.
- **[Estado no persistente]** → Tras reiniciar se elige de nuevo el primer elegible; es determinista y aceptable.

## Migration Plan

1. Desplegar el binario y reiniciar `llm-gateway`.
2. Verificar en `/metrics` y en los eventos `gateway_requests` que `model_id` se mantiene estable por ruta.
3. Rollback: volver al binario anterior o declarar `discovery.rotation: true` y reiniciar (no requiere recompilar).
4. Sin migración de datos ni cambios de esquema.

## Open Questions

Ninguna bloqueante. Futuro: valorar un `free_reselect_interval` o un evento `gateway_selection` para free si se necesita rotación controlada o auditoría de cambios.

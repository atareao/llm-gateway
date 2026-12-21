# Failover ante 404 en tier free

## Qué es

Condición de failover **antes del primer byte** que solo aplica en backends del tier **free** (`openrouter_free`):
si la petición recibe un `404` (Not Found) y el backend es free, se considera **intento reintentable** y el gateway prueba el siguiente backend de la cadena. Antes, un `404` del proveedor free (p. ej. Nvidia devolviendo `{"status":404,"title":"Not Found","detail":"Function id '...' version 'null': Specified function in account '...' is not found"}` con `provider_name: "Nvidia"`) se trataba como error de cliente no reintentable y se devolvía al cliente, sin pasar al tier de pago, a CheaperInference ni al fallback estático. Como el modelo tampoco entra en blacklist, el discovery lo sigue eligiendo: es un dead-end fatal que deja inservibles las rutas `architect`, `code` y `writer`, que responden 404 en todas las peticiones.

Motivación: Asegurar que las rutas dependientes de backends free no fallen inmediatamente por modelos rotos o endpoints inexistentes, permitiendo el failover a backends de pago o estáticos.

Change OpenSpec: `openspec/changes/fix-404-failover-free-tier/`.

## Ficheros implicados

- `src/proxy.rs` — `is_retryable`, `blacklist_if_needed`, `route_with_failover`.
- `tests/dynamic_routing.rs` — 3 tests de integración.

## Cómo funciona

1. **Condición de reintento**: `is_retryable(status, free_tier)` devuelve `true` si `status == 429 || status.is_server_error() || (free_tier && (403 || 404))`.
2. **Identificación de tier**: El `free_tier` se extrae de `Candidate::free_tier` (solo `true` para `BackendKind::OpenrouterFree`).
3. **Failover**: En `route_with_failover`, el guard `Ok(response) if is_retryable(response.status(), candidate.free_tier)` permite que un 404 de un candidato free continúe con el siguiente backend.
4. **Blacklist**: `blacklist_if_needed` recibe `free_tier` y, con 404 en free, marca el modelo en la blacklist global con el cooldown configurado (igual que 429/5xx/403) para evitar reintentos innecesarios.

## Casos en que aplica / no aplica

- **Aplica**: Solo a backends `openrouter_free`.
- **No aplica**: 404 de backends de pago (`openrouter_paid`) o estáticos (se devuelve al cliente). 401 (indica error de auth, no indisponibilidad) tampoco se reintenta.

## Métricas

`llm_gateway_backend_attempts_total{result="retryable_status"}` cuenta los 404 descartados; `llm_gateway_failover_total{route}` sube cuando hubo más de un intento; el modelo 404 se refleja en `llm_gateway_discovery_blacklist`.

## Decisión de diseño

El 404 se trata como reintentable solo en free porque en proveedores free suele indicar un modelo o endpoint roto, no un error de autenticación. Restringirlo a free evita enmascarar errores de proveedores de pago/estáticos. La blacklist previene reintentos repetitivos de modelos fallidos.

## Follow-ups

- Valorar un cooldown específico para 404 igual que el de 429/5xx/403.
- Emitir un evento de ledger dedicado cuando el 404 provoca failover.
- Considerar diferenciación entre 404 "modelo no encontrado" vs 404 "endpoint rota" en futuros cambios.
# Failover ante 403 en tier free

## Qué es

Condición de failover **antes del primer byte** que solo aplica en backends del tier **free** (`openrouter_free`):
si la petición recibe un `403` (Forbidden) y el backend es free, se considera **intento reintentable** y el gateway prueba el siguiente backend de la cadena. Antes, un `403 "This model is not available in your region"` de un proveedor free se devolvía al cliente sin pasar al tier de pago ni al fallback estático, dejando inservibles las rutas cuyo primer backend es free (p. ej. `writer`).

Motivación: Asegurar que las rutas dependientes de backends free no fallen inmediatamente por indisponibilidad regional (403), permitiendo el failover a backends de pago o estáticos.

Change OpenSpec: `openspec/changes/fix-403-failover-free-tier/`.

## Ficheros implicados

- `src/proxy.rs` — `is_retryable`, `blacklist_if_needed`, `route_with_failover`.
- `tests/dynamic_routing.rs` — 3 tests de integración.

## Cómo funciona

1. **Condición de reintento**: `is_retryable(status, free_tier)` devuelve `true` si `status == 429 || status.is_server_error() || (free_tier && status == 403)`.
2. **Identificación de tier**: El `free_tier` se extrae de `Candidate::free_tier` (solo `true` para `BackendKind::OpenrouterFree`).
3. **Failover**: En `route_with_failover`, el guard `Ok(response) if is_retryable(response.status(), candidate.free_tier)` permite que un 403 de un candidato free continúe con el siguiente backend.
4. **Blacklist**: `blacklist_if_needed` recibe `free_tier` y, con 403 en free, marca el modelo en la blacklist global con el cooldown configurado (igual que 429/5xx) para evitar reintentos innecesarios.

## Casos en que aplica / no aplica

- **Aplica**: Solo a backends `openrouter_free`.
- **No aplica**: 403 de backends de pago (`openrouter_paid`) o estáticos (se devuelve al cliente). 401/404 (indican configuración/auth, no indisponibilidad regional).

## Métricas

`llm_gateway_backend_attempts_total{result="retryable_status"}` cuenta los 403 descartados; `llm_gateway_failover_total{route}` sube cuando hubo más de un intento; el modelo 403 se refleja en `llm_gateway_discovery_blacklist`.

## Decisión de diseño

El 403 se trata como reintentable solo en free porque en proveedores free suele significar indisponibilidad regional, no un error de autenticación. Restringirlo a free evita enmascarar errores de auth de backends de pago/estáticos. La blacklist previene reintentos repetitivos.

## Follow-ups

- Valorar un cooldown específico más corto para 403 que para 429/5xx.
- Emitir un evento de ledger dedicado cuando el 403 provoca failover.
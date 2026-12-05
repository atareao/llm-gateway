# Change Proposal: Fix 403 Failover for Free Tier

## Why

El failover antes del primer byte solo reintentaba en HTTP `429` y `5xx`. Cuando un proveedor del tier free de OpenRouter (p. ej. Stealth) devuelve `403 "This model is not available in your region"`, el gateway lo trataba como error de cliente no reintentable y lo devolvía al cliente, sin pasar al tier de pago ni al fallback estático. Esto dejaba inservibles las rutas cuyo primer backend es `openrouter_free` (por ejemplo `writer`), que quedaban respondiendo 403 en todas las peticiones.

## What Changes

- `is_retryable(status, free_tier)` pasa a devolver `true` también para `403` cuando `free_tier == true` (`429 || 5xx || (free_tier && 403)`).
- `blacklist_if_needed` recibe `free_tier` y marca el modelo en la blacklist global ante un `403` del tier free (mismo cooldown que `429`/`5xx`), para no reintentarlo en cada petición.
- Los backends de pago (`openrouter_paid`) y los estáticos NO cambian: un `403` suyo se sigue devolviendo al cliente sin failover.
- Tests: 4 unit tests de `is_retryable` y 3 tests de integración en `tests/dynamic_routing.rs` (free 403 → fallback estático, free 403 blacklistea el modelo, estático 403 no hace failover).
- Doc: `docs/403-failover-free-tier.md`.

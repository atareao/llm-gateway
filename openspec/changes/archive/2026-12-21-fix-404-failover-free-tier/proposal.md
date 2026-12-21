# Change Proposal: Fix 404 Failover for Free Tier

## Why

El failover antes del primer byte reintenta en HTTP `429`, `5xx` y un `403` del tier free, pero NO en `404`. Cuando un endpoint del tier free de OpenRouter está roto del lado del proveedor, OpenRouter responde `404` (p. ej. Nvidia devuelve `{"status":404,"title":"Not Found","detail":"Function id '...' version 'null': Specified function in account '...' is not found"}` con `provider_name: "Nvidia"`). El gateway lo trata como error de cliente no reintentable y lo devuelve al cliente, sin pasar al tier de pago, a CheaperInference ni al fallback estático. Como el modelo tampoco entra en blacklist, el discovery lo sigue eligiendo: es un dead-end fatal que deja inservibles las rutas `architect`, `code` y `writer`, que responden 404 en todas las peticiones.

## What Changes

- `is_retryable(status, free_tier)` pasa a devolver `true` también para `404` cuando `free_tier == true` (`429 || 5xx || (free_tier && (403 || 404))`).
- `blacklist_if_needed` marca el modelo en la blacklist global ante un `404` del tier free (mismo cooldown que `429`/`5xx`/`403`), para no reintentarlo en cada petición.
- Los backends de pago (`openrouter_paid`) y los estáticos NO cambian: un `404` suyo se sigue devolviendo al cliente sin failover.
- Tests: unit tests de `is_retryable` para 404 free/paid y tests de integración en `tests/dynamic_routing.rs` (free 404 → fallback estático, free 404 blacklistea el modelo, estático/paid 404 no hace failover).
- Doc: `docs/404-failover-free-tier.md`.
# Change Proposal: blacklist transitoria ante first_byte_timeout y errores de transporte

## Why

Un modelo dinámico (free o pago) que **siempre** expira (`first_byte_timeout`) o da **error de transporte** nunca entra en la blacklist transitoria global. `blacklist_if_needed` (`src/proxy.rs:1111`) solo marca ante respuestas con status (`429`/`5xx`/`403`-free) o `Retry-After`. El camino de fallo de envío — la rama `Err(SendError)` del bucle de candidatos (`src/proxy.rs:1690-1708`) — solo registra métrica y loguea «backend inalcanzable», sin marcar el modelo.

Consecuencia observada (2026-12-08): `particle-ai/particle-1:free` (OpenRouter free) está muerto y era candidato **pegajoso** de las rutas `code`/`architect`/`writer`; cada petición esperaba 5 s (`timeout_ms: 5000`) antes de failover y la selección pegajosa no se movía de él, produciendo vaivén de modelos entre proveedores.

Issue: #87. Relacionado: #83, #77, #86.

## Objetivo

Que un intento contra un **candidato dinámico** (`candidate.dynamic_cooldown == Some(_)`) que termine en `SendError::Transport` o `SendError::FirstByteTimeout` marque el modelo en la blacklist **transitoria** con el cooldown configurado, de modo que la selección pegajosa y `order_by_preference` lo aparten solos y se recupere al expirar el cooldown (no es blacklist permanente).

## Alcance

- `src/proxy.rs`: en la rama `Err(err)` (~línea 1690), si el candidato es dinámico y el error es `Transport` o `FirstByteTimeout`, llamar a `state.discovery.blacklist().mark(&candidate.model, cooldown)` con el cooldown del candidato, más un `tracing::warn!` con modelo y cooldown.
- Reutilizar `Blacklist::mark` (`src/discovery.rs:996`) y `candidate.dynamic_cooldown`. Sin config nueva.
- Gate por `dynamic_cooldown` (no por `free_tier`): aplica a dinámicos free y de pago.

## Non-goals

- No blacklistear backends estáticos (sin `dynamic_cooldown`).
- No introducir blacklist permanente.
- No cambiar `is_retryable` ni la lógica de blacklist por status existente.
- No añadir etiquetas nuevas a las métricas Prometheus.

## Impacto

Solo `src/proxy.rs` (y tests asociados en `tests/failover.rs`).
---
# PLAN-028 — Blacklist transitoria de modelos dinámicos ante first_byte_timeout y errores de transporte

- Issue: #87
- Change OpenSpec: `openspec/changes/blacklist-transport-timeouts`
- Fecha: 2026-12-08
- Rama: `fix/blacklist-transport-timeouts` (desde `development`)

## Problema

Un modelo dinámico (free o pago) que **siempre** expira (`first_byte_timeout`) o da **error de transporte** nunca entra en la blacklist transitoria. `blacklist_if_needed` (`src/proxy.rs:1111`) solo marca ante respuestas con status (`429/5xx/403-free`) o `Retry-After`; el camino de fallo de envío (`Err(SendError)` en `src/proxy.rs:1690-1708`) solo registra métrica y loguea «backend inalcanzable», sin marcar el modelo.

Consecuencia: la selección pegajosa y `order_by_preference` siguen eligiendo el modelo muerto (`particle-ai/particle-1:free`), esperando el `timeout_ms` completo en cada petición antes de hacer failover, y el agente ve modelos alternándose entre proveedores.

## Objetivo

Cuando un intento contra un **candidato dinámico** (`candidate.dynamic_cooldown == Some(_)`) termine en `SendError::Transport` o `SendError::FirstByteTimeout`, marcar el modelo en la blacklist **transitoria** global con el cooldown configurado del candidato, para que la selección pegajosa y `order_by_preference` lo aparten solos y se recupere al expirar el cooldown (no es blacklist permanente).

## Alcance

- `src/proxy.rs`: en la rama `Err(err)` del bucle de candidatos (~línea 1690), cuando el candidato sea dinámico y el error sea `Transport` o `FirstByteTimeout`, llamar a `state.discovery.blacklist().mark(&candidate.model, cooldown)` con el cooldown del candidato, y loguear el motivo.
- Reutilizar `Blacklist::mark` (`src/discovery.rs:996`) y el `candidate.dynamic_cooldown` ya existente. Sin config nueva.
- Aplicar a dinámicos free **y** de pago (gate por `dynamic_cooldown`, no por `free_tier`).

## Non-goals

- No blacklistear backends estáticos (sin `dynamic_cooldown`).
- No introducir blacklist permanente.
- No cambiar `is_retryable` ni la lógica de blacklist por status existente.
- No añadir etiquetas nuevas a las métricas Prometheus.

## Tareas (TDD)

### RED
- [ ] Test de integración en `tests/failover.rs` (o nuevo): un backend dinámico que solo devuelve timeouts/errores de transporte es apartado en la segunda petición (no se vuelve a elegir hasta expirar el cooldown).
- [ ] Test unitario en `src/discovery.rs` (si aplica al cooldown) o en el punto de marcado.

### GREEN
- [ ] Marcar el modelo dinámico en la rama `Err(SendError)` de `src/proxy.rs`.
- [ ] Log `tracing::warn!` con modelo y cooldown.

### Verificación
- [ ] `cargo test`
- [ ] `cargo test --test free_gate -- --test-threads=2`
- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`

### Cierre
- [ ] PR a `development` (gitmoji: 🐛 fix).
- [ ] `openspec archive blacklist-transport-timeouts`.
- [ ] Renombrar este plan a `plans/PLAN-028-ARCHIVED.md`.
---
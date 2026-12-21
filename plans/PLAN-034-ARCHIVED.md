# PLAN-034: Failover en 404 del tier free dinámico

## Estado
**Archivado** (2026-12-21) — implementado y fusionado en `development` vía PR #106 (squash `f0821ca`); issue #105 cerrado. Tests 620/0, clippy/fmt limpios, `@rust-reviewer` APROBADO. Change OpenSpec archivado.

## Issue de entrada
- GitHub: #105 (`🐛 fix(routing): failover en 404 del tier free dinámico`)

## Contexto
- Las rutas `architect`, `code` y `writer` encadenan: `openrouter_free` (discovery dinámico) → `openrouter_paid` → `cheaperinference` → estático `deepseek/deepseek-v4.1-flash`.
- `is_retryable(status, free_tier)` en `src/proxy.rs` reintenta `429`, `5xx` y `403` (403 solo en tier free). El **404 está excluido a propósito**, así que un 404 de un candidato free se devuelve al cliente sin failover.
- Diagnóstico reproducido: `nvidia/nemotron-3-ultra-550b-a55b:free` devuelve 404 con `provider_name: "Nvidia"` y detalle `Function id '...' version 'null': Specified function in account '...' is not found` — endpoint free roto del lado del proveedor. Al no ser reintentable ni entrar en blacklist, es un dead-end fatal para las rutas free.
- Change OpenSpec previo relacionado: `fix-403-failover-free-tier` (mismo patrón para 403 en free).

## Objetivos
1. [ ] Hacer reintentable el **404 SOLO en tier free dinámico** (`kind: openrouter_free`), junto al 403, para disparar failover al siguiente backend.
2. [ ] Mantener el comportamiento actual para `openrouter_paid` y backends estáticos: un 404 NO se reintenta ni se enmascara (indica mala config/`model` inexistente).
3. [ ] Marcar en la blacklist de discovery el modelo que devuelve 404 en free, con el cooldown configurado (`blacklist_cooldown_ms`), para no volver a elegirlo.
4. [ ] Cubrir con tests de integración: failover por 404 en free (pasa al siguiente backend) y no-failover por 404 en paid/estático.
5. [ ] Emitir/countear el 404 descartado como reintentable en las métricas (`llm_gateway_backend_attempts_total{result="retryable_status"}`) igual que el 403.

## Alcance / No-objetivos
- **En alcance**: `src/proxy.rs` (`is_retryable`, `blacklist_if_needed`, `route_with_failover`), tests en `tests/dynamic_routing.rs`, doc `docs/404-failover-free-tier.md`.
- **Fuera de alcance**: cambiar la política del 403; refactor del discovery; health dinámico de endpoints (`status < 0`) más allá de la blacklist por 404 — si se quiere, será otro issue.

## Ficheros implicados
- `src/proxy.rs` — `is_retryable`, `blacklist_if_needed`, `route_with_failover`.
- `tests/dynamic_routing.rs` — tests de integración de failover.
- `docs/404-failover-free-tier.md` — documentación de la feature.

## Tareas (TDD)
1. [ ] RED: tests de integración que exijan failover por 404 en free y no-failover por 404 en paid/estático (`cargo test`).
2. [ ] GREEN: extender `is_retryable` para aceptar 404 en `free_tier == true`; extender `blacklist_if_needed` para marcar el modelo en 404 free (`cargo test` + `cargo check`).
3. [ ] REFACTOR: `cargo clippy -- -D warnings` y `cargo fmt --check`; revisar idiomatismo.
4. [ ] Docs: crear `docs/404-failover-free-tier.md` (qué es, ficheros, cómo funciona, casos que aplica/no aplica, métricas, follow-ups).
5. [ ] Auditoría: `@rust-reviewer` sobre el diff.
6. [ ] Archivar: renombrar a `plans/PLAN-034-ARCHIVED.md` al cerrar.

## Riesgos / Preguntas abiertas
- ¿Un 404 en free podría deberse a un `model` mal elegido por el usuario en vez de endpoint caído? En free dinámico el id lo elige el discovery, por lo que se asume indisponibilidad; validar en los tests.
- Cooldown del 404: ¿el mismo que 429/5xx o específico? (mismo follow-up que para el 403).
# PLAN-020: Failover de 403 en tier free (Issue pendiente de crear)

## Contexto
El failover antes del primer byte solo reintentaba en `429` y `5xx`. Un `403 "This model is not available in your region"` de un proveedor del tier free de OpenRouter (p. ej. Stealth) se devolvía al cliente sin failover, dejando inservible la ruta `writer` (su primer backend es `openrouter_free`) con 403 en todas las peticiones.

## Objetivo
Tratar un `403` como reintentable **solo** en backends `openrouter_free`, de modo que la ruta haga failover al tier de pago o al fallback estático, y blacklistear el modelo 403 para no reincidir en cada petición.

## Alcance
- `src/proxy.rs`: `is_retryable(status, free_tier)` (nuevo parámetro), `blacklist_if_needed` (nuevo parámetro `free_tier`), `route_with_failover` (pasa `candidate.free_tier`).
- `tests/dynamic_routing.rs`: 3 tests de integración.
- `docs/403-failover-free-tier.md`.
- Change OpenSpec `fix-403-failover-free-tier` (archivado en `openspec/changes/archive/`).

## Tareas
- [x] 1. Crear change proposal OpenSpec (`fix-403-failover-free-tier`)
- [x] 2. RED: unit tests de `is_retryable` (403 free / 403 no-free / 401 / 404 / 429 / 5xx)
- [x] 3. RED: tests de integración (free 403 → fallback, free 403 blacklistea, estático 403 no failover)
- [x] 4. GREEN: `is_retryable` con `free_tier` + call sites actualizados
- [x] 5. REFACTOR: fmt + clippy limpios
- [x] 6. Suite completa en verde
- [x] 7. `docs/403-failover-free-tier.md`
- [x] 8. `openspec validate fix-403-failover-free-tier --strict` OK
- [x] 9. `openspec archive fix-403-failover-free-tier`
- [ ] 10. Crear GitHub Issue de la feature y referenciarlo
- [x] 11. Desplegar: `cargo build --release` → parar servicio → copiar a `~/.local/bin/llm-gateway` → `systemctl --user restart llm-gateway` → verificar `route=writer` con `outcome=success`

## Verificación
- `cargo test --all-targets`: 231 + resto de bins, 0 failed (incluye 4 unit + 3 integración nuevos)
- `cargo clippy --all-targets -- -D warnings`: limpio
- `cargo fmt --all -- --check`: limpio
- `openspec validate fix-403-failover-free-tier --strict`: válido
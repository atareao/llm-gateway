# Tasks: add-budget-watchdog

## 1. Spec / tests (RED)
- [x] 1.1 Tests de `budget`: acumulación por día, reset a medianoche, snapshot/load, umbral excedido, eventos por cada `on_exceed`.
- [x] 1.2 Tests de métricas: gauges `spent`/`remaining` en `/metrics`.

## 2. Implementación (GREEN)
- [x] 2.1 Módulo `budget` (acumulador, umbral, snapshot persist, reset diario).
- [x] 2.2 Config `budget:` en `gateway.yaml` (parse + validación + ejemplo).
- [x] 2.3b Notificación `notify-send` vía D-Bus con degradación headless.
- [x] 2.3c Eventos configurables: lifecycle (arranque/parada), model_change,
      provider_change, tier_change; solo-cambio + debounce 60 s; envío en
      background sin latencia.
- [x] 2.3 Enganche en proxy: sumar `cost_usd` remoto tras cada petición exitosa; aplicar `log`/`degrade`.
- [x] 2.4 Métricas `gateway_budget_spent_usd` / `gateway_budget_remaining_usd`.

## 3. Calidad
- [x] 3.1 `cargo test` verde; `cargo clippy --all-targets -- -D warnings` limpio; `cargo fmt --check`.

## 4. Docs y cierre
- [x] 4.1 `docs/budget-watchdog.md` + entrada en README (tabla config).
- [ ] 4.2 Despliegue en el gateway local con `daily_usd: 5.0` y verificación.
- [ ] 4.3 `openspec archive` tras el merge.

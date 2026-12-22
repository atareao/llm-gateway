# PLAN-033: Añadir Qwen4 35B A3B (coder) y confirmar DeepSeek 4.1 Flash (planner) en OpenRouter

## Estado
**Completado** (2026-12-17) — configuración añadida en `gateway.yaml.example`, tests/lints OK.

## Issue de entrada
- GitHub: #104 (`feat: add qwen/qwen4-35b-a3b to OpenRouter paid allow list for code profile`)

## Contexto
- El gateway ya enruta por perfiles (`architect`, `code`, `writer`) usando backends dinámicos `openrouter_free` + `openrouter_paid` + fallback estático.
- Los backends `openrouter_paid` seleccionan el modelo más barato de `discovery.allow` (glob sobre `model_id`), con selección pegajosa e histéresis (`min_price_delta`).
- DeepSeek 4.1 Flash ya estaba en `discovery.allow` como `deepseek/deepseek-v4.1-flash*` (coincide con `deepseek/deepseek-v4.1-flash-1214` en catálogo OpenRouter). Ya era elegible como planner/orquestador.
- Qwen4 35B A3B existe en OpenRouter como `qwen/qwen4-35b-a3b` (canonical slug: `qwen/qwen4-35b-a3b-20261203`, HF: `Qwen/Qwen4-35B-A3B`). Variante TEE: `qwen/qwen4-35b-a3b:tee`. No estaba en `gateway.yaml.example`.

## Objetivos
1. [x] Hacer elegible `qwen/qwen4-35b-a3b` en OpenRouter para el perfil `code` (programador).
2. [x] Mantener `deepseek/deepseek-v4.1-flash*` como opción de planner/orquestador (ya presente).
3. [x] Documentar la configuración en `gateway.yaml.example` (cambio mínimo).
4. [x] Verificar con tests/config validation existentes.

## Mapa arquitetónico (routing objetivo)

```
Cliente -> /v1/chat/completions (model="code" | "architect")
  ├─ route code (perfil code, programador)
  │    ├─ openrouter_free (profile=code)
  │    ├─ openrouter_paid  (profile=code, allow incluye qwen/qwen4-35b-a3b* + deepseek/deepseek-v4.1-flash* + ...)
  │    └─ static fallback
  └─ route architect (perfil architect, planner/orquestador)
       ├─ openrouter_free (profile=architect)
       ├─ openrouter_paid  (profile=architect, allow incluye deepseek/deepseek-v4.1-flash* + ...)
       └─ static fallback
```

Nota: La selección dentro de `openrouter_paid` es por precio efectivo + pegajosidad; no por "orden semántico" de rol. Para forzar rol, usar rutas/backends separados o una ruta dedicada con `allow` restringido.

## Cambios realizados

### A. Config (gateway.yaml.example)
- [x] Añadido `qwen/qwen4-35b-a3b*` a `discovery.allow` del backend `openrouter_paid` en ruta `code` (después de `qwen/qwen3.7-flash`).
- [x] Añadido `qwen/qwen4-35b-a3b*` también a ruta `architect` (consistencia entre perfiles, mismo allow list).
- [ ] (Opcional futuro) Ruta `planner` dedicada con allow restringido a `deepseek/deepseek-v4.1-flash*`.

### B. Verificación
- [x] `cargo test --lib` pasa (352 passed, 0 failed).
- [x] `cargo fmt --check` limpio.
- [x] `cargo clippy -- -D warnings` limpio.
- [x] Confirmado en catálogo OpenRouter: `qwen/qwen4-35b-a3b` existe (canonical `qwen/qwen4-35b-a3b-20261203`).

## Criterios de aceptación
- [x] `gateway.yaml.example` contiene `qwen/qwen4-35b-a3b*` en el allow list del perfil `code`.
- [x] Config válida (tests existentes pasan).
- [x] DeepSeek 4.1 Flash permanece disponible (`deepseek/deepseek-v4.1-flash*`).
- [x] Sin secretos; sin cambios de código Rust.

## Riesgos / notas
- ID exacto verificado (2026-12-17): `qwen/qwen4-35b-a3b` (también `:tee`). Glob `qwen/qwen4-35b-a3b*` cubre variantes.
- "Orquestador vs programador" no lo decide el allow list por sí solo cuando ambos están en la misma ruta: la selección de pago es por precio/histéresis. Para separación estricta de roles, usar rutas distintas.
- Qwen4 35B A3B también existe localmente via llama-swap (`local-qwen4`, PLAN-021); esta tarea cubre solo OpenRouter.

## Rollback
Revertir la línea añadida en `gateway.yaml.example`. No hay migraciones ni cambios de estado.
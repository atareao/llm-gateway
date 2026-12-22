# PLAN-033: Añadir Qwen4 35B A3B (coder) y confirmar DeepSeek 4.1 Flash (planner) en OpenRouter

## Estado
**Pendiente** (borrador para aprobación)

## Issue de entrada
- Pendiente de crear en GitHub (requerido por flujo del repo). Título sugerido: `feat: add qwen/qwen4-35b-a3b to OpenRouter paid allow list for code profile`

## Contexto
- El gateway ya enruta por perfiles (`architect`, `code`, `writer`) usando backends dinámicos `openrouter_free` + `openrouter_paid` + fallback estático.
- Los backends `openrouter_paid` seleccionan el modelo más barato de `discovery.allow` (glob sobre `model_id`), con selección pegajosa e histéresis (`min_price_delta`).
- DeepSeek 4.1 Flash ya está en `discovery.allow` como `deepseek/deepseek-v4.1-flash*` (coincide con `deepseek/deepseek-v4.1-flash-1214` en catálogo OpenRouter). Por tanto ya es elegible como planner/orquestador en perfiles que lo incluyan.
- Qwen4 35B A3B existe en OpenRouter como `qwen/qwen4-35b-a3b` (canonical slug: `qwen/qwen4-35b-a3b-20261203`, HF: `Qwen/Qwen4-35B-A3B`). Variante TEE: `qwen/qwen4-35b-a3b:ee`. No está en `gateway.yaml.example`.

## Objetivos
1. Hacer elegible `qwen/qwen4-35b-a3b` en OpenRouter para el perfil `code` (programador).
2. Mantener `deepseek/deepseek-v4.1-flash*` como opción de planner/orquestador (ya presente) y definir claramente la configuración recomendada "DeepSeek planifica / Qwen4 programa".
3. Documentar la configuración en `gateway.yaml.example` (y docs si aplica) sin tocar código Rust salvo que la verificación lo exija.
4. Verificar con tests/config validation existentes que la config carga y que el patrón coincide con el ID real.

## Mapa arquitectónico (routing objetivo)

```
Cliente -> /v1/chat/completions (model="code" | "architect" | "planner")
  ├─ route code (perfil code, programador)
  │    ├─ openrouter_free (profile=code)
  │    ├─ openrouter_paid  (profile=code, allow incluye qwen/qwen4-35b-a3b* + deepseek/deepseek-v4.1-flash* + ...)
  │    └─ static fallback
  ├─ route architect (perfil architect, planner/orquestador)
  │    ├─ openrouter_free (profile=architect)
  │    ├─ openrouter_paid  (profile=architect, allow incluye deepseek/deepseek-v4.1-flash* + qwen/qwen4-35b-a3b* opcional)
  │    └─ static fallback
  └─ (opcional) route planner = alias/route dedicada a planificación (mismo patrón que architect, curada para DeepSeek primero)
```

Nota: La selección dentro de `openrouter_paid` es por precio efectivo + pegajosidad; no por "orden semántico" de rol. Para forzar rol, usar rutas/backends separados o una ruta dedicada con `allow` restringido.

## Cambios propuestos (mínimos y seguros)

### A. Config (gateway.yaml.example)
- [ ] Añadir `qwen/qwen4-35b-a3b*` a `discovery.allow` del backend `openrouter_paid` en ruta `code`.
- [ ] (Decisión usuario) Añadir `qwen/qwen4-35b-a3b*` también a ruta `architect` solo si se quiere como alternativa de planning/coding general.
- [ ] (Opcional recomendado) Añadir comentario de ejemplo para ruta `planner` dedicada con allow restringido a `deepseek/deepseek-v4.1-flash*` (orquestador) y ruta `coder`/`code` con preferencia Qwen4.
- [ ] No cambiar defaults de runtime; mantener TTL/cooldown/hysteresis existentes.

### B. Documentación
- [ ] Actualizar comentario en `gateway.yaml.example` cerca de la lista curada para mencionar Qwen4 35B A3B.
- [ ] (Si existe doc relevante) Añadir nota en `docs/` sobre IDs de modelo verificados en OpenRouter.

### C. Verificación (sin código nuevo salvo fallo)
- [ ] `cargo test` (suite existente) pasa.
- [ ] `cargo fmt --check` y `cargo clippy -- -D warnings` limpios.
- [ ] Validación manual de config: `cargo run --` / carga de `gateway.yaml.example` parsea (o test de config existente).
- [ ] Confirmar con fetch de catálogo OpenRouter que `qwen/qwen4-35b-a3b` aparece y tiene pricing/tool support compatible.

## Tareas (orden de ejecución)

1. [ ] **Planning/Spec**: confirmar alcance con usuario (solo `code` vs también `architect`; ¿ruta `planner` dedicada?). 
2. [ ] **Issue**: crear issue GitHub asignado al usuario (punto de entrada).
3. [ ] **OpenSpec**: crear `openspec/changes/add-qwen4-35b-a3b-openrouter/` con proposal/spec delta/tasks (si se requiere cambio formal).
4. [ ] **Implementación (delegada)**: actualizar `gateway.yaml.example` (y docs si aplica) vía subagente.
5. [ ] **Auditoría**: revisión rápida de config/seguridad (sin secretos, patrón correcto).
6. [ ] **Verificación**: ejecutar tests/lints; comprobar catálogo real.
7. [ ] **Cierre**: actualizar este plan a completado/archivado y crear `docs/<feature>.md`.

## Criterios de aceptación
- `gateway.yaml.example` contiene `qwen/qwen4-35b-a3b*` en el allow list del perfil `code` (mínimo).
- La config sigue siendo válida según `config::load`/validaciones existentes.
- DeepSeek 4.1 Flash permanece disponible como planner (`deepseek/deepseek-v4.1-flash*`).
- No se exponen secretos; no se toca código Rust innecesariamente.

## Riesgos / notas
- El ID exacto en OpenRouter es `qwen/qwen4-35b-a3b` (verificado en catálogo 2026-12-17). Usar glob `qwen/qwen4-35b-a3b*` cubre variantes con sufijo de fecha/tee si el gateway las ve como IDs distintos.
- "Orquestador vs programador" no lo decide el allow list por sí solo cuando ambos están en la misma ruta: la selección de pago es por precio/histéresis. Para separación estricta de roles, usar rutas distintas.
- Qwen4 35B A3B también existe localmente via llama-swap (`local-qwen4`, PLAN-021); esta tarea cubre solo OpenRouter.

## Rollback
Revertir la línea añadida en `gateway.yaml.example` (y doc asociada). No hay migraciones ni cambios de estado.
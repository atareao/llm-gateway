# Proposal: sticky-free-selection

## Why

El tier `openrouter_free` aplica hoy rotación *round-robin* en cada petición, de modo que el modelo que atiende cambia continuamente entre los elegibles. En un gateway que sirve agentes (OpenCode) esto produce una varianza enorme de calidad, latencia y fiabilidad de tool-calling: una petición puede ir a un modelo de 550B y la siguiente a uno de 1.7B. Además, la rotación contradice la clasificación por perfil (el orden `architect`/`code`/`writer` deja de respetarse) y no amplía la cuota free, que es por clave, no por modelo. El tier de pago ya es pegajoso; el free, que atiende la mayoría del tráfico, debería serlo también por defecto. Issue: [#43](https://github.com/atareao/llm-gateway/issues/43).

## What Changes

- **Selección pegajosa por defecto en `openrouter_free`**: se mantiene el primer modelo elegible de la clasificación (best-first) entre peticiones mientras siga elegible (presente en el catálogo y no en blacklist). La lista de candidatos es `[pegajoso] + resto en orden de clasificación` (failover).
- **Rotación round-robin opt-in**: nuevo campo `discovery.rotation: bool` (default `false`). Con `true` se recupera el comportamiento actual de rotación entre peticiones sucesivas.
- **Cambio de modelo pegajoso** cuando deja de ser elegible: si entra en blacklist o desaparece del catálogo, se pasa al primer elegible y se mantiene el nuevo.
- **BREAKING**: el comportamiento por defecto de `openrouter_free` cambia de rotación a selección pegajosa. Las configuraciones que quieran el comportamiento anterior deben declarar `discovery.rotation: true`.
- Se actualizan specs (`gateway`), docs y `gateway.yaml.example`.

## Capabilities

### New Capabilities
<!-- Ninguna. -->

### Modified Capabilities

- `gateway`: cambia la expansión del tier `openrouter_free` (selección pegajosa por defecto, rotación opt-in) y se ajusta la redacción del backend `openrouter_paid` para reflejar que nunca rota.

## Impact

- `src/config.rs`: nuevo campo `Discovery.rotation: bool` (default `false`); sin validación adicional.
- `src/discovery.rs`: estado de selección pegajosa por `(route, backend)` para el tier free; `expand_free` recibe los índices de ruta/backend; `DynamicBackend.rotation`; `expand` pasa los índices.
- `src/proxy.rs`: sin cambios funcionales (sigue consumiendo la expansión).
- `tests/dynamic_routing.rs`, `src/discovery.rs` (tests), `src/config.rs` (tests) o `tests/config.rs`: nuevos escenarios.
- Docs: `docs/openrouter-free-routing.md`, `gateway.yaml.example`, `README.md` si menciona la rotación.
- Sin dependencias nuevas. Sin cambios de esquema de observabilidad: `gateway_requests` ya expone `model_id` por petición.
- Impacto operativo: reinicio del servicio para aplicar la config; el estado pegajoso no persiste entre reinicios (la primera elección es el mejor modelo de la clasificación).

## Contracts

```rust
// src/config.rs
pub struct Discovery {
    // ...
    /// Rotación round-robin del tier free; default `false` (selección pegajosa).
    #[serde(default)]
    pub rotation: bool,
}

// src/discovery.rs
struct DynamicBackend { /* ... */ rotation: bool }
struct Registry { /* ... */ free_selections: RwLock<HashMap<(usize, usize), String>> }

fn expand_free(&self, route: usize, backend: usize, entry: &DynamicBackend, catalog: &[ModelEntry]) -> Vec<String>;
```

YAML:

```yaml
discovery:
  rotation: false   # default: selección pegajosa; true: round-robin
```

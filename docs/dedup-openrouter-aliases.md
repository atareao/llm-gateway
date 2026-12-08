# Deduplicación de alias de catálogo por identidad canónica

Issue: #94 · Change: `dedup-openrouter-aliases` · Plan: `plans/PLAN-029.md`

## Qué es

El catálogo de OpenRouter publica **alias equivalentes** que apuntan al mismo modelo (`z-ai/glm-flash-latest` ≈ `z-ai/glm-5.3-flash`) y comparten un campo `canonical_slug`. Antes de este cambio el gateway solo leía el `id`, así que dos alias del mismo modelo podían aparecer como dos candidatos y ocupar **dos posiciones del failover**, gastando un intento en un modelo ya probado.

Este cambio define la **identidad canónica** de una entrada y deduplica por ella en la expansión del catálogo.

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/discovery.rs` | `ModelEntry.canonical_slug`; helper `canonical_identity`; `dedup_by_canonical` aplicado en `expand_free`, `expand_paid` y `eligible_model_ids`. |
| `src/providers/openrouter.rs` | Sin cambio de contrato (el campo viaja en `ModelEntry`). |
| `tests/discovery.rs` | Cobertura de los escenarios del spec. |
| `openspec/changes/dedup-openrouter-aliases/` | Change SDD (proposal, tasks, spec delta). |

## Cómo funciona

1. `ModelEntry` deserializa `canonical_slug` (opcional).
2. **Identidad canónica** de una entrada: `canonical_slug` si está presente y no vacío; en su defecto, el propio `id`.
3. En la expansión del catálogo se aplica `dedup_by_canonical`, que agrupa por identidad canónica y conserva **un representante estable** por identidad:
   - se prefiere la entrada cuyo `id == canonical_slug`;
   - si no existe, la primera por orden de catálogo.
   Se preserva el orden de primera aparición de cada identidad.
4. El dedup se aplica en los tres puntos de expansión: tier free (`expand_free`), tier de pago (`expand_paid`) y listado `/v1/models` (`eligible_model_ids`). **No** se muta el snapshot cacheado del catálogo: los eventos del ledger (`gateway_catalog`) siguen observando cada id por separado.

## Configuración

No introduce configuración nueva. Interactúa con `discovery.allow` (regex) por el orden de aplicación: el filtro `allow` selecciona las entradas y el dedup colapsa después las equivalentes.

## Cómo habilitar/desplegar

Comportamiento por defecto, sin flags. Para desplegar:

```bash
cargo build --release && install -m755 target/release/llm-gateway ~/.local/bin/llm-gateway
```

## Decisiones

- **Solo identidad canónica declarada por el proveedor.** No hay similitud difusa de nombres.
- **Dedup en expansión, no en la caché.** Evita suprimir eventos `gateway_catalog` de los alias y deja la caché como fuente fiel del catálogo.
- **Representante estable**: mismo resultado entre refrescos con el mismo catálogo.

## Follow-ups (no bloqueantes)

- Otros proveedores podrían exponer campos de equivalencia distintos; hoy solo se usa `canonical_slug` de OpenRouter.
- Si en el futuro se quiere deduplicar también a nivel de conteo de cuota o de selección pegajosa, revisar la interacción con `by_id`/`sticky`.

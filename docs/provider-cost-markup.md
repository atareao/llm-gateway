# Sobrecoste por proveedor en la selección (cost markup)

Issue: #98 · Change: `provider-cost-markup` · Plan: `plans/PLAN-030-ARCHIVED.md`

## Qué es

Los costes reales de OpenRouter llevan un sobrecoste efectivo observado del
~20 % frente al precio listado. Ese sobrecoste no se reflejaba al seleccionar
proveedor/modelo, así que el gateway podía elegir OpenRouter creyendo que era
más barato cuando, en coste real, otro proveedor (p. ej. CheaperInference) era
mejor opción.

El markup de coste se aplica **solo en la comparación/selección** (routing):
nunca en facturación, métricas ni precios de catálogo.

| Proveedor (`BackendKind`) | Markup por defecto |
|---|---|
| `openrouter_free` / `openrouter_paid` | `+20 %` (factor `1.20`) |
| `cheaperinference` | `+0 %` (factor `1.0`) |
| `static` | `+0 %` (factor `1.0`) |

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/config.rs` | `Backend.cost_markup: Option<f64>` (`#[serde(default)]`), constante `DEFAULT_OPENROUTER_COST_MARKUP = 0.20`, `BackendKind::default_cost_markup()`, `Backend::effective_cost_markup()` y validación al cargar la config. |
| `src/classify.rs` | `effective_blend_price(pricing, cost_markup)`; `PaidContext.cost_markup` (`new` conserva su firma con `0.0`; constructor `with_cost_markup`); `classify_paid` ordena por blend efectivo. |
| `src/discovery.rs` | `blend_of(catalog, id, cost_markup)` devuelve el blend efectivo; `DynamicBackend.cost_markup`; `expand_paid` construye el `PaidContext` con el markup del entry y la reselección (`relative_price_improvement` vs `min_price_delta`) compara blends efectivos. `PaidSelection.blend` guarda el **blend efectivo** observado al elegir. |
| `src/providers/mod.rs` | `ArbitrationCandidate.cost_markup`; `blend()` = `(0.75·pin + 0.25·pout) · (1 + cost_markup)`, precio de comparación del arbitraje entre backends. |
| `src/proxy.rs` | Solo rellena el candidato: construye `ArbitrationCandidate` con `cost_markup` desde `route.backend[candidate.slot].effective_cost_markup()` (más el campo en un fixture de test). |
| `openspec/changes/provider-cost-markup/` | Change SDD (proposal, tasks, deltas en `specs/config` y `specs/routing`). |

## Cómo funciona

- **`blend_price` se mantiene cruda** y pura de catálogo:
  `0.75·prompt + 0.25·completion` (precio ausente/no numérico = `0`). No
  depende de ningún markup.
- **`effective_blend_price(pricing, cost_markup) = blend_price(pricing) · (1 + cost_markup)`**
  es la magnitud de *comparación*; nunca se usa para billing.
- Puntos de aplicación únicos (factor aplicado una sola vez por comparación):
  1. **`classify_paid`** (`src/classify.rs`): ordena por blend efectivo con el
     markup del contexto; mismos desempates (`context_length` desc, `id` asc).
  2. **Reselección en discovery** (`src/discovery.rs`): `blend_of` aplica el
     markup del backend/entry correspondiente a cada lado y la mejora relativa
     se sigue comparando contra `min_price_delta` (histéresis sin cambios).
     `PaidSelection.blend` persiste el blend efectivo observado, para que la
     siguiente comparación sea efectivo-contra-efectivo.
  3. **Arbitraje entre proveedores** (`ArbitrationCandidate::blend` en
     `src/providers/mod.rs`): cada candidato se escala con el markup de su
     backend de origen.

## La clave `cost_markup`

En `config.yaml`, a nivel de cada backend:

```yaml
route:
  - name: mech-code
    backend:
      - kind: openrouter_paid
        base_url: "https://openrouter.ai/api/v1"
        api_key_env: "OPENROUTER_API_KEY"
        # cost_markup: 0.20   # por defecto para openrouter_*; ajustar o poner 0.0 para comparar en crudo
      - kind: cheaperinference
        base_url: "https://cheaperinference.example/v1"
        api_key_env: "CHEAPERINFERENCE_API_KEY"
        # cost_markup: 0.0    # por defecto; sin sobrecoste
```

Contrato:

- `Option<f64>` para distinguir *ausente* de *`0.0` explícito*:
  ausente ⇒ defecto por `kind`; explícito (incluido `0.0`) ⇒ gana siempre
  sobre el defecto (`effective_cost_markup()`).
- Validación al cargar: si está presente debe ser finito, `>= 0.0` y
  `<= 10.0`; en caso contrario, error de configuración que nombra el campo.

## Qué NO se toca

- **Presupuesto/métricas**: `src/budget.rs` (`accumulate`, …) y
  `llm_gateway_cost_usd` (`src/metrics.rs`) registran el coste real del
  proveedor, sin markup. La lógica de ambos ficheros no cambia (solo el campo
  nuevo en fixtures de test que construyen `Backend`).
- **Eventos de catálogo**: `blend_parts`/`change_kind_of` en
  `src/discovery.rs` siguen usando el blend **crudo**, así un cambio de
  `cost_markup` en config no genera falsos `PriceUp`/`PriceDown` en
  `gateway_catalog`.
- **Tier free**: precio `0` ⇒ blend efectivo `0` (`0 · 1.2 = 0`); un modelo
  gratuito sigue fuera del tier de pago.
- **Precios de catálogo** descargados: se guardan y publican tal cual vienen.

## Decisiones

- **Cota superior `10.0`** (además de finito y `>= 0`): un markup extremo
  (p. ej. `1e308`) desbordaría el blend efectivo a `inf` y rompería la
  ordenación; se rechaza en carga con error claro.
- **`0.20` configurable**: es el sobrecoste *efectivo observado*, no el fee
  documentado de compra de créditos de OpenRouter (5.5 % tarjeta / 5 %
  cripto). Por eso vive en config por backend y `0.0` explícito lo desactiva
  sin tocar código.
- **Un solo factor por comparación**: `blend_price` y `blend_parts` quedan
  crudos; el `(1 + markup)` se aplica exactamente en los tres puntos de
  comparación listados arriba (sin doble aplicación).

## Follow-ups (no bloqueantes)

- La reselección cross-backend integrada dentro de `expand_paid` (dos
  backends con distinto markup comparando en una sola llamada) no tiene test
  e2e de registry: queda cubierta por la combinación de tests unitarios
  (`blend_of`/`relative_price_improvement` por lados) más el arbitraje
  cross-proveedor en `providers`. Cada `expand_paid` expande la entrada de un
  solo backend.
- Issue **#97** pendiente: conservar el grupo canónico en tier de pago cuando
  el representante queda en blacklist/gate (requiere change + plan propios).

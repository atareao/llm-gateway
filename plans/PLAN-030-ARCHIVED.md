# PLAN-030 — Sobrecoste por proveedor en la selección (OpenRouter +20%, CheaperInference +0%)

- **Issue:** atareao/llm-gateway#98 — https://github.com/atareao/llm-gateway/issues/98 (ya creado y asignado a @atareao)
- **Rama gitflow:** `feature/provider-cost-markup` desde `development` (nunca commits directos a `development`/`main`; conventional commits + gitmoji, PR a `development`).
- **Nota de sesión:** HANDOFF.md indica pendiente el issue #97; queda en pausa y se retoma tras este plan. Una tarea por sesión.

## 1. Objetivo

El usuario observa que los costes reales de OpenRouter llevan un incremento efectivo del ~20% frente al precio listado (sobrecoste todo-incluido asociado a la compra de créditos; la FAQ oficial de OpenRouter documenta pass-through sin markup de inferencia y un fee de compra de créditos del 5.5% tarjeta / 5% cripto — el 20% es el sobrecoste efectivo observado por el usuario). Ese sobrecoste **no se tiene en cuenta** al seleccionar proveedor/modelo, así que el gateway puede elegir OpenRouter creyendo que es más barato cuando, en coste real, otro proveedor (p. ej. CheaperInference) es mejor opción.

Se introduce un **markup de coste por proveedor**, aplicado solo en la comparación/selección:

| Proveedor (`BackendKind`) | Markup por defecto |
|---|---|
| `openrouter_free` / `openrouter_paid` | `+20%` (factor `1.20`) |
| `cheaperinference` | `+0%` (factor `1.0`) |
| `static` (y cualquier otro) | `+0%` (factor `1.0`) |

El markup es **configurable por backend** en `config.yaml`: un valor explícito siempre gana sobre el defecto por tipo, incluido `0.0` explícito (sirve para desactivar el 20% en una instalación concreta).

## 2. Alcance

### Incluye (solo selección/routing)
1. Ordenación de candidatos de pago en `classify_paid` (`src/classify.rs`): el `blend_price` de cada modelo se multiplica por `(1 + markup)` del backend/proveedor al que pertenece antes de ordenar.
2. Reselección en discovery (`src/discovery.rs`, `blend_of` + `relative_price_improvement` frente a `min_price_delta`): la comparación candidato-vs-actual usa el blend **efectivo** (con markup) de cada lado, con el markup del backend correspondiente.
3. Arbitraje entre backends en `src/providers/mod.rs` (`ArbitrationCandidate::blend`, líneas ~201-205): el blend de comparación de cada candidato se multiplica por `(1 + markup)` de su backend de origen.

### Excluye explícitamente (sin cambios)
- Precios de catálogo descargados (`src/providers/openrouter.rs`, `src/discovery.rs`): se siguen guardando tal cual vienen.
- Presupuesto/billing: `src/budget.rs` (`accumulate`, `accumulate_event`, `countable`) no cambia.
- Métricas y coste reportado: `llm_gateway_cost_usd` (`src/metrics.rs`), logs y respuestas no cambian; el coste registrado sigue siendo el real del proveedor.
- Eventos/detección de cambios de precio de catálogo: `blend_parts`/`change_kind_of` en `src/discovery.rs` siguen usando el blend crudo (evita falsos `PriceUp`/`PriceDown` por aplicar el factor dos veces o por cambios de config).
- Tier free: un modelo con precio `0` sigue teniendo blend efectivo `0` (`0 * 1.2 = 0`); no se altera la elegibilidad free.

## 3. Mapa técnico actual (verificado)

- `src/classify.rs`:
  - `PROMPT_WEIGHT = 0.75`, `COMPLETION_WEIGHT = 0.25` (líneas ~165-167).
  - `blend_price(&Pricing) -> f64` (línea ~174): `0.75*prompt + 0.25*completion`; precio ausente/no numérico = `0`. Es **función pura de catálogo** y tiene test en línea ~851 (`blend_price_weights_prompt_and_completion`) — debe quedar intacta.
  - `classify_paid(models, PaidContext)` (línea ~199): ordena por `blend_price` ascendente, desempate `context_length` desc + `id` asc. `PaidContext` (línea ~108) hoy solo lleva `min_context` y `allow`.
  - Tests de ordenación de pago en líneas ~868-995.
- `src/discovery.rs`:
  - `blend_of(catalog, id)` (~1126): recupera el blend del modelo elegido/sticky en el momento de la elección; se usa para la reselección comparando contra `min_price_delta` vía `relative_price_improvement` (~1132).
  - `blend_parts(pin, pout)` (~990) + `change_kind_of` (~975): clasificación de cambios de precio — **crudo, no tocar**.
  - Llamada a `classify_paid`: línea ~1872 con `PaidContext::new(...)` dentro del registro de backends dinámicos (entry por backend).
- `src/providers/mod.rs`: `ArbitrationCandidate` lleva `input_price_per_m`, `output_price_per_m`, `config_order`, `available`; su método `blend()` (~201) es el precio de comparación del arbitraje D3. Es el mismo blend, candidato a candidato por backend.
- `src/config.rs`:
  - `Backend` (~395): `kind: BackendKind`, `base_url`, `model`, `api_key_env`, `timeout_ms`, `profile`, `discovery`, `warmup`. Aquí (o junto a `kind`) encaja el nuevo campo por backend.
  - `BackendKind` (~423): `Static` (default), `OpenrouterFree`, `OpenrouterPaid`, `CheaperInference`, con `label()` estable (~438).
  - `Discovery` (~504): knobs por backend dinámico (`min_price_delta` con `DEFAULT_MIN_PRICE_DELTA` + `default_min_price_delta()`, `reselect_interval_ms`, etc.) — patrón a seguir para defaults y validación.
  - Validación de config existente en `src/config.rs` (p. ej. `openrouter_paid_requires_api_key_env`, `openrouter_paid_without_base_url_is_rejected`): el nuevo campo debe seguir el mismo patrón (error de configuración claro si el valor es inválido).
- `src/budget.rs` (`accumulate` línea ~149, `countable` ~280) y `src/metrics.rs` (`llm_gateway_cost_usd` ~483): **fuera de alcance**, solo tests de regresión.

## 4. Diseño propuesto

### 4.1 Configuración (`src/config.rs`)
- Nuevo campo opcional en `Backend`:
  ```rust
  /// Sobrecoste efectivo del proveedor aplicado solo a la comparación de
  /// coste en selección/routing (p. ej. 0.20 = +20%). `None` ⇒ defecto por
  /// `kind` (ver `BackendKind::default_cost_markup`).
  #[serde(default)]
  pub cost_markup: Option<f64>,
  ```
  `Option<f64>` (no `f64` con default `0.0`) para distinguir «ausente» de «0.0 explícito».
- Constante: `pub const DEFAULT_OPENROUTER_COST_MARKUP: f64 = 0.20;`
- Método en `BackendKind`:
  ```rust
  /// Markup de coste por defecto de este tipo de backend.
  pub const fn default_cost_markup(self) -> f64 {
      match self {
          Self::OpenrouterFree | Self::OpenrouterPaid => DEFAULT_OPENROUTER_COST_MARKUP,
          Self::Static | Self::CheaperInference => 0.0,
      }
  }
  ```
- Método en `Backend`: `pub fn effective_cost_markup(&self) -> f64 { self.cost_markup.unwrap_or_else(|| self.kind.default_cost_markup()) }`.
- Validación al cargar la config (siguiendo el patrón existente): si `cost_markup` está presente debe ser finito y `>= 0.0`; en caso contrario, error de configuración con el nombre del campo. (Un markup negativo se rechaza siempre, también explícito.)
- Ejemplo de config documentado:
  ```yaml
  - kind: openrouter_paid
    base_url: "https://openrouter.ai/api/v1"
    # cost_markup: 0.20   # por defecto para openrouter_*; descomentar para ajustar
  - kind: cheaperinference
    # cost_markup: 0.0    # por defecto; sin sobrecoste
  ```

### 4.2 Clasificación (`src/classify.rs`)
- `blend_price` **no cambia** (sigue siendo el blend crudo de catálogo).
- Nueva ayuda pura:
  ```rust
  /// Blend efectivo de selección: blend crudo escalado por el sobrecoste
  /// del proveedor. Solo para comparar candidatos; nunca para billing.
  pub fn effective_blend_price(pricing: &Pricing, cost_markup: f64) -> f64 {
      blend_price(pricing) * (1.0 + cost_markup)
  }
  ```
- `PaidContext` gana un campo `cost_markup: f64`:
  - `PaidContext::new(min_context, allow)` conserva su firma actual y asigna `cost_markup = 0.0` (compatibilidad con todos los tests existentes).
  - Nuevo constructor o setter: `PaidContext::with_cost_markup(min_context, allow, cost_markup)` (decisión final del implementador, manteniendo `new` como está).
- `classify_paid` ordena por `effective_blend_price(&pricing, context.cost_markup)`. La elegibilidad no cambia (el precio `0` sigue siendo `0`, así el tier free no entra en pago por el markup).

### 4.3 Discovery / reselección (`src/discovery.rs`)
- `blend_of` pasa a recibir el markup del backend/entry correspondiente y devuelve el blend efectivo; el sitio que llama a `classify_paid` (~1872) construye el `PaidContext` con `entry`'s `effective_cost_markup()`.
- La comparación de reselección (`relative_price_improvement(current_efectivo, cheaper_efectivo)` vs `min_price_delta`) usa blends efectivos de ambos lados. Ojo al caso sticky: el precio observado del modelo actual debe computarse con el markup de **su** backend, y el candidato con el suyo (tras el dedup #94/#97, un candidato puede venir de otro backend/proveedor).
- `blend_parts`/`change_kind_of` (eventos `gateway_catalog`) quedan en crudo — sin cambios.

### 4.4 Arbitraje (`src/providers/mod.rs`)
- `ArbitrationCandidate` gana `pub cost_markup: f64`.
- Su `blend()` devuelve `(0.75*pin + 0.25*pout) * (1.0 + self.cost_markup)`.
- Al construir los candidatos desde la config, rellenar `cost_markup` con `backend.effective_cost_markup()`. (El implementador localiza los puntos de construcción con `rg "ArbitrationCandidate {"`.)

### 4.5 Fuera de alcance (recordatorio para el implementador)
No tocar: `src/budget.rs`, `src/metrics.rs`, `src/providers/openrouter.rs` (parseo de precios), `blend_price`, `blend_parts`/`change_kind_of`, eventos `gateway_catalog`.

## 5. Flujo OpenSpec (obligatorio según AGENTS.md, antes de escribir código)

1. `openspec new change provider-cost-markup`
2. `proposal.md`: intent (sobrecoste real OpenRouter +20% no reflejado en selección), scope (solo comparación/selección), impacto (config + classify + discovery + providers; sin cambios de API externa ni de billing/métricas).
3. Deltas de spec en `openspec/changes/provider-cost-markup/specs/`:
   - Módulo `config`: contrato de `Backend.cost_markup: Option<f64>`, defaults por `BackendKind` (OpenRouter `0.20`, resto `0.0`), precedencia del explícito (incluido `0.0`), validación (finito, `>= 0`).
   - Módulo `routing/selection`: escenarios Given/When/Then — (a) con precios listados iguales, gana el proveedor sin markup; (b) OpenRouter con blend listado 1.0 y CheaperInference 1.1 ⇒ gana CheaperInference; (c) mismo proveedor en ambos lados ⇒ orden sin cambios; (d) `cost_markup: 0.0` explícito en OpenRouter restaura la comparación cruda; (e) precio 0 ⇒ blend efectivo 0 (free no se vuelve «de pago»); (f) budget/métricas registran el coste real sin markup.
4. `tasks.md` con el checklist TDD de la sección 6.
5. **STOP: presentar la spec al usuario y esperar aprobación explícita** («Approved» / «Proceed with TDD») antes de escribir tests o código.

## 6. Tareas TDD (Red-Green-Refactor)

### RED — tests que deben fallar primero
Config (`src/config.rs`, tests `#[cfg(test)]` junto a los existentes):
- [ ] `openrouter_paid_without_cost_markup_defaults_to_20_percent`: backend `openrouter_paid` sin `cost_markup` ⇒ `effective_cost_markup() == 0.20`.
- [ ] `openrouter_free_defaults_to_20_percent` (markup irrelevante para precio 0, pero el defecto es el mismo).
- [ ] `cheaperinference_defaults_to_zero_markup`.
- [ ] `static_defaults_to_zero_markup`.
- [ ] `explicit_cost_markup_overrides_kind_default`: `cost_markup: 0.35` en OpenRouter ⇒ `0.35`; `cost_markup: 0.0` explícito en OpenRouter ⇒ `0.0` (no el defecto).
- [ ] `negative_cost_markup_is_rejected` y `non_finite_cost_markup_is_rejected`: error de config al cargar.
Classify (`src/classify.rs`):
- [ ] `effective_blend_price_scales_raw_blend`: pricing con blend crudo conocido (reutilizar el fixture de `blend_price_weights_prompt_and_completion`, blend `0.4375`) ⇒ con markup `0.20` da `0.4375 * 1.2`.
- [ ] `effective_blend_price_with_zero_markup_equals_raw`.
- [ ] `classify_paid_applies_cost_markup_to_ordering`: dos modelos elegibles, A (blend 1.0, contexto con markup 0.20 ⇒ efectivo 1.2) y B (blend 1.1, markup 0.0); como `classify_paid` clasifica un único backend por llamada, el escenario Principal se cubre vía el test de arbitraje (sección Providers); aquí basta: con markup 0.20 el orden entre dos modelos del mismo backend no cambia, y el score efectivo de A supera a un blend crudo 1.1 (verificable exponiendo el score o vía un helper de test equivalente).
- [ ] `classify_paid_free_model_keeps_zero_effective_blend` (markup no convierte un free en pago).
Discovery (`src/discovery.rs`):
- [ ] `blend_of_applies_markup_of_its_backend`: `blend_of` con markup 0.20 devuelve crudo × 1.2.
- [ ] `reselect_compares_effective_blends`: modelo actual OpenRouter (crudo 1.0, efectivo 1.2) frente a candidato CheaperInference (crudo 1.1, efectivo 1.1) con `min_price_delta` por defecto ⇒ hay mejora efectiva suficiente para reseleccionar, aunque por precio listado el candidato parece más caro.
- [ ] Regresión: `change_kind_of` sigue clasificando con blend crudo (test existente sin cambios).
Providers (`src/providers/mod.rs`):
- [ ] `arbitration_prefers_cheaper_effective_cost_across_providers`: candidato OpenRouter pin/pout con blend crudo 1.0 y `cost_markup 0.20` vs candidato CheaperInference con blend crudo 1.1 y `cost_markup 0.0`, mismo grupo canónico ⇒ gana CheaperInference.
- [ ] `arbitration_with_zero_markup_keeps_raw_order`: ambos markup 0 ⇒ gana el de menor crudo (comportamiento actual).
- [ ] Regresión: candidatos sin campo nuevo en tests existentes compilan con `cost_markup: 0.0`.

Verificar RED por CLI: los tests nuevos fallan y el resto de la suite sigue en verde.

### GREEN — implementación mínima
- [ ] `src/config.rs`: campo `cost_markup`, constante `DEFAULT_OPENROUTER_COST_MARKUP`, `BackendKind::default_cost_markup()`, `Backend::effective_cost_markup()`, validación finito/`>= 0`.
- [ ] `src/classify.rs`: `effective_blend_price`, campo `cost_markup` en `PaidContext` (+ constructor con markup sin romper `new`), uso en `classify_paid`.
- [ ] `src/discovery.rs`: `blend_of` con markup; construcción del `PaidContext` con el markup del entry; comparación de reselección con blends efectivos.
- [ ] `src/providers/mod.rs`: campo `cost_markup` en `ArbitrationCandidate`, `blend()` efectivo, rellenado desde `effective_cost_markup()` en los puntos de construcción.
- [ ] CLI: `cargo test` en verde, `cargo check`, sin warnings nuevos.

### REFACTOR
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` en verde; tests de nuevo en verde tras refactorizar.
- [ ] Revisar que no queda ningún sitio de comparación de coste sin markup ni ninguno aplicado dos veces (buscar `blend_price(` y `blend(` con `rg` y auditar cada call site contra la lista de la sección 2).
- [ ] Actualizar ejemplo de config en docs/`README` si aplica.

### Cierre
- [ ] `docs/provider-cost-markup.md` según §IX de AGENTS.md: qué es, ficheros implicados, cómo funciona, la clave `cost_markup` (defaults por proveedor y cómo ajustar/desactivar), decisiones y follow-ups.
- [ ] Auditoría: `@rust-reviewer` sobre el diff.
- [ ] Marcar tareas en `openspec/changes/provider-cost-markup/tasks.md`, `openspec archive provider-cost-markup`, renombrar este plan a `plans/PLAN-030-ARCHIVED.md`, actualizar `HANDOFF.md` (issue #98 cerrado, #97 pendiente de nuevo como siguiente paso).
- [ ] PR a `development` vía `gh` (gitflow skill), commits conventional + gitmoji.

## 7. Validación (CLI, obligatoria)

```bash
cargo test
cargo clippy -- -D warnings
cargo fmt --check
# si hay tests de integración/config de ejemplo:
cargo test --test '*' 2>/dev/null || true
```

## 8. Riesgos y decisiones

- **Doble aplicación:** el riesgo principal. Mitigación: `blend_price` y `blend_parts` quedan crudos; el factor se aplica una sola vez en cada punto de comparación (ordenar en `classify_paid`, reselección en discovery, arbitraje en providers). El grep de auditoría de la sección REFACTOR es obligatorio.
- **Sticky/reselección entre proveedores:** tras el dedup (#94) y la próxima tarea (#97), el modelo actual y el candidato pueden pertenecer a backends distintos; cada lado debe usar **su** markup. El test `reselect_compares_effective_blends` cubre ese escenario mínimo.
- **Empates por punto flotante:** `1.0 * 1.2` vs `1.2` listado pueden no ser bit-idénticos; los tests deben usar valores exactamente representables donde se afirme igualdad, o tolerancia explícita documentada.
- **Free tier:** `0 * 1.2 = 0` mantiene fuera del tier de pago a los modelos gratuitos; verificado por test.
- **Valor por defecto discutible:** el `0.20` es el sobrecoste efectivo observado por el usuario, no el 5.5% documentado de fee de compra de créditos; por eso es configurable por backend y `0.0` explícito lo desactiva. Si en el futuro el dato se refina, se ajusta en config sin tocar código.
- **Fuera de alcance deliberado:** budget y métricas siguen registrando el coste listado del proveedor (el fee de compra de créditos no es un coste por petición imputable en `accumulate`); si se quiere reflejar también ahí, será otro issue.

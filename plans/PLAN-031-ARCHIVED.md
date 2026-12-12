# PLAN-031 — Conservar el grupo canónico en tier de pago cuando el representante está en blacklist/gate

- **Issue:** atareao/llm-gateway#97 — https://github.com/atareao/llm-gateway/issues/97 (fix(discovery), follow-up no bloqueante de la auditoría de #94; origen documentado en `docs/dedup-openrouter-aliases.md`)
- **Rama gitflow:** `feature/paid-group-survives-blacklist` desde `development` (recién sincronizada tras merge de PR #99 / issue #98). Nunca commits directos a `development`/`main`; conventional commits + gitmoji; PR a `development` con `Refs #97`.
- **Tipo:** fix de comportamiento (edge poco frecuente: solo tier de pago con alias equivalentes que compartan `canonical_slug`). Requiere OpenSpec (SDD) + TDD según AGENTS.md. Sin cambios de API externa ni de config.

## 1. Objetivo

En la expansión del tier de pago, el dedup por identidad canónica elige UN representante por grupo de alias equivalentes y descarta el resto ANTES de aplicar blacklist y gate. Si el representante elegido está en blacklist (o lo excluye el gate) pero OTRO alias del mismo grupo sí es elegible, el grupo entero se pierde y un candidato válido queda descartado. Objetivo: elegir el representante entre las entradas que sobreviven a blacklist+gate, de modo que el grupo solo desaparece cuando TODOS sus alias están bloqueados.

## 2. Comportamiento actual (verificado en el código, post #94 y post merge #99)

En `expand_paid` (`src/discovery.rs:1849`), orden actual:

1. `sticky_model` leído de `paid_selections` (antes del dedup, para que el alias sticky sea representante).
2. `by_id` sobre el catálogo completo (para resolver ids en eventos aunque estén colapsados por dedup).
3. `classify_paid(catalog, PaidContext::with_cost_markup(...))` → `eligible_entries` (ordenados por blend efectivo, con markup #98).
4. `dedup_by_canonical(&eligible_entries, sticky)` (`src/discovery.rs:104`): por identidad canónica (`canonical_identity`/`canonical_slug`), elige representante por rank `(es_sticky, is_canonical)` y en última instancia primera aparición; devuelve `Vec<ModelEntry>` en orden de primera aparición del grupo. Descarta el resto de alias del grupo.
5. `blacklist.retain_eligible(&eligible_ids)` (`src/discovery.rs:1081`): filtra por ID de modelo (purga cooldowns vencidos al entrar). Marca por id vía `mark(model, cooldown)` (~L1055).
6. Gate global: `free_gate::evaluate(model.id, CandidateFeatures, context_length, criteria, request_tokens)` por candidato; cada exclusión se contabiliza con su motivo (`record_candidate_exclusion`).
7. Sin candidatos ⇒ se borra la selección persistida y se devuelve lista vacía. Si hay, `cheapest = candidates.first()`, comparación con sticky (`PaidSelection { model, blend efectivo, chosen_at }`, L1212; sin persistencia entre reinicios) e histéresis (`min_price_delta`, `reselect_interval`), `selection_event` y failover ordenado con el elegido al frente.

Doc en `dedup_by_canonical` (L100-103 aprox.): "El llamador debe pasar solo entradas ya elegibles: deduplicar antes de clasificar podría descartar la única entrada que clasifica."

### El fallo

Si el representante (p. ej. el canónico, o el sticky antiguo) está en blacklist o el gate lo excluye, el paso 5/6 lo elimina y con él a todo el grupo, aunque otro alias (mismo `canonical_slug`, otro id) pase ambos filtros. La mitigación sticky de #94 solo cubre el caso en que el sticky siga elegible; no cubre "representante bloqueado, alias sano disponible".

### Tests existentes relevantes

- `dedup_by_canonical_*` en `src/discovery.rs` (~L2556-2613): prefiere canónico aunque llegue tarde, conserva el primero si solo hay alias, prefiere sticky sobre canónico, sticky fuera del grupo no se fuerza.
- `blacklist_retain_eligible_filters_blocked` (~L2385) y purga de cooldowns.
- Tests de registry en `tests/discovery.rs` (~L517-839): dedup por alias, estabilidad sticky, colapso de alias pagados.
- Hueco #97: ningún test con "representante en blacklist/gate + otro alias del grupo elegible ⇒ el grupo sobrevive con el alias sano" a nivel de `expand_paid`.

## 3. Diseño propuesto (opción A del issue: filtrar antes de deduplicar)

Reordenar `expand_paid` para aplicar blacklist y gate sobre `eligible_entries` ANTES de `dedup_by_canonical`, y deduplicar solo entre supervivientes:

1. `classify_paid` → `eligible_entries` (sin cambios; sigue DESPUÉS del dedup en el sentido de que el dedup nunca va sobre el catálogo completo — la invariante del doc comment se mantiene: solo se dedup entre entradas que classify_paid ya aceptó).
2. **Blacklist**: `retain_eligible` sobre los ids de `eligible_entries` (purga de cooldowns igual que ahora). Se conservan las entries cuyo id no está bloqueado.
3. **Gate**: `free_gate::evaluate` por entry superviviente (mismos `CandidateFeatures`, `context_length`, `criteria`, `request_tokens`); cada exclusión se contabiliza con su motivo como hoy. (Consecuencia aceptada: el contador de exclusiones puede contar alias individuales en vez de solo representantes; es más fiel a "qué se excluyó y por qué" y no cambia decisiones. Si algún test fija conteos exactos, actualizarlo justificándolo.)
4. `dedup_by_canonical(&survivors, sticky)` sin cambios de firma ni de rank: el sticky solo puede ser representante si sobrevive (si está bloqueado, manda canónico/primero superviviente — exactamente el comportamiento buscado); si el sticky sobrevive, sigue ganando como hoy (#94 intacto).
5. Resto del flujo igual: `candidates` = ids deduplicados en orden (primera aparición del grupo entre supervivientes en el orden de `classify_paid`), cheapest/sticky/histéresis/blend efectivo (#98)/`selection_event`/failover sin cambios. `by_id` sigue sobre el catálogo completo.

Por qué esta opción y no "reintentar representante" (opción B): es un reordenamiento localizado en un solo punto de `expand_paid`, sin nueva maquinaria de grupos (hoy `dedup_by_canonical` devuelve solo representantes, no el grupo completo; reintentar exigiría exponer/re-walkear grupos tras dos filtros distintos — blacklist y gate — con más superficie de error). La opción A además respeta la invariante ya documentada ("pasar solo entradas ya elegibles al dedup") extendiéndola de classify al resto de filtros.

### Casos borde a fijar en la spec/tests

- Grupo con todos los alias bloqueados (blacklist o gate) ⇒ el grupo no aparece (comportamiento actual, regresión).
- Representante canónico en blacklist, alias sano ⇒ sobrevive el alias sano como representante.
- Sticky en blacklist, canónico sano ⇒ sobrevive el grupo con el canónico (sticky solo manda si sobrevive).
- Gate excluye al representante (p. ej. inestable) pero no al alias ⇒ sobrevive el grupo (caso simétrico a blacklist).
- Sin bloqueos ⇒ resultado idéntico al actual (mismos representantes, mismo orden) — regresión de los tests de dedup/sticky de #94.
- Cooldown expirado: la purga de `retain_eligible` ocurre igualmente al entrar (sin cambios).

### Fuera de alcance

- Tier free (`expand` análogo L1805): el issue es de tier de pago; NO tocar el flujo free en este change (si el mismo patrón aplica, será otro issue).
- Cambios en `dedup_by_canonical` (firma/rank), en blacklist (mark/retain), en `free_gate::evaluate`, en config, o en el markup de #98.
- Persistencia de selección entre reinicios (hoy no existe; no introducirla).

## 4. Flujo OpenSpec (obligatorio, antes de código)

1. `openspec new change paid-group-survives-blacklist`.
2. `proposal.md`: intent (no perder el grupo canónico cuando el representante está bloqueado), scope (solo reordenación de filtros en `expand_paid`), non-goals (sin tocar tier free, dedup internals, blacklist/gate APIs, config ni coste #98), impact (`src/discovery.rs` únicamente en producción; tests en `src/discovery.rs` y/o `tests/discovery.rs`).
3. Delta de spec (módulo `routing` o el que cubra discovery en `openspec/specs/`) con formato `### Requirement:` + `#### Scenario:` y SHALL/MUST: requisitos sobre orden de filtros (blacklist y gate antes del dedup en tier de pago), supervivencia del grupo con alias sano, sticky solo si sobrevive, regresión sin bloqueos y grupo totalmente bloqueado ausente.
4. `tasks.md` con el checklist TDD de la sección 5.
5. `openspec validate <change>` en verde. **STOP: aprobación explícita del usuario** antes de tests/código.

## 5. Tareas TDD

### RED (tests que deben fallar primero, a nivel `expand_paid`/registry con el harness existente)

- [ ] `paid_group_survives_when_canonical_representative_blacklisted`: dos alias del mismo slug elegibles por classify; el canónico (representante sin sticky) marcado en blacklist ⇒ la expansión devuelve el grupo con el alias no canónico.
- [ ] `paid_group_survives_when_sticky_blacklisted`: el alias sticky está en blacklist y el canónico no ⇒ sobrevive el grupo representado por el canónico.
- [ ] `paid_group_survives_when_representative_excluded_by_gate`: representante excluido por gate (p. ej. `exclude_unstable` con el canónico inestable y el alias estable, según las features existentes) ⇒ sobrevive el alias.
- [ ] `paid_group_absent_when_all_aliases_blocked`: todos los alias en blacklist ⇒ el grupo no aparece en la salida (regresión del comportamiento actual).
- [ ] Regresión sin bloqueos: tests existentes de dedup/sticky (#94) siguen verdes sin modificarlos (salvo conteos de exclusión del gate si el reordenamiento los cambia; si ocurre, actualizarlos justificando el cambio de 1 por representante a 1 por alias excluido).

Verificar RED: los tests nuevos fallan, el resto de la suite sigue en verde.

### GREEN (implementación mínima)

- [ ] En `expand_paid` (`src/discovery.rs` ~L1876-1917): aplicar `blacklist.retain_eligible` y el retain del gate sobre `eligible_entries` antes de `dedup_by_canonical`; construir `candidates` desde las entries supervivientes deduplicadas conservando el orden de `classify_paid`.
- [ ] Actualizar el comentario sobre el orden dedup/elegibilidad en `expand_paid` y, si procede, el doc de `dedup_by_canonical` ("entradas ya elegibles" ahora incluye blacklist+gate), sin cambiar su firma ni rank.
- [ ] `cargo test` verde; `cargo check` sin warnings nuevos.

### REFACTOR

- [ ] `cargo fmt` + `cargo clippy -- -D warnings`; re-correr tests.
- [ ] Revisar que no queda ningún otro consumidor del orden viejo (buscar `dedup_by_canonical(` y `retain_eligible(` con rg: solo deben quedar `expand_paid` para pago y la ruta free intacta).
- [ ] Auditoría `@rust-reviewer` del diff (foco: orden de filtros, conteos de exclusión del gate, sticky, eventos de selección con `by_id` completo).

### Cierre

- [ ] Actualizar `docs/dedup-openrouter-aliases.md` (follow-up de #94 → resuelto en #97: nueva sección con el orden de filtros y el caso cubierto) — no crear doc nuevo salvo que se prefiera `docs/<feature>.md` enlazado.
- [ ] Marcar tareas, `openspec archive paid-group-survives-blacklist`, renombrar este plan a `plans/PLAN-031-ARCHIVED.md`, actualizar `HANDOFF.md` (#97 hecho, siguiente paso el que indique el usuario).
- [ ] Commits gitmoji (`🐛 fix(discovery): ...` + `📝 docs(openspec): ...`), push y PR a `development` con `Refs #97`.

## 6. Validación (CLI, obligatoria)

```bash
cargo test
cargo clippy -- -D warnings
cargo fmt --check
openspec validate paid-group-survives-blacklist   # antes del archive
```

## 7. Riesgos y decisiones

- **Conteos de métricas del gate**: al filtrar antes del dedup, `record_candidate_exclusion` puede contar más exclusiones (una por alias excluido, no una por representante). Es informativo, no afecta a decisiones; se documenta en la spec y se ajustan tests que fijen conteos.
- **Orden de failover**: el orden del grupo pasa a ser el de su primer alias superviviente en el orden de `classify_paid` (precio efectivo). Sin bloqueos, idéntico al actual. Con bloqueos, el grupo puede aparecer ligeramente más tarde (su representante efectivo es más caro): correcto por coste real (#98).
- **Purga de blacklist**: `retain_eligible` purga cooldowns al entrar; llamarlo sobre todas las entries elegibles (no solo representantes) no cambia la semántica, solo amplía la lista filtrada.
- **Invariante del dedup**: sigue prohibido deduplicar sobre el catálogo completo; el dedup va tras classify_paid Y tras blacklist+gate. Si en el futuro aparece otro filtro post-classify, debe ir antes del dedup o documentarse la excepción.
- **Tier free fuera de alcance**: se asume el mismo patrón latente en la ruta free; se deja follow-up explícito en el doc para decidir si merece issue propio.

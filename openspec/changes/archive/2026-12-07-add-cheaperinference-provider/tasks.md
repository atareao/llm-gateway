# Tasks: Proveedor CheaperInference y arbitraje de precio

Refs: issue #77.

## 1. Tests (RED)

- [x] 1.1 `tests/providers.rs` (o `src/providers/` unit): parser del catálogo de CheaperInference sobre fixtures reales (`type`, `features: tool-use`, `capabilities.streaming`, `is_free`, precios string → f64 USD/1M, precios efectivos vs `list_*`).
- [x] 1.2 Parser descarta modelos `type != "text"` (embedding, image, rerank...).
- [x] 1.3 Unit: normalización de identidad canónica OpenRouter (`vendor/model:tag` → `model`) y CheaperInference (id tal cual), case-insensitive.
- [x] 1.4 Unit: tabla `model_aliases` agrupa slugs cualificados; slug duplicado en dos entradas → error de validación.
- [x] 1.5 Unit: arbitraje — mismo modelo canónico en dos proveedores → primero el más barato; empate → orden de config; `-batch` no se deduplica; grupo conserva posición del primer candidato.
- [x] 1.6 Unit: candidato con gate de cuota cerrado no participa; pasa al siguiente más barato disponible.
- [x] 1.7 Integración: mock de catálogo CI + mock de chat completions; petición que exige tool call solo produce candidatos con `tool-use`.
- [x] 1.8 Integración: catálogo CI caído → la ruta sigue sirviendo con OpenRouter; evento de descubrimiento con `provider="cheaperinference"`.
- [x] 1.9 Integración: `api_key_env` sin resolver → exclusión con `missing_api_key`, resto de la ruta OK.
- [x] 1.10 Integración métricas: `provider="cheaperinference"` en `llm_gateway_backend_attempts_total`, gauges de precio y evento `gateway_requests`.
- [x] 1.11 Regresión: rutas `static`, `openrouter_free` y `openrouter_paid` existentes sin cambio de comportamiento ni de orden.

## 2. Implementación (GREEN)

- [x] 2.1 `src/providers/mod.rs`: `ProviderModel` y trait `Provider`.
- [x] 2.2 `src/providers/openrouter.rs`: implementación migrada de `fetch_catalog` (preservando cache/cuota de `discovery.rs`).
- [x] 2.3 `src/providers/cheaperinference.rs`: parser + fetch de `/api/v1/models` con Bearer.
- [x] 2.4 `src/config.rs`: `BackendKind::CheaperInference`, validaciones y `model_aliases` opcional con validación de duplicados.
- [x] 2.5 `src/proxy.rs`: `expand_backends` asigna identidad canónica, agrupa y ordena por precio con desempate estable.
- [x] 2.6 `src/metrics.rs` + ledger: atributo `provider` en attempts, gauges y evento.
- [x] 2.7 `gateway.yaml.example`: backend `cheaperinference` de ejemplo + `model_aliases`.
- [x] 2.8 `cargo test` en verde.

## 3. Limpieza (REFACTOR)

- [x] 3.1 `cargo fmt --check`.
- [x] 3.2 `cargo clippy --all-targets -- -D warnings`.
- [x] 3.3 `cargo test` completo sin regresiones (`tests/dynamic_routing.rs`, `tests/stream.rs`, `tests/metrics.rs`).

## 4. Documentación y despliegue

- [x] 4.1 Documentar el proveedor, `model_aliases` y el atributo `provider` en `README.md`/`docs/`.
- [x] 4.2 Desplegar en producción con `CHEAPERINFERENCE_API_KEY` vía crypta y verificar arbitraje real en las métricas.
- [x] 4.3 PR a `development` y `openspec archive add-cheaperinference-provider`.

## 5. Hallazgos de auditoría (`rust-reviewer`: CAMBIOS REQUERIDOS)

- [x] 5.1 **CRÍTICO — precios de OpenRouter no llegaban al arbitraje** (`proxy::arbitrate_candidates`): los candidatos OR entraban con `unwrap_or((0.0, 0.0))` ⇒ `is_free=true` y ganaban siempre los grupos mixtos. FIX: precio real vía `candidate_price` (fallback al snapshot OR) y precio desconocido ⇒ `(f64::INFINITY, f64::INFINITY)` con `is_free = price == Some((0.0, 0.0))` (desconocido nunca es gratis). Tests: integración grupo mixto natural (CI barato gana, OR sin intentos; CI `503` ⇒ failover a OR con `failover_total=1`), grupo mixto vía `model_aliases`, y unit en `src/proxy.rs` (desconocido no gana como free; grupo mixto con orden y precios afirmados).
- [x] 5.2 **ALTO — coherencia de URLs**: el texto de `proposal.md` y `specs/gateway/spec.md` corregido a `GET {base_url}/v1/models` / `POST {base_url}/v1/chat/completions` con `base_url` = host de la API (ambos hosts `api.` y `www.` responden 200, verificado con la API real). Docstring de `CheaperInferenceProvider::new` corregido: el proveedor recibe el host **sin** prefijo y añade `/v1` (helper compartido `cheaperinference::api_base`, usado también por el warmup). Test de contrato: el mock registra los paths exactos `/v1/models` + `/v1/chat/completions`.
- [x] 5.3 **ALTO — `parse_price`**: `"NaN"`/`"inf"`/negativos parseaban y ausente ⇒ `0.0` (envenenaba blend y ledger). FIX: `parse.ok().filter(|v| v.is_finite() && *v >= 0.0)`; precio ausente/inválido = desconocido (`f64::INFINITY`), coherente con 5.1 y con el invariante de `discovery::price_field`. Test: `"NaN"`, `"-1"`, campo ausente ⇒ precio desconocido (no gratuito), `0.0` legítimo se conserva.
- [x] 5.4 **MENOR — streaming**: `record_selected_price` gateado con `status.is_success()` en el camino de streaming, igual que el no-stream.
- [x] 5.5 **MENOR — `AliasError` silenciado** (`AppState::new`): `tracing::error!` con el detalle en vez de `.ok()`.
- [x] 5.6 **MENOR — warmup sobre CI**: `warmup.rs` usaba `{base}/chat/completions` sin `/v1`; normaliza con el mismo helper `api_base`. Test: el warmup CI pide `/v1/chat/completions`.
- [x] 5.7 **MENOR — sin cablear (solo documentado)**: doc comment de migración por fases en `src/providers/openrouter.rs` (fase 1 catálogo vía provider; integración completa del pipeline OR como follow-up).
- [x] 5.8 **MENOR — sin reimplementar (solo documentado)**: `Catalogs::ensure` bloqueante vs stale-while-revalidate como follow-up conocido en `design.md`.
- [x] 5.9 **Quick wins**: sin `expect("snapshot recién escrito")` (clone del `Arc`); `classify::COMPLETION_WEIGHT` en el blend del arbitraje; `debug_assert_eq!(positions.len(), arbitrated.len())`; un solo `warn!` en `missing_api_key` de CI (el caso «env sin resolver» ya avisa en `resolve_api_key_env`); brazos explícitos `OpenrouterFree | OpenrouterPaid` y `Static` en `expand_backends`.
- [x] 5.10 Verificación: `cargo fmt --check` limpio, `cargo clippy --all-targets -- -D warnings` limpio, `cargo test --no-fail-fast` completo (462 passed / 0 failed), tests de grupo mixto repetidos 8× sin flakes.

## Verificación
Despliegue 2026-12-07 (binario release, key vía crypta en llm-gateway.env, backend cheaperinference añadido a rutas architect/code/writer)
E2E (petición code → outcome=success provider=openrouter, arbitraje activo: OR 0.0471 vs CI 0.095 USD/M en glm-5.3-flash, OR ganó por precio)
Auditoría @rust-reviewer resuelta (crítico precios OR + altos 2/3 corregidos con tests de grupo mixto)
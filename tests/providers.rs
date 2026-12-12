//! Tests RED del proveedor CheaperInference y del arbitraje de precio
//! (change `add-cheaperinference-provider`, issue #77, tasks 1.1–1.6).
//!
//! Los fixtures replican la forma del catálogo real de CheaperInference
//! (`GET /api/v1/models`; ver `/tmp/opencode/ci_models.json`, 725 modelos):
//! precios como strings decimales **efectivos** con `discount_percent` y
//! `list_*` distintos, `features` con `tool-use`, `capabilities.streaming` e
//! `is_free`. Los ids de modelos provienen del catálogo real.
//!
//! Fase RED: todo el comportamiento vive en stubs `todo!()` de
//! `src/providers/`; cada test falla con pánico hasta GREEN.

use std::collections::HashMap;

use llm_gateway_rs::config::BackendKind;
use llm_gateway_rs::providers::{self, AliasTable, ArbitrationCandidate, ProviderModel};

// ---------------------------------------------------------------------------
// Fixtures (forma del catálogo real de CheaperInference)
// ---------------------------------------------------------------------------

/// Entrada de texto con `tool-use`/`reasoning`, streaming, de pago, con
/// descuento del 35 %: el precio efectivo (`0.812500`) difiere del de lista
/// (`1.250000`). Ids y precios tomados del catálogo real.
const TEXT_WITH_TOOLS: &str = r#"
{
    "id": "deepseek-v3.1",
    "context_length": 128000,
    "object": "model",
    "owned_by": "DeepSeek",
    "type": "text",
    "supported_endpoints": ["/v1/chat/completions"],
    "capabilities": {"vision": false, "video": false, "reasoning": true,
                     "streaming": true, "image_generation": false,
                     "image_edit": false},
    "features": ["tool-use", "reasoning", "structured-output", "context-128k"],
    "is_free": false,
    "pricing": {
        "currency": "USD",
        "input_per_million": "0.812500",
        "output_per_million": "1.625000",
        "discount_percent": "35.00",
        "list_input_per_million": "1.250000",
        "list_output_per_million": "2.500000"
    }
}"#;

/// Modelo free real del catálogo (`is_free: true`, precios a cero, con
/// `tool-use` y streaming).
const TEXT_FREE: &str = r#"
{
    "id": "beam-contributor",
    "context_length": 128000,
    "type": "text",
    "capabilities": {"vision": false, "video": false, "reasoning": true,
                     "streaming": true, "image_generation": false,
                     "image_edit": false},
    "features": ["reasoning", "tool-use", "structured-output"],
    "is_free": true,
    "pricing": {
        "input_per_million": "0.000000",
        "output_per_million": "0.000000",
        "discount_percent": "0.00"
    }
}"#;

/// Texto sin `tool-use` (features reales del `claude-haiku-5.5`) y precios
/// efectivos del catálogo real.
const TEXT_WITHOUT_TOOLS: &str = r#"
{
    "id": "claude-haiku-5.5",
    "context_length": 200000,
    "type": "text",
    "capabilities": {"vision": true, "video": false, "reasoning": true,
                     "streaming": true, "image_generation": false,
                     "image_edit": false},
    "features": ["image-input", "reasoning", "context-128k", "context-1m"],
    "is_free": false,
    "pricing": {
        "input_per_million": "0.068328",
        "output_per_million": "0.341640",
        "discount_percent": "0.00"
    }
}"#;

/// Variante `-batch` del anterior: mismo slug base, precio propio de batch
/// (catálogo real). No se deduplica contra el modelo base (D3).
const TEXT_BATCH: &str = r#"
{
    "id": "claude-haiku-5.5-batch",
    "context_length": 200000,
    "type": "text",
    "capabilities": {"vision": true, "video": false, "reasoning": true,
                     "streaming": true, "image_generation": false,
                     "image_edit": false},
    "features": ["image-input", "reasoning", "context-128k", "context-1m"],
    "is_free": false,
    "pricing": {
        "input_per_million": "0.042500",
        "output_per_million": "0.212500",
        "discount_percent": "15.00",
        "list_input_per_million": "0.050000",
        "list_output_per_million": "0.250000"
    }
}"#;

/// Texto con streaming desactivado (sintético, forma del catálogo real).
const TEXT_WITHOUT_STREAMING: &str = r#"
{
    "id": "acme-legacy",
    "context_length": 8192,
    "type": "text",
    "capabilities": {"vision": false, "video": false, "reasoning": false,
                     "streaming": false, "image_generation": false,
                     "image_edit": false},
    "features": ["tool-use"],
    "is_free": false,
    "pricing": {
        "input_per_million": "1.000000",
        "output_per_million": "3.000000",
        "discount_percent": "0.00"
    }
}"#;

/// Modelos no-text que el parser debe descartar (ids reales del catálogo).
const EMBEDDING: &str = r#"{"id": "all-minilm-l6-v2", "type": "embedding",
    "is_free": false, "features": [], "capabilities": {"streaming": false},
    "pricing": {"input_per_million": "0.000000", "output_per_million": "0.000000"}}"#;
const IMAGE: &str = r#"{"id": "flux-2-klein-4b", "type": "image",
    "is_free": false, "features": [], "capabilities": {"streaming": false},
    "pricing": {"input_per_million": "0.020000", "output_per_million": "0.000000"}}"#;
const RERANK: &str = r#"{"id": "rerank-model", "type": "rerank",
    "is_free": false, "features": [], "capabilities": {"streaming": false},
    "pricing": {"input_per_million": "0.000000", "output_per_million": "0.000000"}}"#;

/// Catálogo completo con las entradas anteriores.
fn ci_catalog() -> String {
    format!(
        r#"{{"object": "list", "data": [{TEXT_WITH_TOOLS}, {TEXT_FREE}, {TEXT_WITHOUT_TOOLS}, {TEXT_BATCH}, {TEXT_WITHOUT_STREAMING}, {EMBEDDING}, {IMAGE}, {RERANK}]}}"#
    )
}

/// Parsea el catálogo y devuelve la entrada con el id dado.
fn find<'a>(models: &'a [ProviderModel], id: &str) -> &'a ProviderModel {
    models
        .iter()
        .find(|model| model.id == id)
        .unwrap_or_else(|| panic!("no está el modelo {id}: {models:?}"))
}

// ---------------------------------------------------------------------------
// 1.1 / 1.2 — Parser del catálogo de CheaperInference
// ---------------------------------------------------------------------------

/// Scenario: Precios efectivos — `input_per_million` (ya descontado), nunca
/// `list_input_per_million`.
#[test]
fn parse_catalog_maps_effective_prices_not_list_prices() {
    let models =
        providers::cheaperinference::parse_catalog(&ci_catalog()).expect("catálogo de CI válido");

    let model = find(&models, "deepseek-v3.1");
    assert_eq!(
        model.input_price_per_m, 0.8125,
        "precio efectivo de entrada, no el de lista (1.25)"
    );
    assert_eq!(
        model.output_price_per_m, 1.625,
        "precio efectivo de salida, no el de lista (2.5)"
    );
}

/// El precio con descuento del batch también es el efectivo, y la precisión
/// decimal del string se respeta (f64 USD/1M).
#[test]
fn parse_catalog_keeps_batch_variant_with_its_own_effective_prices() {
    let models =
        providers::cheaperinference::parse_catalog(&ci_catalog()).expect("catálogo de CI válido");

    assert_eq!(
        find(&models, "claude-haiku-5.5").input_price_per_m,
        0.068328
    );
    assert_eq!(
        find(&models, "claude-haiku-5.5").output_price_per_m,
        0.34164
    );
    assert_eq!(
        find(&models, "claude-haiku-5.5-batch").input_price_per_m,
        0.0425
    );
    assert_eq!(
        find(&models, "claude-haiku-5.5-batch").output_price_per_m,
        0.2125
    );
    assert_eq!(
        find(&models, "claude-haiku-5.5-batch").context_length,
        Some(200_000)
    );
}

/// Flags: `tool-use` en `features`, `capabilities.streaming` e `is_free`.
#[test]
fn parse_catalog_maps_tool_use_streaming_and_free_flags() {
    let models =
        providers::cheaperinference::parse_catalog(&ci_catalog()).expect("catálogo de CI válido");

    let tools = find(&models, "deepseek-v3.1");
    assert!(tools.tool_use, "features con tool-use ⇒ tool_use=true");
    assert!(tools.streaming, "capabilities.streaming ⇒ streaming=true");
    assert!(!tools.is_free, "is_free: false ⇒ is_free=false");

    let free = find(&models, "beam-contributor");
    assert!(free.is_free, "is_free: true se toma del campo homónimo");
    assert_eq!(free.input_price_per_m, 0.0, "modelo free ⇒ precio 0");
    assert!(free.tool_use);

    let no_tools = find(&models, "claude-haiku-5.5");
    assert!(!no_tools.tool_use, "features sin tool-use ⇒ tool_use=false");

    let no_stream = find(&models, "acme-legacy");
    assert!(!no_stream.streaming, "capabilities.streaming=false ⇒ false");
}

/// Scenario: solo `type=="text"` — embedding, image y rerank no producen
/// candidato.
#[test]
fn parse_catalog_excludes_non_text_models() {
    let models =
        providers::cheaperinference::parse_catalog(&ci_catalog()).expect("catálogo de CI válido");

    let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
    assert!(
        !ids.contains(&"all-minilm-l6-v2"),
        "embedding descartado: {ids:?}"
    );
    assert!(
        !ids.contains(&"flux-2-klein-4b"),
        "image descartado: {ids:?}"
    );
    assert!(!ids.contains(&"rerank-model"), "rerank descartado: {ids:?}");
    assert_eq!(
        ids.len(),
        5,
        "solo las 5 entradas text del fixture: {ids:?}"
    );
}

// ---------------------------------------------------------------------------
// Auditoría — parse_price: precio inválido o ausente = desconocido (nunca 0.0)
// ---------------------------------------------------------------------------

/// Catálogo mínimo con precios inválidos: `"NaN"`, `"-1"` y un modelo sin
/// bloque `pricing`.
fn ci_catalog_invalid_prices() -> String {
    r#"{"object": "list", "data": [
            {"id": "acme-nan", "type": "text", "features": [], "is_free": false,
              "pricing": {"input_per_million": "NaN", "output_per_million": "1.0"}},
            {"id": "acme-negative", "type": "text", "features": [], "is_free": false,
              "pricing": {"input_per_million": "-1", "output_per_million": "-2"}},
            {"id": "acme-no-pricing", "type": "text", "features": [], "is_free": false},
            {"id": "acme-valid-zero", "type": "text", "features": [], "is_free": true,
              "pricing": {"input_per_million": "0.000000", "output_per_million": "0.000000"}}
        ]}"#
    .to_owned()
}

/// Un precio no finito (`NaN`/`inf`), negativo o ausente es **desconocido**
/// (`f64::INFINITY`), no `0.0`: envenenaría el blend del arbitraje y el ledger,
/// y el modelo ganaría por «gratuito» de forma falsa (mismo invariante que
/// `discovery::price_field`). El `0.0` legítimo se conserva.
#[test]
fn parse_catalog_marks_missing_or_invalid_prices_as_unknown_not_free() {
    let models = providers::cheaperinference::parse_catalog(&ci_catalog_invalid_prices())
        .expect("catálogo de CI válido");

    let nan = find(&models, "acme-nan");
    assert!(
        nan.input_price_per_m.is_infinite(),
        "'NaN' es un precio desconocido, no 0.0 ni NaN: {}",
        nan.input_price_per_m
    );
    assert_eq!(
        nan.output_price_per_m, 1.0,
        "un campo inválido no invalida a su pareja válida"
    );

    let negative = find(&models, "acme-negative");
    assert!(
        negative.input_price_per_m.is_infinite(),
        "un precio negativo es desconocido: {}",
        negative.input_price_per_m
    );
    assert!(
        negative.output_price_per_m.is_infinite(),
        "un precio negativo es desconocido: {}",
        negative.output_price_per_m
    );

    let missing = find(&models, "acme-no-pricing");
    assert!(
        missing.input_price_per_m.is_infinite() && missing.output_price_per_m.is_infinite(),
        "sin bloque pricing el precio es desconocido, nunca gratuito: {missing:?}"
    );

    let zero = find(&models, "acme-valid-zero");
    assert_eq!(
        zero.input_price_per_m, 0.0,
        "el 0.0 legítimo (modelo free real) se conserva"
    );
    assert_eq!(zero.output_price_per_m, 0.0);
}

// ---------------------------------------------------------------------------
// 1.3 — Identidad canónica
// ---------------------------------------------------------------------------

/// OpenRouter `vendor/model:tag` → `model` (pierde vendor y tag).
#[test]
fn canonical_id_for_openrouter_drops_vendor_and_tag() {
    assert_eq!(
        providers::canonical_id(
            BackendKind::OpenrouterFree,
            "deepseek/deepseek-chat-v3.1:free",
            None
        ),
        "deepseek-chat-v3.1"
    );
    assert_eq!(
        providers::canonical_id(BackendKind::OpenrouterPaid, "acme/flash-a:latest", None),
        "flash-a"
    );
    assert_eq!(
        providers::canonical_id(BackendKind::OpenrouterPaid, "vendor/model", None),
        "model",
        "sin :tag también pierde el vendor"
    );
}

/// CheaperInference: el id tal cual, en minúsculas.
#[test]
fn canonical_id_for_cheaperinference_is_the_lowercase_id() {
    assert_eq!(
        providers::canonical_id(BackendKind::CheaperInference, "Claude-Haiku-5.5", None),
        "claude-haiku-5.5"
    );
    assert_eq!(
        providers::canonical_id(
            BackendKind::CheaperInference,
            "claude-haiku-5.5-batch",
            None
        ),
        "claude-haiku-5.5-batch",
        "el sufijo -batch es parte de la identidad"
    );
}

/// La comparación es insensible a mayúsculas en ambos proveedores.
#[test]
fn canonical_id_is_case_insensitive() {
    assert_eq!(
        providers::canonical_id(
            BackendKind::OpenrouterFree,
            "DEEPSEEK/DeepSeek-Chat:FREE",
            None
        ),
        providers::canonical_id(
            BackendKind::OpenrouterFree,
            "deepseek/deepseek-chat:free",
            None
        )
    );
    assert_eq!(
        providers::canonical_id(BackendKind::CheaperInference, "DEEPSEEK-V3.1", None),
        providers::canonical_id(BackendKind::CheaperInference, "deepseek-v3.1", None)
    );
}

// ---------------------------------------------------------------------------
// 1.4 — model_aliases
// ---------------------------------------------------------------------------

/// Ejemplo del spec: slugs cualificados de dos proveedores agrupados bajo una
/// identidad canónica.
fn spec_aliases() -> HashMap<String, Vec<String>> {
    HashMap::from([(
        "deepseek-chat-v3.1".to_owned(),
        vec![
            "openrouter:deepseek/deepseek-chat-v3.1".to_owned(),
            "cheaperinference:deepseek-v3.1".to_owned(),
        ],
    )])
}

/// La tabla agrupa slugs cualificados: ambos slugs del ejemplo del spec
/// comparten identidad canónica.
#[test]
fn alias_table_groups_qualified_slugs_under_one_canonical() {
    let table =
        providers::build_alias_table(&spec_aliases()).expect("aliases del spec son válidos");

    let openrouter = providers::canonical_id(
        BackendKind::OpenrouterPaid,
        "deepseek/deepseek-chat-v3.1",
        Some(&table),
    );
    let ci = providers::canonical_id(BackendKind::CheaperInference, "deepseek-v3.1", Some(&table));
    assert_eq!(openrouter, ci, "ambos slugs comparten identidad canónica");
    assert_eq!(openrouter, "deepseek-chat-v3.1");
}

/// El alias gana a la canonicalización natural: un slug OpenRouter puede
/// agruparse con una identidad distinta a su canónico natural.
#[test]
fn alias_table_overrides_natural_canonical() {
    let table = providers::build_alias_table(&HashMap::from([(
        "deepseek".to_owned(),
        vec!["openrouter:deepseek/deepseek-chat-v3.1".to_owned()],
    )]))
    .expect("alias simple válido");

    assert_eq!(
        providers::canonical_id(
            BackendKind::OpenrouterPaid,
            "deepseek/deepseek-chat-v3.1",
            Some(&table),
        ),
        "deepseek",
        "el alias reescribe el canónico natural (deepseek-chat-v3.1)"
    );
    // Sin alias, la canonicalización natural no cambia.
    assert_eq!(
        providers::canonical_id(BackendKind::OpenrouterPaid, "acme/flash-a", Some(&table)),
        "flash-a"
    );
}

/// Un slug en dos entradas ⇒ error de validación de config al arrancar, con
/// el slug y las dos identidades en el mensaje.
#[test]
fn alias_table_rejects_slug_declared_in_two_entries() {
    let aliases = HashMap::from([
        (
            "deepseek-chat-v3.1".to_owned(),
            vec!["openrouter:deepseek/deepseek-chat-v3.1".to_owned()],
        ),
        (
            "deepseek-duplicado".to_owned(),
            vec!["openrouter:deepseek/deepseek-chat-v3.1".to_owned()],
        ),
    ]);

    let error = providers::build_alias_table(&aliases).expect_err("slug duplicado debe rechazarse");

    assert_eq!(error.slug, "openrouter:deepseek/deepseek-chat-v3.1");
    assert_eq!(error.canonical_a, "deepseek-chat-v3.1");
    assert_eq!(error.canonical_b, "deepseek-duplicado");
    let message = error.to_string();
    assert!(
        message.contains("openrouter:deepseek/deepseek-chat-v3.1"),
        "el mensaje identifica el slug: {message}"
    );
}

/// Una tabla vacía es válida y no reescribe nada.
#[test]
fn empty_alias_table_is_valid_and_leaves_natural_canonical() {
    let table = providers::build_alias_table(&HashMap::new()).expect("tabla vacía válida");
    assert_eq!(
        providers::canonical_id(BackendKind::OpenrouterFree, "dyn/aa:free", Some(&table)),
        "aa"
    );
}

// ---------------------------------------------------------------------------
// 1.5 / 1.6 — Arbitraje de precio
// ---------------------------------------------------------------------------

/// Builder de candidatos para el arbitraje (los precios van en USD/1M; el
/// blend del ledger es `0.75·pin + 0.25·pout`).
#[allow(clippy::too_many_arguments)]
fn candidate(
    canonical: &str,
    provider: &'static str,
    model_id: &str,
    is_free: bool,
    input_price_per_m: f64,
    output_price_per_m: f64,
    config_order: usize,
    available: bool,
) -> ArbitrationCandidate {
    ArbitrationCandidate {
        canonical: canonical.to_owned(),
        provider,
        model_id: model_id.to_owned(),
        is_free,
        input_price_per_m,
        output_price_per_m,
        config_order,
        available,
        cost_markup: 0.0,
    }
}

fn openrouter() -> &'static str {
    providers::provider_name(BackendKind::OpenrouterPaid)
}

fn cheaperinference() -> &'static str {
    providers::provider_name(BackendKind::CheaperInference)
}

/// El nombre de proveedor que van a usar las métricas (D4) es estable.
#[test]
fn provider_names_are_stable() {
    assert_eq!(providers::provider_name(BackendKind::Static), "static");
    assert_eq!(openrouter(), "openrouter");
    assert_eq!(cheaperinference(), "cheaperinference");
}

/// Scenario: Mismo modelo canónico en dos proveedores gana el más barato
/// (precios del spec: OpenRouter 1.25/2.5, CI 0.8125/1.625).
#[test]
fn arbitration_prefers_cheapest_provider_for_same_canonical() {
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "deepseek-chat-v3.1",
                openrouter(),
                "deepseek/deepseek-chat-v3.1",
                false,
                1.25,
                2.5,
                0,
                true,
            ),
            candidate(
                "deepseek-chat-v3.1",
                cheaperinference(),
                "deepseek-v3.1",
                false,
                0.8125,
                1.625,
                1,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(ordered.len(), 2, "nada se descarta");
    assert_eq!(
        ordered[0].provider,
        cheaperinference(),
        "primero el más barato"
    );
    assert_eq!(ordered[1].provider, openrouter(), "fallback inmediato");
}

/// Scenario: empate de precio mantiene el orden de config.
#[test]
fn arbitration_tie_keeps_config_order() {
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "model-a",
                cheaperinference(),
                "model-a",
                false,
                1.0,
                1.0,
                1,
                true,
            ),
            candidate(
                "model-a",
                openrouter(),
                "vendor/model-a:latest",
                false,
                1.0,
                1.0,
                0,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(
        ordered[0].provider,
        openrouter(),
        "empate ⇒ gana la posición en la config (openrouter va antes)"
    );
    assert_eq!(ordered[1].provider, cheaperinference());
}

/// `is_free` siempre primero de su grupo aunque otro sea barato.
#[test]
fn arbitration_puts_free_models_first() {
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "model-a",
                openrouter(),
                "vendor/model-a:free",
                true,
                0.0,
                0.0,
                0,
                true,
            ),
            candidate(
                "model-a",
                cheaperinference(),
                "model-a",
                false,
                0.1,
                0.1,
                1,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(ordered[0].provider, openrouter(), "free primero");
    assert_eq!(ordered[1].provider, cheaperinference());
}

/// Scenario: sufijos de precio propio (`-batch`) no se deduplican; cada grupo
/// se arbitra por su cuenta.
#[test]
fn arbitration_does_not_dedupe_batch_suffix() {
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "claude-haiku-5.5",
                cheaperinference(),
                "claude-haiku-5.5",
                false,
                0.068328,
                0.34164,
                0,
                true,
            ),
            candidate(
                "claude-haiku-5.5",
                openrouter(),
                "acme/claude-haiku-5.5",
                false,
                0.2,
                0.4,
                1,
                true,
            ),
            candidate(
                "claude-haiku-5.5-batch",
                cheaperinference(),
                "claude-haiku-5.5-batch",
                false,
                0.0425,
                0.2125,
                0,
                true,
            ),
            candidate(
                "claude-haiku-5.5-batch",
                openrouter(),
                "acme/claude-haiku-5.5-batch",
                false,
                0.1,
                0.3,
                1,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(ordered.len(), 4, "cuatro candidatos, dos grupos");
    assert_eq!(
        ordered[0].model_id, "claude-haiku-5.5",
        "grupo base: más barato primero"
    );
    assert_eq!(ordered[1].model_id, "acme/claude-haiku-5.5");
    assert_eq!(
        ordered[2].model_id, "claude-haiku-5.5-batch",
        "grupo batch: más barato primero"
    );
    assert_eq!(ordered[3].model_id, "acme/claude-haiku-5.5-batch");
}

/// Scenario: los grupos conservan la posición del primer candidato en el orden
/// de expansión (failover estable entre grupos).
#[test]
fn arbitration_group_keeps_position_of_first_candidate() {
    // Expansión: X(barato) @0, Y @1, X(caro) @2. El grupo X ocupa la posición 0
    // (su primer candidato); el grupo Y, la 1.
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "model-x",
                cheaperinference(),
                "model-x",
                false,
                0.1,
                0.1,
                1,
                true,
            ),
            candidate(
                "model-y",
                openrouter(),
                "vendor/model-y",
                false,
                0.5,
                0.5,
                0,
                true,
            ),
            candidate(
                "model-x",
                openrouter(),
                "vendor/model-x",
                false,
                0.9,
                0.9,
                0,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(
        ordered[0].model_id, "model-x",
        "grupo X primero (posición 0)"
    );
    assert_eq!(
        ordered[0].provider,
        cheaperinference(),
        "dentro del grupo: más barato"
    );
    assert_eq!(
        ordered[1].model_id, "vendor/model-x",
        "el caro de X sigue en su grupo"
    );
    assert_eq!(
        ordered[2].model_id, "vendor/model-y",
        "grupo Y en la posición de su primer candidato"
    );
}

/// Scenario: candidato con gate de cuota cerrado no participa; el siguiente
/// más barato disponible sube a primero.
#[test]
fn arbitration_excludes_quota_gated_candidate() {
    let ordered = providers::arbitrate(
        vec![
            candidate(
                "deepseek-chat-v3.1",
                openrouter(),
                "deepseek/deepseek-chat-v3.1:free",
                true,
                0.0,
                0.0,
                0,
                false, // gate de cuota cerrado
            ),
            candidate(
                "deepseek-chat-v3.1",
                cheaperinference(),
                "deepseek-v3.1",
                false,
                0.8125,
                1.625,
                1,
                true,
            ),
            candidate(
                "deepseek-chat-v3.1",
                openrouter(),
                "deepseek/deepseek-chat-v3.1",
                false,
                1.25,
                2.5,
                0,
                true,
            ),
        ],
        &[],
    );

    assert_eq!(ordered.len(), 2, "el gated queda fuera: {ordered:?}");
    assert_eq!(
        ordered[0].provider,
        cheaperinference(),
        "sigue el más barato disponible"
    );
    assert_eq!(
        ordered[1].provider,
        openrouter(),
        "el OR de pago queda de fallback"
    );
}

/// La tabla de aliases se referencia por tipo para que el cambio de firma se
/// detecte en compilación (el `AliasTable` no es construible fuera de
/// `build_alias_table`).
#[test]
fn alias_table_is_opaque() {
    fn assert_not_constructible(table: Option<&AliasTable>) -> bool {
        table.is_none()
    }
    assert!(assert_not_constructible(None));
}

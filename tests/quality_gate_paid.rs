//! Tests de integración del quality gate `openrouter_paid`.
//!
//! Cubre escenarios de expansión y gate de pago que no están cubiertos por los
//! tests unitarios de `classify.rs`. Usa `classify_paid_detailed` directamente
//! sobre catálogos `Vec<ModelEntry>` mock (estilo de `tests/dynamic_routing.rs`
//! / `tests/quota_gate.rs`).
//!
//! NOTA (alcance): el harness de estos tests verifica la decisión de
//! clasificación/expansión (función pública). No se levanta un gateway HTTP
//! end-to-end para cada caso porque los escenarios del spec se ejercitan a nivel
//! de expansión del backend; la ruta end-to-end con backend paid ya está cubierta
//! por los tests de integración existentes del router/failover cuando aplica.

use llm_gateway_rs::classify::{PaidContext, PaidGateReason, classify_paid_detailed};
use llm_gateway_rs::config::{ClassifyOverrides, QualityGate};
use llm_gateway_rs::discovery::ModelEntry;
use serde_json::json;

fn paid_model_with_idx(id: &str, idx: u8, blend: f64, ctx_len: u32) -> ModelEntry {
    let raw_prompt = blend * 4.0 / 3.0;
    let raw_completion = blend * 1.0 / 3.0;
    ModelEntry {
        id: id.to_owned(),
        name: Some(id.to_owned()),
        context_length: Some(ctx_len),
        pricing: Some(llm_gateway_rs::discovery::Pricing {
            prompt: Some(json!(raw_prompt)),
            completion: Some(json!(raw_completion)),
        }),
        supported_parameters: Some(vec!["tools".to_owned(), "tool_choice".to_owned()]),
        benchmarks: Some(llm_gateway_rs::discovery::Benchmarks {
            artificial_analysis: Some(llm_gateway_rs::discovery::ArtificialAnalysis {
                coding_agent_index: Some(idx),
            }),
        }),
        canonical_slug: None,
        description: None,
    }
}

fn paid_model_unscored(id: &str, blend: f64, ctx_len: u32) -> ModelEntry {
    let raw_prompt = blend * 4.0 / 3.0;
    let raw_completion = blend * 1.0 / 3.0;
    ModelEntry {
        id: id.to_owned(),
        name: Some(id.to_owned()),
        context_length: Some(ctx_len),
        pricing: Some(llm_gateway_rs::discovery::Pricing {
            prompt: Some(json!(raw_prompt)),
            completion: Some(json!(raw_completion)),
        }),
        supported_parameters: Some(vec!["tools".to_owned(), "tool_choice".to_owned()]),
        benchmarks: None,
        canonical_slug: None,
        description: None,
    }
}

fn make_catalog(models: &[(&str, Option<u8>, f64, u32)]) -> Vec<ModelEntry> {
    models
        .iter()
        .map(|(id, idx, blend, ctx)| match idx {
            Some(i) => paid_model_with_idx(id, *i, *blend, *ctx),
            None => paid_model_unscored(id, *blend, *ctx),
        })
        .collect()
}

/// Catálogo mixto: idx bajo suelo => excluido; sin índice => unscored (salvo bypass).
#[test]
fn catalog_mix_scored_unscored_idx_floor_exclusion() {
    let catalog = make_catalog(&[
        ("model/with-idx", Some(40), 0.10, 100_000),
        ("model/no-idx", None, 0.10, 100_000),
        ("model/low-idx", Some(20), 0.10, 100_000),
    ]);

    let gate_cfg = QualityGate::default();
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(outcome.ordered.contains(&"model/with-idx".to_owned()));
    assert!(!outcome.ordered.contains(&"model/no-idx".to_owned()));
    assert!(!outcome.ordered.contains(&"model/low-idx".to_owned()));

    let reasons: Vec<PaidGateReason> = outcome.decisions.iter().map(|d| d.reason).collect();
    assert!(reasons.contains(&PaidGateReason::Unscored));
    assert!(reasons.contains(&PaidGateReason::QualityIndex));
}

/// Blend sobre techo => `blend_cap`.
#[test]
fn blend_above_ceiling_blend_cap() {
    let catalog = make_catalog(&[
        ("model/cheap", Some(40), 0.10, 100_000),
        ("model/expensive", Some(40), 0.60, 100_000),
    ]);

    let gate_cfg = QualityGate::default();
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(outcome.ordered.contains(&"model/cheap".to_owned()));
    assert!(!outcome.ordered.contains(&"model/expensive".to_owned()));
    let has_blend_cap = outcome
        .decisions
        .iter()
        .any(|d| d.reason == PaidGateReason::BlendCap);
    assert!(has_blend_cap);
}

/// Bypass exime de idx/unscored pero NUNCA del techo de blend.
#[test]
fn bypass_exempts_idx_unscored_but_blend_cap_always() {
    let catalog = make_catalog(&[
        ("model/bypass-expensive", None, 0.60, 100_000),
        ("model/scored", Some(40), 0.10, 100_000),
    ]);

    let gate_cfg = QualityGate {
        bypass: vec!["model/bypass-expensive".to_owned()],
        ..QualityGate::default()
    };
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(
        !outcome
            .ordered
            .contains(&"model/bypass-expensive".to_owned()),
        "bypass no debe saltarse el blend cap: {:?}",
        outcome.ordered
    );
    let has_blend_cap = outcome
        .decisions
        .iter()
        .any(|d| d.reason == PaidGateReason::BlendCap);
    assert!(has_blend_cap);
    let has_unscored_or_index = outcome
        .decisions
        .iter()
        .any(|d| d.reason == PaidGateReason::Unscored || d.reason == PaidGateReason::QualityIndex);
    assert!(!has_unscored_or_index);
}

/// Bypass por glob de familia.
#[test]
fn bypass_by_glob_family() {
    let catalog = make_catalog(&[
        ("qwen/qwen4-35b-a3b", None, 0.10, 100_000),
        ("model/scored", Some(40), 0.20, 100_000),
    ]);

    let gate_cfg = QualityGate {
        bypass: vec!["qwen/qwen4-*".to_owned()],
        ..QualityGate::default()
    };
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(
        outcome.ordered.contains(&"qwen/qwen4-35b-a3b".to_owned()),
        "bypass por glob debe admitir el modelo: {:?}",
        outcome.ordered
    );
}

/// id en `overrides.exclude` => fuera aun con bypass y con escalera activa.
#[test]
fn exclude_victories_bypass_and_ladder() {
    let catalog = make_catalog(&[
        ("model/bypass-exclude", Some(50), 0.10, 100_000),
        ("model/low", Some(10), 0.10, 100_000),
    ]);

    let gate_cfg = QualityGate {
        bypass: vec!["model/bypass-exclude".to_owned()],
        ..QualityGate::default()
    };
    let overrides = Some(ClassifyOverrides {
        exclude: vec!["model/bypass-exclude".to_owned()],
        include: vec![],
    });
    let ctx = PaidContext::new(None, &gate_cfg, overrides.as_ref());
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(
        !outcome.ordered.contains(&"model/bypass-exclude".to_owned()),
        "exclude_override debe vencer a bypass y escalera: {:?}",
        outcome.ordered
    );
    let has_exclude = outcome
        .decisions
        .iter()
        .any(|d| d.reason == PaidGateReason::ExcludeOverride);
    assert!(has_exclude);
    // El otro modelo entra por la escalera (idx bajo pero estructuralmente elegible).
    assert!(outcome.ordered.contains(&"model/low".to_owned()));
}

/// Catálogo sin `coding_agent_index` en ningún modelo => gate inactivo, orden por blend.
#[test]
fn catalog_no_index_anywhere_gate_inactive() {
    let catalog = make_catalog(&[
        ("model/a", None, 0.10, 100_000),
        ("model/b", None, 0.20, 100_000),
        ("model/c", None, 0.30, 100_000),
    ]);

    let gate_cfg = QualityGate::default();
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(
        outcome.gate_inactive,
        "gate debe estar inactivo: {:?}",
        outcome
    );
    assert!(!outcome.ordered.is_empty());
    // Orden por blend asc (a=0.10, b=0.20, c=0.30).
    assert_eq!(outcome.ordered[0], "model/a");
}

/// Pool vacío tras gate => la escalera relaja y devuelve candidatos (no vacía la ruta).
#[test]
fn ladder_relaxes_when_pool_empty_after_gate() {
    let catalog = make_catalog(&[
        ("model/low1", Some(10), 0.10, 100_000),
        ("model/low2", Some(10), 0.10, 100_000),
    ]);

    let gate_cfg = QualityGate::default();
    let ctx = PaidContext::new(None, &gate_cfg, None);
    let outcome = classify_paid_detailed(&catalog, ctx, None);

    assert!(
        !outcome.ordered.is_empty(),
        "la escalera debe relajar y devolver candidatos: {:?}",
        outcome.ordered
    );
    assert!(outcome.ladder_step > 0, "debe haberse aplicado relajación");
}

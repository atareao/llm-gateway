//! Tests de integración del gate de calidad lite (change `add-free-gate-lite`,
//! issue #111). Contract: `openspec/changes/add-free-gate-lite/specs/gateway/spec.md`.

use std::io::Write;

use llm_gateway_rs::config::{FreeQualityGate, load};
use llm_gateway_rs::discovery::{ArtificialAnalysis, Benchmarks, ModelEntry};
use llm_gateway_rs::free_gate::apply_free_quality_gate;

fn write_temp(contents: &str) -> tempfile::NamedTempFile {
    let mut file = tempfile::Builder::new()
        .suffix(".yaml")
        .tempfile()
        .expect("create temp file");
    file.write_all(contents.as_bytes())
        .expect("write temp file");
    file.flush().expect("flush temp file");
    file
}

/// Construye un `ModelEntry` mínimo con `coding_agent_index` opcional.
fn model(id: &str, idx: Option<u8>) -> ModelEntry {
    ModelEntry {
        id: id.to_string(),
        canonical_slug: None,
        name: None,
        description: None,
        context_length: None,
        pricing: None,
        supported_parameters: None,
        benchmarks: idx.map(|i| Benchmarks {
            artificial_analysis: Some(ArtificialAnalysis {
                coding_agent_index: Some(i),
            }),
        }),
    }
}

fn ids(models: &[ModelEntry]) -> Vec<&str> {
    models.iter().map(|m| m.id.as_str()).collect()
}

fn gate(min_index: u8, exclude_unscored: bool, bypass: &[&str]) -> FreeQualityGate {
    FreeQualityGate {
        min_index,
        exclude_unscored,
        bypass: bypass.iter().map(|s| s.to_string()).collect(),
    }
}

/// T1: suelo duro excluye puntuados por debajo de `min_index`.
#[test]
fn t1_floor_excludes_low_index_scored() {
    let g = gate(40, false, &[]);
    let models = vec![model("id25", Some(25)), model("id55", Some(55))];
    let out = apply_free_quality_gate(&models, &g);
    assert_eq!(ids(&out.kept), vec!["id55"]);
    assert!(
        out.excluded
            .iter()
            .any(|(id, reason)| id == "id25" && *reason == "quality_index"),
        "excluded={:?}",
        out.excluded
    );
}

/// T2: sin puntuación se conservan por defecto; con `exclude_unscored` se excluyen.
#[test]
fn t2_unscored_pass_by_default() {
    let models = vec![model("sin-idx", None), model("bajo", Some(10))];
    let out = apply_free_quality_gate(&models, &gate(30, false, &[]));
    assert!(
        out.kept.iter().any(|m| m.id == "sin-idx"),
        "keep por defecto: {:?}",
        ids(&out.kept)
    );

    let out2 = apply_free_quality_gate(&models, &gate(0, true, &[]));
    assert!(
        out2.excluded
            .iter()
            .any(|(id, reason)| id == "sin-idx" && *reason == "unscored"),
        "excluded={:?}",
        out2.excluded
    );
}

/// T3: `bypass` exime del suelo (no del resto).
#[test]
fn t3_bypass_exempts_floor() {
    let g = gate(40, false, &["z-ai/*"]);
    let models = vec![model("z-ai/glm-5.3:free", Some(10))];
    let out = apply_free_quality_gate(&models, &g);
    assert_eq!(ids(&out.kept), vec!["z-ai/glm-5.3:free"]);
    assert!(out.excluded.is_empty());
}

/// T4: ordenación por idx descendente, estable; no puntuados al final.
#[test]
fn t4_orders_by_index_desc_stable() {
    let g = gate(0, false, &[]);
    let models = vec![
        model("id30", Some(30)),
        model("id70", Some(70)),
        model("idsin", None),
        model("id45", Some(45)),
    ];
    let out = apply_free_quality_gate(&models, &g);
    assert_eq!(ids(&out.kept), vec!["id70", "id45", "id30", "idsin"]);

    // A igualdad de idx se conserva el orden de entrada (preferencias).
    let models2 = vec![model("a", Some(50)), model("b", Some(50))];
    let out2 = apply_free_quality_gate(&models2, &g);
    assert_eq!(ids(&out2.kept), vec!["a", "b"]);
}

/// T5: escalera anti-desierto — pool vacío admite excluidos por idx desc.
#[test]
fn t5_ladder_admits_when_pool_empty() {
    let g = gate(40, true, &[]);
    let models = vec![model("low1", Some(10)), model("low2", Some(20))];
    let out = apply_free_quality_gate(&models, &g);
    assert!(out.relaxed, "la escalera debe activarse con pool vacío");
    assert_eq!(ids(&out.kept), vec!["low2", "low1"]);
    assert!(
        out.excluded.is_empty(),
        "admitidos por la escalera ya no cuentan como excluidos: {:?}",
        out.excluded
    );
}

/// T6: degradación — catálogo sin ningún idx deja el gate inactivo.
#[test]
fn t6_inactive_without_any_index() {
    let g = gate(40, false, &[]);
    let models = vec![model("a", None), model("b", None)];
    let out = apply_free_quality_gate(&models, &g);
    assert_eq!(ids(&out.kept), vec!["a", "b"], "orden original intacto");
    assert!(out.excluded.is_empty());
    assert!(!out.relaxed);
}

/// T9: bordes de `min_index` aceptados (0 y 100 son válidos).
#[test]
fn t9_min_index_bounds_accepted() {
    let models = vec![model("a", Some(0)), model("b", Some(100))];
    let out = apply_free_quality_gate(&models, &gate(0, false, &[]));
    assert_eq!(ids(&out.kept), vec!["b", "a"]);
    assert!(out.excluded.is_empty());

    let out = apply_free_quality_gate(&models, &gate(100, false, &[]));
    assert_eq!(ids(&out.kept), vec!["b"]);
    assert_eq!(
        out.excluded,
        vec![("a".to_string(), "quality_index")],
        "idx 0 bajo el suelo 100 se excluye"
    );
}

/// T7: defaults del bloque + validación de `min_index` fuera de 0..=100.
#[test]
fn t7_config_defaults_and_validation() {
    // (a) Sin bloque `free_quality_gate` ⇒ defaults 30/false/[].
    let yaml_a = r#"
route:
  - name: code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "https://openrouter.ai/api/v1"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          refresh_interval_ms: 300000
"#;
    let file = write_temp(yaml_a);
    let config = load(file.path()).expect("sin free_quality_gate debe cargar");
    let discovery = config.route[0].backend[0]
        .discovery
        .as_ref()
        .expect("el bloque discovery debe conservarse");
    assert_eq!(discovery.free_quality_gate, FreeQualityGate::default());

    // (b) min_index 150 fuera de 0..=100 ⇒ Err (validación; falla en RED).
    let yaml_b = r#"
route:
  - name: code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "https://openrouter.ai/api/v1"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          free_quality_gate:
            min_index: 150
"#;
    let file_b = write_temp(yaml_b);
    let res = load(file_b.path());
    assert!(
        res.is_err(),
        "min_index 150 fuera de 0..=100 debe rechazarse en carga"
    );
}

//! Escenarios del change `switch-local-backend-to-strata` (issue #120).
//!
//! Cubren el contrato de configuración de la ruta `local-qwen4` sobre Strata
//! (`http://127.0.0.1:8082/v1`) y la retirada de las rutas que apuntaban a
//! llama-swap (`127.0.0.1:9292`).

use std::io::Write;
use std::path::Path;

use llm_gateway_rs::config::{BackendKind, GatewayConfig, load};

/// Fixture mínimo: ruta `local-qwen4` con Strata como primario y OpenRouter de
/// respaldo, reutilizando `kind: static`.
const STRATA_FIXTURE: &str = r#"
route:
  - name: local-qwen4
    backend:
      - kind: static
        base_url: "http://127.0.0.1:8082/v1"
        model: "qwen4-35b-a3b-ud-q4_k_xl"
        timeout_ms: 600000
      - kind: static
        base_url: "https://openrouter.ai/api/v1"
        model: "deepseek/deepseek-v4.1-flash"
        api_key_env: "OPENROUTER_API_KEY"
        timeout_ms: 120000
"#;

/// Rutas `local-*` que conservan nombre y apuntan a Strata (:8082) como
/// primario, con fallback OpenRouter (decisión de consolidación, issue #125).
const LOCAL_STRATA_ROUTES: [&str; 5] = [
    "local-writer",
    "local-coder",
    "local-agent",
    "local-dime",
    "local-oneshot",
];

const STRATA_BASE_URL: &str = "http://127.0.0.1:8082/v1";
const STRATA_MODEL: &str = "qwen4-35b-a3b-ud-q4_k_xl";
const LLAMA_SWAP_HOST: &str = "127.0.0.1:9292";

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

/// Carga el ejemplo versionado del repo.
fn load_example() -> GatewayConfig {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("gateway.yaml.example");
    load(&path).expect("gateway.yaml.example debe cargar")
}

/// Scenario: Petición al modelo Qwen4 local resuelve contra Strata.
///
/// El tipo `kind: static` reutilizado parsea y resuelve `base_url` y `model`
/// exactamente como los declara la ruta.
#[test]
fn fixture_local_qwen4_resolves_against_strata() {
    let file = write_temp(STRATA_FIXTURE);

    let config = load(file.path()).expect("la ruta local-qwen4 debe cargar");

    let route = config
        .route
        .iter()
        .find(|route| route.name == "local-qwen4")
        .expect("debe existir la ruta local-qwen4");

    let primary = &route.backend[0];
    assert_eq!(primary.kind, BackendKind::Static);
    assert_eq!(primary.base_url, STRATA_BASE_URL);
    assert_eq!(primary.model.as_deref(), Some(STRATA_MODEL));
    assert_eq!(primary.timeout_ms, Some(600_000));

    let fallback = &route.backend[1];
    assert_eq!(fallback.base_url, "https://openrouter.ai/api/v1");
    assert_eq!(fallback.api_key_env.as_deref(), Some("OPENROUTER_API_KEY"));
}

/// Scenario: El ejemplo reapunta `local-qwen4` a Strata con respaldo cloud.
#[test]
fn example_local_qwen4_uses_strata_with_cloud_fallback() {
    let config = load_example();

    let route = config
        .route
        .iter()
        .find(|route| route.name == "local-qwen4")
        .expect("gateway.yaml.example debe declarar la ruta local-qwen4");

    let primary = &route.backend[0];
    assert_eq!(
        primary.kind,
        BackendKind::Static,
        "el backend local de local-qwen4 debe ser estático"
    );
    assert_eq!(
        primary.base_url, STRATA_BASE_URL,
        "el backend local de local-qwen4 debe apuntar a Strata"
    );
    assert_eq!(
        primary.model.as_deref(),
        Some(STRATA_MODEL),
        "el modelo debe ser el nombre exacto servido por Strata"
    );
    assert!(
        route
            .backend
            .iter()
            .any(|backend| backend.base_url.starts_with("https://openrouter.ai")),
        "local-qwen4 conserva un backend OpenRouter de respaldo"
    );
}

/// Scenario: El ejemplo no apunta a llama-swap en ninguna ruta.
#[test]
fn example_declares_no_llama_swap_backend() {
    let config = load_example();

    for route in &config.route {
        for backend in &route.backend {
            assert!(
                !backend.base_url.contains(LLAMA_SWAP_HOST),
                "la ruta '{}' conserva un backend llama-swap '{}'",
                route.name,
                backend.base_url
            );
        }
    }
}

/// Scenario: Las rutas `local-*` consolidadas usan Strata como primario.
///
/// Cada ruta conservada (issue #125) apunta a Strata (:8082) con el modelo
/// servido localmente y mantiene un backend OpenRouter de respaldo.
#[test]
fn example_local_routes_use_strata_primary() {
    let config = load_example();

    for name in LOCAL_STRATA_ROUTES {
        let route = config
            .route
            .iter()
            .find(|route| route.name == name)
            .unwrap_or_else(|| panic!("falta la ruta '{name}' en gateway.yaml.example"));

        assert!(
            !route.backend.is_empty(),
            "la ruta '{name}' no puede quedarse sin backends"
        );

        let primary = &route.backend[0];
        assert_eq!(
            primary.base_url, STRATA_BASE_URL,
            "el backend primario de la ruta '{name}' debe apuntar a Strata"
        );
        assert_eq!(
            primary.model.as_deref(),
            Some(STRATA_MODEL),
            "el modelo primario de la ruta '{name}' debe ser el servido por Strata"
        );

        assert!(
            route
                .backend
                .iter()
                .any(|backend| backend.base_url.starts_with("https://openrouter.ai")),
            "la ruta '{name}' debe conservar un backend OpenRouter de respaldo"
        );
    }
}

/// Scenario: Las rutas retiradas en la consolidación (issue #125) no existen.
#[test]
fn example_removed_routes_absent() {
    let config = load_example();

    for name in [
        "local-fast",
        "local-nemotron",
        "nemotron-local",
        "local-deepseek",
        "localai",
    ] {
        assert!(
            !config.route.iter().any(|route| route.name == name),
            "la ruta retirada '{name}' no debe seguir en gateway.yaml.example"
        );
    }
}

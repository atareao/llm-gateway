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

/// Rutas que apuntaban a llama-swap y que, por tener consumidores externos
/// (decisión 0.3), se conservan convertidas a solo-cloud.
const CLOUD_ONLY_LOCAL_ROUTES: [&str; 8] = [
    "local-fast",
    "local-nemotron",
    "local-writer",
    "local-coder",
    "local-deepseek",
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

/// Scenario: Ruta local convertida a solo-cloud.
///
/// Las rutas que apuntaban a `:9292` tienen consumidores externos (decisión
/// 0.3), así que se conservan por nombre y quedan con backends solo-cloud.
#[test]
fn example_local_routes_are_cloud_only() {
    let config = load_example();

    for name in CLOUD_ONLY_LOCAL_ROUTES {
        let route = config
            .route
            .iter()
            .find(|route| route.name == name)
            .unwrap_or_else(|| panic!("falta la ruta '{name}' convertida a solo-cloud"));

        assert!(
            !route.backend.is_empty(),
            "la ruta '{name}' no puede quedarse sin backends"
        );
        for backend in &route.backend {
            assert!(
                backend.base_url.starts_with("https://"),
                "la ruta '{name}' conserva un backend local '{}'",
                backend.base_url
            );
        }
    }
}

/// Scenario: Cobertura de `nemotron-local`.
///
/// La spec admite eliminarla o dotarla de respaldo cloud; la decisión 0.3 la
/// conserva por nombre y la convierte a solo-cloud, así que debe existir con al
/// menos un backend cloud y sin ningún backend llama-swap.
#[test]
fn example_nemotron_local_has_cloud_backend() {
    let config = load_example();

    let route = config
        .route
        .iter()
        .find(|route| route.name == "nemotron-local")
        .expect("nemotron-local debe existir (decisión 0.3: solo-cloud)");

    assert!(
        route
            .backend
            .iter()
            .all(|backend| !backend.base_url.contains(LLAMA_SWAP_HOST)),
        "nemotron-local no puede conservar un backend llama-swap"
    );
    assert!(
        route
            .backend
            .iter()
            .any(|backend| backend.base_url.starts_with("https://openrouter.ai")),
        "nemotron-local debe incluir al menos un backend cloud de respaldo"
    );
}

//! Tests de integración de los gauges de presupuesto (`/metrics`).
//!
//! Los gauges de presupuesto no tienen etiquetas: su serie OTel es **global**
//! del proceso, así que este binario mantiene un único test que observa los
//! valores exactos (acumulación remota y no-contabilización de la inferencia
//! local) sobre una instancia limpia.
//!
//! Escenarios de `openspec/changes/add-budget-watchdog`: «petición remota
//! suma al acumulador», «gauges visibles» y el lado local de «la petición
//! local no contabiliza».

use axum::Json;
use axum::Router;
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Respuesta de chat con `usage` completo: coste 0.0036 USD.
const CHAT_JSON: &str = r#"{
    "choices": [{"message": {"role": "assistant", "content": "hola"}, "finish_reason": "stop"}],
    "usage": {"prompt_tokens": 1000, "completion_tokens": 200}
}"#;

/// Catálogo del mock: un modelo de pago con precios 2.0/8.0 USD/Mtok.
const CATALOG_JSON: &str = r#"{
    "data": [{
        "id": "acme/flash-a",
        "context_length": 200000,
        "pricing": {"prompt": "0.000002", "completion": "0.000008"},
        "supported_parameters": ["tools", "tool_choice"]
    }]
}"#;

async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind efímero");
    let addr = listener.local_addr().expect("addr local");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    // Sin `/v1`: las rutas del mock cuelgan de la raíz (patrón de
    // `tests/request_event.rs`).
    format!("http://{addr}")
}

/// Mock del proveedor de pago con precios conocidos.
async fn spawn_paid_mock() -> String {
    let app = Router::new()
        .route(
            "/models",
            get(|| async { Json(serde_json::from_str::<Value>(CATALOG_JSON).expect("catálogo")) }),
        )
        .route(
            "/chat/completions",
            post(|| async { Json(serde_json::from_str::<Value>(CHAT_JSON).expect("chat mock")) }),
        );
    spawn(app).await
}

/// Mock local `static`.
async fn spawn_local_mock() -> String {
    let app = Router::new().route(
        "/chat/completions",
        post(|| async { Json(json!({"choices": [{"message": {"role": "assistant"}}]})) }),
    );
    spawn(app).await
}

async fn spawn_gateway(yaml: &str) -> String {
    let config: GatewayConfig = serde_saphyr::from_str(yaml).expect("config de test válida");
    let state = AppState::new(config).expect("construir AppState");
    let app = router(state);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind efímero");
    let addr = listener.local_addr().expect("addr local");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve gateway");
    });
    format!("http://{addr}")
}

async fn post_chat(gateway: &str, route: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .json(&json!({
            "model": route,
            "messages": [{"role": "user", "content": "hola"}],
        }))
        .send()
        .await
        .expect("petición al gateway")
}

/// Valor numérico de una serie sin etiquetas en el texto de `/metrics`.
fn gauge_value(body: &str, name: &str) -> Option<f64> {
    body.lines()
        .find(|line| line.starts_with(name) && !line.starts_with("#"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<f64>().ok())
}

/// Fija la API key una vez por binario de test (la exigen los intentos).
fn ensure_api_key() {
    static SET: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    SET.get_or_init(|| unsafe {
        std::env::set_var("OPENROUTER_API_KEY", "test-key");
    });
}

/// Scenario «petición remota suma al acumulador» + «gauges visibles»: la
/// petición remota con coste conocido sube `gateway_budget_spent_usd` a
/// 0.0036 y baja `gateway_budget_remaining_usd` a 4.9964; la petición local
/// (backends `static`) no mueve el acumulador.
#[tokio::test]
async fn budget_gauges_track_remote_spend_only() {
    ensure_api_key();
    let paid = spawn_paid_mock().await;
    let local = spawn_local_mock().await;
    let yaml = format!(
        r#"
route:
  - name: code
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{paid}"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          refresh_interval_ms: 300000
          allow: ["acme/flash-*"]
  - name: local
    backend:
      - base_url: "{local}"
        model: "qwen2.5:7b-instruct"
budget:
  daily_usd: 5.0
  on_exceed: log
  persist: false
"#
    );
    let gateway = spawn_gateway(&yaml).await;

    // Gauges visibles desde el primer scrape, con el gasto inicial en 0.
    let initial = reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics");
    let spent_start = gauge_value(&initial, "gateway_budget_spent_usd")
        .expect("la serie de gasto existe con watchdog activo");
    assert!(spent_start.abs() < 1e-9, "gasto inicial 0: {initial}");

    // La petición local no contabiliza: el gasto se queda en 0.
    let local_response = post_chat(&gateway, "local").await;
    assert_eq!(local_response.status(), reqwest::StatusCode::OK);
    let after_local = reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics");
    let spent_local = gauge_value(&after_local, "gateway_budget_spent_usd")
        .expect("la serie de gasto sigue existiendo");
    assert!(
        (spent_local - spent_start).abs() < 1e-9,
        "la inferencia local no gasta presupuesto: {after_local}"
    );

    // La petición remota con coste conocido suma 0.0036.
    let remote = post_chat(&gateway, "code").await;
    assert_eq!(remote.status(), reqwest::StatusCode::OK);
    let after_remote = reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics");
    let spent = gauge_value(&after_remote, "gateway_budget_spent_usd")
        .expect("la serie de gasto existe tras la petición remota");
    assert!(
        (spent - 0.0036).abs() < 1e-9,
        "el gasto acumulado debe ser 0.0036: {after_remote}"
    );
    let remaining = gauge_value(&after_remote, "gateway_budget_remaining_usd")
        .expect("la serie de restante existe");
    assert!(
        (remaining - (5.0 - 0.0036)).abs() < 1e-9,
        "el restante debe ser max(0, 5.0 - 0.0036): {after_remote}"
    );
}

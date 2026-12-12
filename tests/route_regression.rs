//! Test de regresión RED del change `add-cheaperinference-provider`
//! (issue #77, task 1.11): las rutas existentes (`static`, `openrouter_free`,
//! `openrouter_paid`) mantienen su comportamiento y su orden tras introducir el
//! arbitraje de precio.
//!
//! Cobertura nueva: no había ningún test que afirmara el **orden por precio**
//! de la lista curada de pago (`allow` con dos modelos) ni la cadena completa
//! `static → free → paid`. El resto del comportamiento ya lo cubren
//! `tests/dynamic_routing.rs` (expansión entre estáticos, sticky, blacklist,
//! 403/429) y `tests/metrics.rs`.
//!
//! Este test debe quedar **en verde** tanto en RED (comportamiento actual) como
//! en GREEN (el arbitraje no cambia la semántica de rotación/failover).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Variable de entorno con la API key de prueba.
const KEY_ENV: &str = "ROUTE_REGRESSION_TEST_KEY";

/// Estado del mock: catálogo + comportamiento y contadores por modelo.
struct Mock {
    catalog: Value,
    behaviours: Mutex<HashMap<String, StatusCode>>,
    counts: Mutex<HashMap<String, usize>>,
    requests: AtomicUsize,
}

impl Mock {
    fn new(catalog: Value) -> Self {
        Self {
            catalog,
            behaviours: Mutex::new(HashMap::new()),
            counts: Mutex::new(HashMap::new()),
            requests: AtomicUsize::new(0),
        }
    }

    fn set(&self, model: &str, status: StatusCode) {
        self.behaviours
            .lock()
            .expect("lock behaviours")
            .insert(model.to_owned(), status);
    }

    fn count(&self, model: &str) -> usize {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .get(model)
            .unwrap_or(&0)
    }
}

async fn models_handler(State(mock): State<Arc<Mock>>) -> Response {
    mock.requests.fetch_add(1, Ordering::SeqCst);
    axum::Json(mock.catalog.clone()).into_response()
}

async fn chat_handler(State(mock): State<Arc<Mock>>, body: Bytes) -> Response {
    let model = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let status = mock
        .behaviours
        .lock()
        .expect("lock behaviours")
        .get(&model)
        .copied()
        .unwrap_or(StatusCode::OK);
    *mock
        .counts
        .lock()
        .expect("lock counts")
        .entry(model)
        .or_insert(0) += 1;
    (status, axum::Json(json!({"model": "eco"}))).into_response()
}

/// Levanta el mock y devuelve su `base_url` (incluye `/v1`).
async fn spawn_mock(catalog: Value) -> (String, Arc<Mock>) {
    let mock = Arc::new(Mock::new(catalog));
    let app = Router::new()
        .route("/v1/models", get(models_handler))
        .route("/v1/chat/completions", post(chat_handler))
        .with_state(Arc::clone(&mock));
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    (format!("http://{addr}/v1"), mock)
}

/// Catálogo con: dos modelos free, dos curables de pago (flash-a el más barato,
/// blend 3.5 vs 5.5 USD/Mtok) y un estático (`paid/model`).
fn catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa:free", "name": "AA", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/bb:free", "name": "BB", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "acme/flash-a", "name": "A", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.000002", "completion": "0.000008"}},
        {"id": "acme/flash-b", "name": "B", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.000004", "completion": "0.000010"}},
        {"id": "paid/model", "name": "Static", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.001", "completion": "0.002"}}
    ]})
}

fn ensure_test_api_key() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // SAFETY: escritura única por proceso (OnceLock) y precede a cualquier
        // lector de entorno de este binario.
        unsafe { std::env::set_var(KEY_ENV, "test-key") };
    });
}

/// Levanta el gateway con la `yaml` dada.
async fn spawn_gateway(yaml: &str, base: &str) -> String {
    ensure_test_api_key();
    let yaml = yaml.replace("{base}", base).replace("{key_env}", KEY_ENV);
    let config: GatewayConfig = serde_saphyr::from_str(&yaml).expect("config de test válida");
    let state = AppState::new(config).expect("construir AppState");
    let app = router(state);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve gateway");
    });
    format!("http://{addr}")
}

/// POST a `/v1/chat/completions` pidiendo la ruta `model`.
async fn chat(gateway: &str, model: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .expect("request al gateway")
}

fn backend_header(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("x-gateway-backend")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

/// Scenario de regresión (task 1.11): la cadena `static → openrouter_free →
/// openrouter_paid` mantiene la selección pegajosa free y el orden por precio
/// de la lista curada, con el hoisting free-first del change
/// `add-dynamic-free-gate` (todo el free delante; estáticos y grupos de pago
/// después, en orden de expansión).
///
/// 1. El free disponible se sirve primero y el estático no se toca.
/// 2. Los free caídos dan paso al estático en orden de expansión (`paid/model`).
/// 3. El estático caído da paso al pago **más barato** (`acme/flash-a`).
/// 4. El pago más barato caído hace failover al siguiente por precio
///    (`acme/flash-b`), dentro del mismo backend.
#[tokio::test]
async fn static_free_paid_route_keeps_order_and_price_order() {
    let (base, mock) = spawn_mock(catalog()).await;
    let yaml = r#"
route:
  - name: regression-route
    backend:
      - base_url: "{base}"
        model: "paid/model"
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 60000
      - kind: openrouter_paid
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          allow: ["acme/flash-*"]
"#;
    let gateway = spawn_gateway(yaml, &base).await;

    // 1. Free-first: el free sticky atiende y el estático no se toca.
    let first = chat(&gateway, "regression-route").await;
    assert_eq!(first.status(), StatusCode::OK);
    assert!(
        backend_header(&first).contains("dyn/aa:free"),
        "el free disponible se sirve antes que el estático: {}",
        backend_header(&first)
    );
    assert_eq!(mock.count("paid/model"), 0, "el estático no se toca");
    assert_eq!(mock.count("acme/flash-a"), 0, "el pago no se toca");

    // 2. Free caídos → el estático, que queda tras todo el free.
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::INTERNAL_SERVER_ERROR);
    let second = chat(&gateway, "regression-route").await;
    assert_eq!(second.status(), StatusCode::OK);
    assert!(
        backend_header(&second).contains("paid/model"),
        "tras el free caído atiende el estático en orden de expansión: {}",
        backend_header(&second)
    );

    // 3. Estático caído → el pago más barato (`flash-a`).
    mock.set("paid/model", StatusCode::INTERNAL_SERVER_ERROR);
    let third = chat(&gateway, "regression-route").await;
    assert_eq!(third.status(), StatusCode::OK);
    assert!(
        backend_header(&third).contains("acme/flash-a"),
        "el más barato de la lista curada se selecciona primero: {}",
        backend_header(&third)
    );

    // 4. Failover por precio dentro del backend de pago → `flash-b`.
    mock.set("acme/flash-a", StatusCode::INTERNAL_SERVER_ERROR);
    let fourth = chat(&gateway, "regression-route").await;
    assert_eq!(fourth.status(), StatusCode::OK);
    assert!(
        backend_header(&fourth).contains("acme/flash-b"),
        "el siguiente por precio de la lista curada es el fallback: {}",
        backend_header(&fourth)
    );
    assert_eq!(mock.count("acme/flash-a"), 2, "1 selección + 1 fallo");
    assert_eq!(mock.count("acme/flash-b"), 1, "solo el failover");
}

/// Scenario de regresión: el catálogo de OpenRouter (free) clasifica y ordena
/// como siempre: con dos modelos free del mismo tier y contexto, el orden por
/// id mantiene `dyn/aa:free` como sticky y el `dyn/bb:free` como failover.
#[tokio::test]
async fn free_catalog_keeps_sticky_order_and_failover() {
    let (base, mock) = spawn_mock(catalog()).await;
    let yaml = r#"
route:
  - name: regression-free
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 60000
"#;
    let gateway = spawn_gateway(yaml, &base).await;

    let first = backend_header(&chat(&gateway, "regression-free").await);
    assert!(
        first.contains("dyn/aa:free"),
        "sticky inicial por orden de id: {first}"
    );

    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    let second = backend_header(&chat(&gateway, "regression-free").await);
    assert!(
        second.contains("dyn/bb:free"),
        "failover al siguiente free por orden: {second}"
    );
}

//! Tests de integración RED del proveedor CheaperInference
//! (change `add-cheaperinference-provider`, issue #77, tasks 1.7–1.10).
//!
//! Se levanta un mock de CheaperInference que sirve `GET /v1/models`
//! (catálogo, mismo formato que el catálogo real del proveedor) y
//! `POST /v1/chat/completions`, un mock de OpenRouter para las rutas mixtas, y
//! el gateway real sobre un puerto efímero. El estilo sigue
//! `tests/dynamic_routing.rs` y `tests/request_event.rs`.
//!
//! Fase RED: el backend `kind: cheaperinference` no expande candidatos aún,
//! así que los tests fallan por esa ausencia.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, REQUEST_ID_HEADER, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::registry;

/// Variable de entorno con la API key de CheaperInference para los tests.
const CI_KEY_ENV: &str = "CHEAPERINFERENCE_TEST_KEY";

/// Variable de entorno con la API key de OpenRouter para los tests.
const OR_KEY_ENV: &str = "CHEAPERINFERENCE_OR_TEST_KEY";

// ---------------------------------------------------------------------------
// Mock de CheaperInference (catálogo real del proveedor + chat por modelo)
// ---------------------------------------------------------------------------

struct CiMock {
    catalog: Value,
    models_failing: AtomicBool,
    models_requests: AtomicUsize,
    counts: Mutex<HashMap<String, usize>>,
    /// Rutas pedidas al mock, en orden (contrato de URL).
    paths: Mutex<Vec<String>>,
    /// Si `true`, el chat responde `503` (para el failover al fallback).
    chat_failing: AtomicBool,
}

impl CiMock {
    fn new(catalog: Value) -> Self {
        Self {
            catalog,
            models_failing: AtomicBool::new(false),
            models_requests: AtomicUsize::new(0),
            counts: Mutex::new(HashMap::new()),
            paths: Mutex::new(Vec::new()),
            chat_failing: AtomicBool::new(false),
        }
    }

    fn set_models_failure(&self, failing: bool) {
        self.models_failing.store(failing, Ordering::SeqCst);
    }

    fn set_chat_failure(&self, failing: bool) {
        self.chat_failing.store(failing, Ordering::SeqCst);
    }

    fn models_requests(&self) -> usize {
        self.models_requests.load(Ordering::SeqCst)
    }

    /// Rutas pedidas al mock, en orden de llegada.
    fn paths(&self) -> Vec<String> {
        self.paths.lock().expect("lock paths").clone()
    }

    fn count(&self, model: &str) -> usize {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .get(model)
            .unwrap_or(&0)
    }

    fn count_and_track(&self, model: &str) {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .entry(model.to_owned())
            .or_insert(0) += 1;
    }
}

async fn ci_models_handler(State(mock): State<Arc<CiMock>>, uri: Uri) -> Response {
    mock.models_requests.fetch_add(1, Ordering::SeqCst);
    mock.paths
        .lock()
        .expect("lock paths")
        .push(uri.path().to_owned());
    if mock.models_failing.load(Ordering::SeqCst) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(json!({"error": "modelos no disponibles"})),
        )
            .into_response();
    }
    axum::Json(mock.catalog.clone()).into_response()
}

async fn ci_chat_handler(State(mock): State<Arc<CiMock>>, uri: Uri, body: Bytes) -> Response {
    mock.paths
        .lock()
        .expect("lock paths")
        .push(uri.path().to_owned());
    let model = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    mock.count_and_track(&model);
    if mock.chat_failing.load(Ordering::SeqCst) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(json!({"error": "modelo no disponible"})),
        )
            .into_response();
    }
    (StatusCode::OK, axum::Json(json!({"model": model}))).into_response()
}

/// Levanta el mock de CheaperInference y devuelve su `base_url` (incluye `/v1`).
async fn spawn_ci(catalog: Value) -> (String, Arc<CiMock>) {
    let mock = Arc::new(CiMock::new(catalog));
    let app = Router::new()
        .route("/v1/models", get(ci_models_handler))
        .route("/v1/chat/completions", post(ci_chat_handler))
        .with_state(Arc::clone(&mock));
    (spawn(app).await, mock)
}

// ---------------------------------------------------------------------------
// Mock de OpenRouter (rutas mixtas), siguiendo tests/dynamic_routing.rs
// ---------------------------------------------------------------------------

/// Estado del mock de OpenRouter: catálogo + recuento de chats por modelo, para
/// afirmar el **orden de intentos** en las rutas mixtas (CI primero, OR fallback).
struct OrMock {
    catalog: Value,
    chats: Mutex<HashMap<String, usize>>,
}

impl OrMock {
    fn count(&self, model: &str) -> usize {
        *self
            .chats
            .lock()
            .expect("lock chats")
            .get(model)
            .unwrap_or(&0)
    }
}

async fn or_models_handler(State(mock): State<Arc<OrMock>>) -> Response {
    axum::Json(mock.catalog.clone()).into_response()
}

async fn or_chat_handler(State(mock): State<Arc<OrMock>>, body: Bytes) -> Response {
    let model = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    *mock
        .chats
        .lock()
        .expect("lock chats")
        .entry(model.clone())
        .or_insert(0) += 1;
    (StatusCode::OK, axum::Json(json!({"model": model}))).into_response()
}

/// Catálogo OpenRouter free de dos modelos elegibles.
fn or_free_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa:free", "name": "AA", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/bb:free", "name": "BB", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Catálogo OpenRouter de pago con dos modelos curables y precios distintos:
/// `flash-a` es el más barato (blend 3.5 vs 5.5 USD/Mtok).
fn or_paid_catalog() -> Value {
    json!({"data": [
        {"id": "acme/flash-a", "name": "A", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.000002", "completion": "0.000008"}},
        {"id": "acme/flash-b", "name": "B", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.000004", "completion": "0.000010"}}
    ]})
}

/// Catálogo OpenRouter con el mismo modelo canónico que el `deepseek-v3.1` de
/// CheaperInference pero **más caro** (precios del spec: 1.25/2.5 USD/Mtok,
/// por token `0.00000125`/`0.0000025`). El slug natural de OpenRouter
/// (`deepseek/deepseek-v3.1` → `deepseek-v3.1`) agrupa con CI sin aliases.
fn or_deepseek_catalog() -> Value {
    json!({"data": [
        {"id": "deepseek/deepseek-v3.1", "name": "DS", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.00000125", "completion": "0.0000025"}}
    ]})
}

/// Igual que [`or_deepseek_catalog`] pero con un slug que la canonicalización
/// natural NO agrupa con CI (`deepseek/deepseek-chat` → `deepseek-chat`); solo
/// el alias `model_aliases` los junta.
fn or_deepseek_chat_catalog() -> Value {
    json!({"data": [
        {"id": "deepseek/deepseek-chat", "name": "DS", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.00000125", "completion": "0.0000025"}}
    ]})
}

/// Levanta un servidor efímero y devuelve su `http://ip:puerto`.
async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    format!("http://{addr}")
}

/// Mock OpenRouter con `base_url` incluyendo `/v1`.
async fn spawn_or(catalog: Value) -> String {
    spawn_or_mock(catalog).await.0
}

/// Mock OpenRouter que además devuelve el recuento de chats por modelo.
async fn spawn_or_mock(catalog: Value) -> (String, Arc<OrMock>) {
    let mock = Arc::new(OrMock {
        catalog,
        chats: Mutex::new(HashMap::new()),
    });
    let app = Router::new()
        .route("/v1/models", get(or_models_handler))
        .route("/v1/chat/completions", post(or_chat_handler))
        .with_state(Arc::clone(&mock));
    (format!("{}/v1", spawn(app).await), mock)
}

/// Mock de eco para backends estáticos (devuelve el cuerpo recibido). La ruta
/// es `/chat/completions`: el gateway añade el sufijo a la `base_url`.
async fn spawn_echo() -> String {
    async fn echo(body: Bytes) -> Response {
        let value: Value = serde_json::from_slice(&body).expect("mock: cuerpo JSON");
        axum::Json(value).into_response()
    }
    spawn(Router::new().route("/chat/completions", post(echo))).await
}

// ---------------------------------------------------------------------------
// Catálogo de CheaperInference (forma del catálogo real; ver /tmp/opencode/)
// ---------------------------------------------------------------------------

/// Catálogo CI del test: un free con `tool-use`, un pago con `tool-use`, y un
/// `-batch` más barato **sin** `tool-use` (para discriminar el filtro 1.7).
fn ci_catalog() -> Value {
    json!({
        "object": "list",
        "data": [
            {
                "id": "beam-contributor",
                "context_length": 128000,
                "type": "text",
                "capabilities": {"vision": false, "video": false,
                                 "reasoning": true, "streaming": true,
                                 "image_generation": false, "image_edit": false},
                "features": ["reasoning", "tool-use", "structured-output"],
                "is_free": true,
                "pricing": {
                    "input_per_million": "0.000000",
                    "output_per_million": "0.000000",
                    "discount_percent": "0.00"
                }
            },
            {
                "id": "deepseek-v3.1",
                "context_length": 128000,
                "type": "text",
                "capabilities": {"vision": false, "video": false,
                                 "reasoning": true, "streaming": true,
                                 "image_generation": false, "image_edit": false},
                "features": ["tool-use", "reasoning", "context-128k"],
                "is_free": false,
                "pricing": {
                    "input_per_million": "0.812500",
                    "output_per_million": "1.625000",
                    "discount_percent": "35.00",
                    "list_input_per_million": "1.250000",
                    "list_output_per_million": "2.500000"
                }
            },
            {
                "id": "claude-haiku-5.5-batch",
                "context_length": 200000,
                "type": "text",
                "capabilities": {"vision": true, "video": false,
                                 "reasoning": true, "streaming": true,
                                 "image_generation": false, "image_edit": false},
                "features": ["image-input", "reasoning", "context-128k"],
                "is_free": false,
                "pricing": {
                    "input_per_million": "0.042500",
                    "output_per_million": "0.212500",
                    "discount_percent": "15.00"
                }
            }
        ]
    })
}

/// Catálogo CI **solo de pago** (sin el free `beam-contributor`): para los
/// tests de arbitraje de precio dentro de un grupo canónico, que con el
/// free-first del change `add-dynamic-free-gate` quedarían cortocircuitados por
/// cualquier candidato free del catálogo (el free se consume antes que el pago).
fn ci_catalog_paid_only() -> Value {
    let mut catalog = ci_catalog();
    catalog["data"] = catalog["data"]
        .as_array()
        .expect("array de modelos CI")
        .iter()
        .filter(|model| model["is_free"] == json!(false))
        .cloned()
        .collect();
    catalog
}

// ---------------------------------------------------------------------------
// Gateway de prueba
// ---------------------------------------------------------------------------

fn ensure_test_api_keys() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // SAFETY: escritura única por proceso (OnceLock) y precede a cualquier
        // lector de entorno de este binario (todos los tests pasan por aquí).
        unsafe {
            std::env::set_var(CI_KEY_ENV, "ci-test-key");
            std::env::set_var(OR_KEY_ENV, "or-test-key");
        }
    });
}

/// Levanta el gateway con la `yaml` dada (con `{ci_base}`, `{or_base}`,
/// `{echo_base}`, `{ci_key}` y `{or_key}` sustituidos).
async fn spawn_gateway(yaml: &str, ci_base: &str, or_base: &str, echo_base: &str) -> String {
    ensure_test_api_keys();
    let yaml = yaml
        .replace("{ci_base}", ci_base)
        .replace("{or_base}", or_base)
        .replace("{echo_base}", echo_base)
        .replace("{ci_key}", CI_KEY_ENV)
        .replace("{or_key}", OR_KEY_ENV);
    spawn_gateway_yaml(&yaml).await
}

/// Levanta el gateway con la `yaml` final (sin sustituciones).
async fn spawn_gateway_yaml(yaml: &str) -> String {
    let config: GatewayConfig = serde_saphyr::from_str(yaml).expect("config de test válida");
    let state = AppState::new(config).expect("construir AppState");
    spawn(router(state)).await
}

/// POST a `/v1/chat/completions` pidiendo la ruta `model`.
async fn chat(gateway: &str, model: &str) -> reqwest::Response {
    chat_with_body(
        gateway,
        json!({"model": model, "messages": [{"role": "user", "content": "hola"}]}),
    )
    .await
}

async fn chat_with_body(gateway: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .expect("request al gateway")
}

async fn chat_with_request_id(gateway: &str, model: &str, request_id: &str) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .header(REQUEST_ID_HEADER, request_id)
        .json(&json!({"model": model, "messages": [{"role": "user", "content": "hola"}]}))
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

// --- Captura de logs INFO/WARN para los eventos del ledger -------------------

/// Capa que captura los campos de los logs `INFO` y `WARN` del hilo actual.
#[derive(Clone)]
struct LedgerLayer {
    events: Arc<Mutex<Vec<String>>>,
}

impl<S: Subscriber> Layer<S> for LedgerLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if event.metadata().level() != &Level::INFO && event.metadata().level() != &Level::WARN {
            return;
        }
        let mut visitor = EventFieldsVisitor::default();
        event.record(&mut visitor);
        self.events
            .lock()
            .expect("lock captured logs")
            .push(visitor.fields.join(" "));
    }
}

#[derive(Default)]
struct EventFieldsVisitor {
    fields: Vec<String>,
}

impl Visit for EventFieldsVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.fields.push(format!("{}={value:?}", field.name()));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.push(format!("{}={value}", field.name()));
    }
}

/// Captura los logs INFO/WARN del hilo actual y devuelve el buffer compartido.
fn capture_logs() -> (Arc<Mutex<Vec<String>>>, tracing::subscriber::DefaultGuard) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let subscriber = registry().with(LedgerLayer {
        events: Arc::clone(&events),
    });
    (events, tracing::subscriber::set_default(subscriber))
}

/// La primera línea capturada que lleva el proveedor en un campo `provider`
/// (acepta `provider=name` y `provider="name"`), si la hay.
fn log_with_provider(logs: &[String], name: &str) -> Option<String> {
    logs.iter()
        .find(|log| {
            log.contains(&format!("provider={name}"))
                || log.contains(&format!("provider=\"{name}\""))
        })
        .cloned()
}

/// El evento `gateway_requests` de un `request_id` concreto.
fn find_request_event(logs: &[String], request_id: &str) -> String {
    logs.iter()
        .rev()
        .find(|log| log.contains("event_type=request") && log.contains(request_id))
        .cloned()
        .unwrap_or_else(|| {
            panic!("no se emitió gateway_requests para {request_id}; logs: {logs:?}")
        })
}

// --- Métricas ---------------------------------------------------------------

async fn get_metrics(gateway: &str) -> String {
    reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics")
}

/// Valor de la primera serie que contiene todos los `needles`; `None` si no
/// existe (mismo convenio que tests/metrics.rs).
fn series_value<'a>(body: &'a str, needles: &[&str]) -> Option<&'a str> {
    body.lines()
        .find(|line| !line.starts_with('#') && needles.iter().all(|n| line.contains(n)))
        .and_then(|line| line.rsplit(' ').next())
}

/// Espera activa a que el mock registre peticiones de catálogo (los refrescos
/// en segundo plano no han terminado cuando responde la primera petición).
async fn wait_for_models_requests(mock: &CiMock, at_least: usize) {
    for _ in 0..100 {
        if mock.models_requests() >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "el mock no registró {at_least} petición(es) de /models: {}",
        mock.models_requests()
    )
}

// ---------------------------------------------------------------------------
// 1.7 — Petición con tool call ⇒ solo candidatos con tool-use
// ---------------------------------------------------------------------------

/// Scenario: Expansión del catálogo de CheaperInference + filtro de tool-use:
/// con `tool_choice: required`, el candidato servido debe tener `tool-use`
/// (beam-contributor, free) y nunca el `-batch` más barato pero sin `tool-use`.
#[tokio::test]
async fn tool_call_request_only_serves_tool_use_ci_candidates() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog()).await;
    let yaml = r#"
route:
  - name: ci-tools
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    let body = json!({
        "model": "ci-tools",
        "messages": [{"role": "user", "content": "hola"}],
        "tools": [{
            "type": "function",
            "function": {"name": "get_weather",
                         "parameters": {"type": "object", "properties": {}}}
        }],
        "tool_choice": "required",
    });
    let response = chat_with_body(&gateway, body).await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "un candidato con tool-use debe atender la petición"
    );
    let served = backend_header(&response);
    assert!(
        served.contains("beam-contributor"),
        "el free con tool-use es el primero del grupo: {served}"
    );
    assert!(
        !served.contains("claude-haiku-5.5-batch"),
        "el -batch sin tool-use no puede atender tool_choice required: {served}"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        1,
        "el chat debe llegar al upstream con el modelo elegido"
    );
    assert_eq!(ci_mock.count("claude-haiku-5.5-batch"), 0);
}

/// Sin exigencia de tool call, el grupo de CI ordena por precio: el free
/// (blend 0) primero, y el `-batch` (barato, sin tool-use) antes del
/// `deepseek-v3.1` de pago.
#[tokio::test]
async fn plain_request_serves_cheapest_ci_model_first() {
    let (ci_base, _ci_mock) = spawn_ci(ci_catalog()).await;
    let yaml = r#"
route:
  - name: ci-plain
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    let response = chat(&gateway, "ci-plain").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("beam-contributor"),
        "el free (blend 0) es el primero del grupo: {served}"
    );
}

// ---------------------------------------------------------------------------
// 1.8 — Catálogo CI caído ⇒ la ruta sigue con OpenRouter + evento provider
// ---------------------------------------------------------------------------

/// Scenario: Catálogo de un proveedor caído no afecta al resto: el mock de CI
/// responde 500 en `/models`, la petición se sirve con el candidato free de
/// OpenRouter y se registra el error de descubrimiento con
/// `provider="cheaperinference"`.
#[tokio::test]
async fn ci_catalog_down_still_serves_openrouter_and_records_provider_event() {
    let (ci_base, ci_mock) = spawn_ci(json!({"data": []})).await;
    ci_mock.set_models_failure(true);
    let or_base = spawn_or(or_free_catalog()).await;
    let yaml = r#"
route:
  - name: ci-down
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
      - kind: openrouter_free
        profile: code
        base_url: "{or_base}"
        api_key_env: "{or_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, &or_base, "").await;
    let (logs, _guard) = capture_logs();

    let response = chat(&gateway, "ci-down").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "la ruta debe seguir sirviendo con OpenRouter"
    );
    let served = backend_header(&response);
    assert!(
        served.contains("dyn/aa:free"),
        "el candidato free de OpenRouter atiende la petición: {served}"
    );

    // El intento de descubrimiento del catálogo caído ya se ha producido
    // (expansión on-demand del backend); espera al registro del fallo.
    wait_for_models_requests(&ci_mock, 1).await;

    let logs = logs.lock().expect("lock logs").clone();
    let event = log_with_provider(&logs, "cheaperinference");
    assert!(
        event.is_some(),
        "falta el evento de error de descubrimiento con provider=cheaperinference; logs: {logs:?}"
    );
    let event = event.expect("comprobado arriba");
    assert!(
        event.contains("discovery") || event.contains("event_type"),
        "el evento con provider=cheaperinference debe ser de descubrimiento: {event}"
    );
}

// ---------------------------------------------------------------------------
// 1.9 — api_key_env sin resolver ⇒ missing_api_key, resto de la ruta OK
// ---------------------------------------------------------------------------

/// Scenario: API key ausente: el backend CI se excluye con
/// `result="missing_api_key"` y el resto de la ruta (estático) sigue OK.
#[tokio::test]
async fn missing_api_key_excludes_ci_backend_and_rest_of_route_serves() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog()).await;
    let echo_base = spawn_echo().await;
    let yaml = r#"
route:
  - name: ci-missing-key
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "CI_TEST_MISSING_NEVER_SET"
        discovery:
          refresh_interval_ms: 300000
      - base_url: "{echo_base}"
        model: "static-fallback"
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", &echo_base).await;

    let response = chat(&gateway, "ci-missing-key").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("static-fallback"),
        "el backend estático de la ruta atiende la petición: {served}"
    );
    assert_eq!(
        ci_mock.models_requests(),
        0,
        "el backend sin API key no debe llegar a pedir catálogo"
    );

    let body = get_metrics(&gateway).await;
    // `provider="cheaperinference"` desambigua la serie del backend CI de la
    // del estático de la misma ruta (mismo `route` y `result` con valor 0): el
    // orden de series del exportador OTel-Prometheus no es determinista.
    assert!(
        series_value(
            &body,
            &[
                "llm_gateway_backend_attempts_total",
                r#"route="ci-missing-key""#,
                r#"provider="cheaperinference""#,
                r#"result="missing_api_key""#,
            ]
        )
        .is_some_and(|value| value.parse::<f64>() == Ok(1.0)),
        "falta el intento con result=missing_api_key:\n{body}"
    );
    assert_eq!(
        series_value(
            &body,
            &["llm_gateway_failover_total", r#"route="ci-missing-key""#]
        ),
        Some("0"),
        "un backend saltado no es un intento:\n{body}"
    );
}

// ---------------------------------------------------------------------------
// 1.10 — atributo `provider` en métricas y en el evento gateway_requests
// ---------------------------------------------------------------------------

/// Scenario: Atributo provider en el intento: la petición atendida por CI
/// registra `llm_gateway_backend_attempts_total{provider="cheaperinference"}`,
/// el gauge de precio del seleccionado con el mismo atributo y el evento
/// `gateway_requests` con `provider="cheaperinference"`.
#[tokio::test]
async fn metrics_expose_provider_attribute_for_ci_backend() {
    let (ci_base, _ci_mock) = spawn_ci(ci_catalog()).await;
    let yaml = r#"
route:
  - name: ci-metrics
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;
    let (logs, _guard) = capture_logs();

    let response = chat_with_request_id(&gateway, "ci-metrics", "ci-provider-req").await;
    assert_eq!(response.status(), StatusCode::OK);

    let body = get_metrics(&gateway).await;
    assert_eq!(
        series_value(
            &body,
            &[
                "llm_gateway_backend_attempts_total",
                r#"route="ci-metrics""#,
                r#"provider="cheaperinference""#,
                r#"result="success""#,
            ]
        ),
        Some("1"),
        "el intento debe llevar provider=cheaperinference:\n{body}"
    );
    assert!(
        series_value(
            &body,
            &[
                "llm_gateway_selected_model_price_usd",
                r#"route="ci-metrics""#,
                r#"provider="cheaperinference""#,
            ]
        )
        .is_some(),
        "el gauge del precio del seleccionado debe llevar provider=cheaperinference:\n{body}"
    );

    let logs = logs.lock().expect("lock logs").clone();
    let event = find_request_event(&logs, "ci-provider-req");
    assert!(
        event.contains("provider=cheaperinference")
            || event.contains("provider=\"cheaperinference\""),
        "el evento gateway_requests debe llevar provider=cheaperinference: {event}"
    );
}

/// El gauge de la lista curada también gana el atributo `provider` (D4): para
/// un backend de pago de OpenRouter, `provider="openrouter"`.
///
/// El gauge solo se publica tras un refresco del catálogo
/// (`Registry::spawn_refresh`), así que el test arranca el gateway a mano para
/// poder lanzar el ticker (el primer tick es inmediato).
#[tokio::test]
async fn metrics_expose_provider_attribute_on_allowlist_price_gauge() {
    let or_base = spawn_or(or_paid_catalog()).await;
    let yaml = r#"
route:
  - name: or-paid-provider
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{or_base}"
        api_key_env: "{or_key}"
        discovery:
          refresh_interval_ms: 300000
          allow: ["acme/flash-*"]
"#;
    ensure_test_api_keys();
    let yaml = yaml
        .replace("{or_base}", &or_base)
        .replace("{or_key}", OR_KEY_ENV);
    let config: GatewayConfig = serde_saphyr::from_str(&yaml).expect("config de test válida");
    let state = AppState::new(config).expect("construir AppState");
    let _refresh_handles = state.discovery.spawn_refresh();
    let gateway = spawn(router(state)).await;

    let response = chat(&gateway, "or-paid-provider").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        backend_header(&response).contains("acme/flash-a"),
        "el más barato de la lista curada se selecciona primero"
    );

    let body = get_metrics(&gateway).await;
    assert!(
        series_value(
            &body,
            &[
                "llm_gateway_allowlist_price_usd",
                r#"provider="openrouter""#,
            ]
        )
        .is_some(),
        "el gauge de la lista curada debe llevar provider=openrouter:\n{body}"
    );
    assert_eq!(
        series_value(
            &body,
            &[
                "llm_gateway_backend_attempts_total",
                r#"route="or-paid-provider""#,
                r#"provider="openrouter""#,
                r#"result="success""#,
            ]
        ),
        Some("1"),
        "el intento del backend de pago lleva provider=openrouter:\n{body}"
    );
}

// ---------------------------------------------------------------------------
// Auditoría — grupo mixto natural: el precio real de OpenRouter llega al
// arbitraje (antes entraba como (0,0) ⇒ is_free y ganaba siempre)
// ---------------------------------------------------------------------------

/// YAML de una ruta mixta: OpenRouter de pago **primero** en la config (más
/// caro) y CheaperInference **segundo** (más barato). El arbitraje debe
/// invertirlos por precio dentro del grupo del canónico compartido.
fn mixed_route_yaml() -> String {
    r#"
route:
  - name: mix-natural
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{or_base}"
        api_key_env: "{or_key}"
        discovery:
          refresh_interval_ms: 300000
          allow: ["deepseek/*"]
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#
    .to_owned()
}

/// YAML de la ruta mixta con `model_aliases`: el slug de OpenRouter
/// (`deepseek/deepseek-chat`, canónico natural `deepseek-chat`) se agrupa con
/// el de CI (`deepseek-v3.1`) bajo una identidad explícita.
fn mixed_alias_route_yaml() -> String {
    r#"
model_aliases:
  "deepseek-v3.1":
    - "openrouter:deepseek/deepseek-chat"
    - "cheaperinference:deepseek-v3.1"
route:
  - name: mix-alias
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{or_base}"
        api_key_env: "{or_key}"
        discovery:
          refresh_interval_ms: 300000
          allow: ["deepseek/*"]
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#
    .to_owned()
}

/// Scenario: Mismo modelo en dos proveedores gana el más barato (grupo natural,
/// sin aliases): CI (0.8125/1.625 USD/Mtok) delante del OR de pago
/// (1.25/2.5 USD/Mtok), aunque OR va primero en la config. El **orden de
/// intentos** se afirma con los contadores del mock: CI atiende y OR no recibe
/// ningún chat.
#[tokio::test]
async fn mixed_group_natural_serves_cheaper_ci_first() {
    ensure_test_api_keys();
    let (or_base, or_mock) = spawn_or_mock(or_deepseek_catalog()).await;
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_paid_only()).await;
    let yaml = mixed_route_yaml()
        .replace("{or_base}", &or_base)
        .replace("{or_key}", OR_KEY_ENV)
        .replace("{ci_base}", &ci_base)
        .replace("{ci_key}", CI_KEY_ENV);
    let gateway = spawn_gateway_yaml(&yaml).await;

    let response = chat(&gateway, "mix-natural").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "el grupo mixto debe atender la petición"
    );
    let served = backend_header(&response);
    assert!(
        served.contains(&format!("{ci_base}/v1#deepseek-v3.1")),
        "el más barato (CI) debe ser el primer intento del grupo: {served}"
    );
    assert_eq!(
        ci_mock.count("deepseek-v3.1"),
        1,
        "CI recibe el primer intento (orden de intentos)"
    );
    assert_eq!(
        or_mock.count("deepseek/deepseek-v3.1"),
        0,
        "con CI disponible, OR no debe recibir ningún intento"
    );
}

/// Scenario: OR queda como fallback inmediato del grupo natural: con el chat de
/// CI respondiendo `503`, el primer intento es CI (falla) y el segundo OR
/// (atiende). El failover confirma que comparten grupo y el orden de intentos.
#[tokio::test]
async fn mixed_group_natural_fails_over_from_ci_to_openrouter() {
    ensure_test_api_keys();
    let (or_base, or_mock) = spawn_or_mock(or_deepseek_catalog()).await;
    let (ci_base, ci_mock) = spawn_ci(ci_catalog()).await;
    let yaml = mixed_route_yaml()
        .replace("{or_base}", &or_base)
        .replace("{or_key}", OR_KEY_ENV)
        .replace("{ci_base}", &ci_base)
        .replace("{ci_key}", CI_KEY_ENV);
    let gateway = spawn_gateway_yaml(&yaml).await;
    ci_mock.set_chat_failure(true);

    let response = chat(&gateway, "mix-natural").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "OR debe atender tras el fallo de CI"
    );
    assert_eq!(
        ci_mock.count("deepseek-v3.1"),
        1,
        "CI es el primer intento (aunque falle): orden de intentos"
    );
    assert_eq!(
        or_mock.count("deepseek/deepseek-v3.1"),
        1,
        "OR es el segundo intento: fallback inmediato del mismo grupo"
    );
    let served = backend_header(&response);
    assert!(
        served.contains("deepseek/deepseek-v3.1"),
        "el fallback sirve con OR: {served}"
    );
    let body = get_metrics(&gateway).await;
    assert_eq!(
        series_value(
            &body,
            &["llm_gateway_failover_total", r#"route="mix-natural""#]
        ),
        Some("1"),
        "el failover CI→OR debe quedar registrado:\n{body}"
    );
}

/// Scenario: Alias agrupa nombres distintos: sin el alias, el slug OR
/// (`deepseek/deepseek-chat`) sería un grupo propio en la posición 0 y serviría
/// primero; con el alias comparte grupo con CI, que es más barato y gana.
#[tokio::test]
async fn mixed_group_via_alias_serves_cheaper_ci_first() {
    ensure_test_api_keys();
    let (or_base, or_mock) = spawn_or_mock(or_deepseek_chat_catalog()).await;
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_paid_only()).await;
    let yaml = mixed_alias_route_yaml()
        .replace("{or_base}", &or_base)
        .replace("{or_key}", OR_KEY_ENV)
        .replace("{ci_base}", &ci_base)
        .replace("{ci_key}", CI_KEY_ENV);
    let gateway = spawn_gateway_yaml(&yaml).await;

    let response = chat(&gateway, "mix-alias").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "el grupo por alias debe atender la petición"
    );
    let served = backend_header(&response);
    assert!(
        served.contains(&format!("{ci_base}/v1#deepseek-v3.1")),
        "el alias agrupa ambos slugs y el más barato (CI) gana: {served}"
    );
    assert_eq!(
        ci_mock.count("deepseek-v3.1"),
        1,
        "CI recibe el primer intento del grupo por alias"
    );
    assert_eq!(
        or_mock.count("deepseek/deepseek-chat"),
        0,
        "OR (más caro) queda como fallback sin recibir intento"
    );
}

// ---------------------------------------------------------------------------
// Auditoría — contrato de URL: el gateway pide exactamente `/v1/models` y
// `/v1/chat/completions` sobre el host configurado
// ---------------------------------------------------------------------------

/// Contrato de URL (dato verificado con la API real): `base_url` es el host de
/// la API (p. ej. `https://api.cheaperinference.com`) y el gateway forma
/// `GET {base_url}/v1/models` y `POST {base_url}/v1/chat/completions`. El mock
/// registra el path exacto de cada petición.
#[tokio::test]
async fn cheaperinference_requests_exact_v1_paths() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog()).await;
    let yaml = r#"
route:
  - name: ci-url-contract
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    let response = chat(&gateway, "ci-url-contract").await;
    assert_eq!(response.status(), StatusCode::OK);

    assert_eq!(
        ci_mock.paths(),
        vec!["/v1/models".to_owned(), "/v1/chat/completions".to_owned(),],
        "el catálogo y el chat deben pedir exactamente las rutas /v1"
    );
}

// ---------------------------------------------------------------------------
// Exclusión por configuración (change `add-cheaperinference-model-exclusions`)
// ---------------------------------------------------------------------------

/// Catálogo CI con un modelo excluido y otro elegible.
fn ci_catalog_with_excluded() -> Value {
    json!({
        "object": "list",
        "data": [
            {
                "id": "beam-contributor",
                "context_length": 128000,
                "type": "text",
                "capabilities": {"vision": false, "video": false,
                                 "reasoning": true, "streaming": true,
                                 "image_generation": false, "image_edit": false},
                "features": ["reasoning", "tool-use", "structured-output"],
                "is_free": true,
                "pricing": {
                    "input_per_million": "0.000000",
                    "output_per_million": "0.000000",
                    "discount_percent": "0.00"
                }
            },
            {
                "id": "deepseek-v3.1",
                "context_length": 128000,
                "type": "text",
                "capabilities": {"vision": false, "video": false,
                                 "reasoning": true, "streaming": true,
                                 "image_generation": false, "image_edit": false},
                "features": ["tool-use", "reasoning", "context-128k"],
                "is_free": false,
                "pricing": {
                    "input_per_million": "0.812500",
                    "output_per_million": "1.625000",
                    "discount_percent": "35.00",
                    "list_input_per_million": "1.250000",
                    "list_output_per_million": "2.500000"
                }
            }
        ]
    })
}

/// Scenario: modelo excluido por `discovery.overrides.exclude` no es candidato.
///
/// - Given un backend `cheaperinference` con `discovery.overrides.exclude: ["beam-contributor"]`
/// - When el catálogo de CI ofrece `beam-contributor` y `deepseek-v3.1`
/// - Then `beam-contributor` no aparece entre los candidatos del backend
/// - And se incrementa la métrica de exclusión con motivo `config_exclude`
#[tokio::test]
async fn excluded_model_not_candidate_and_metrics_incremented() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_with_excluded()).await;
    let yaml = r#"
route:
  - name: ci-exclude
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
          overrides:
            exclude: ["beam-contributor"]
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    // El free `beam-contributor` está excluido, debe servir el de pago `deepseek-v3.1`
    let response = chat(&gateway, "ci-exclude").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("deepseek-v3.1"),
        "el modelo excluido no debe ser candidato: {served}"
    );
    assert!(
        !served.contains("beam-contributor"),
        "beam-contributor no debe ser servido: {served}"
    );
    assert_eq!(
        ci_mock.count("deepseek-v3.1"),
        1,
        "el modelo no excluido debe atender la petición"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        0,
        "el modelo excluido no debe recibir ningún intento"
    );

    // Métrica de exclusión por configuración (contador global, puede haber ruido de otros tests)
    let body = get_metrics(&gateway).await;
    assert!(
        series_value(
            &body,
            &[
                "llm_gateway_candidate_exclusions_total",
                r#"reason="config_exclude""#,
            ]
        )
        .is_some_and(|value| value.parse::<u64>().is_ok_and(|v| v >= 1)),
        "falta la exclusión con motivo config_exclude:\n{body}"
    );
}

/// Scenario: exclusión ausente o vacía no descarta nada.
///
/// - Given un backend `cheaperinference` sin `discovery.overrides` (o con `exclude` vacío)
/// - When se expande su catálogo
/// - Then todos los modelos elegibles permanecen como candidatos
#[tokio::test]
async fn empty_or_missing_exclude_does_not_discard() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_with_excluded()).await;
    let yaml = r#"
route:
  - name: ci-no-exclude
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    // Sin exclusión, el free `beam-contributor` (blend 0) debe ser el primero
    let response = chat(&gateway, "ci-no-exclude").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("beam-contributor"),
        "sin exclusión el free es el primero: {served}"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        1,
        "el free no excluido debe atender la petición"
    );
}

/// Scenario: lista de exclusión vacía explícita (`exclude: []`) no descarta nada.
///
/// - Given un backend `cheaperinference` con `discovery.overrides.exclude: []`
/// - When se expande su catálogo
/// - Then todos los modelos elegibles permanecen como candidatos
#[tokio::test]
async fn explicit_empty_exclude_does_not_discard() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_with_excluded()).await;
    let yaml = r#"
route:
  - name: ci-empty-exclude
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
          overrides:
            exclude: []
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    // Con `exclude: []` explícito, el free `beam-contributor` (blend 0) debe ser el primero
    let response = chat(&gateway, "ci-empty-exclude").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("beam-contributor"),
        "con exclude: [] el free sigue siendo el primero: {served}"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        1,
        "el free no excluido debe atender la petición"
    );
}

/// Scenario: coincidencia exacta, no por prefijo.
///
/// - Given `discovery.overrides.exclude: ["beam"]`
/// - When el catálogo ofrece `beam-contributor`
/// - Then `beam-contributor` NO se excluye (la coincidencia es exacta)
///
/// Nota: la lógica de coincidencia exacta se verifica exhaustivamente en el test
/// unitario `free_gate::excluded_by_config_exact_match_only`. Este test de
/// integración confirma que el comportamiento se respeta en el pipeline completo.
#[tokio::test]
async fn exact_match_not_prefix() {
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_with_excluded()).await;
    let yaml = r#"
route:
  - name: ci-exact-match
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
          overrides:
            exclude: ["beam"]
"#;
    let gateway = spawn_gateway(yaml, &ci_base, "", "").await;

    // `beam` no coincide exactamente con `beam-contributor`, así que el free debe ser candidato
    let response = chat(&gateway, "ci-exact-match").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("beam-contributor"),
        "beam-contributor no debe excluirse por prefijo 'beam': {served}"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        1,
        "beam-contributor debe atender la petición (no excluido por prefijo)"
    );
}

/// Scenario: la exclusión es por backend, no global.
///
/// - Given un `exclude` con un id en el backend `cheaperinference`
/// - When el mismo id aparece en un backend OpenRouter
/// - Then el backend OpenRouter no se ve afectado por esa lista
#[tokio::test]
async fn exclude_is_per_backend_not_global() {
    // Catálogo CI que SOLO tiene el modelo excluido (así no hay alternativas en CI)
    let ci_catalog_only_excluded = json!({
        "object": "list",
        "data": [{
            "id": "beam-contributor",
            "context_length": 128000,
            "type": "text",
            "capabilities": {"vision": false, "video": false,
                             "reasoning": true, "streaming": true,
                             "image_generation": false, "image_edit": false},
            "features": ["reasoning", "tool-use", "structured-output"],
            "is_free": true,
            "pricing": {
                "input_per_million": "0.000000",
                "output_per_million": "0.000000",
                "discount_percent": "0.00"
            }
        }]
    });
    let (ci_base, ci_mock) = spawn_ci(ci_catalog_only_excluded).await;
    // Mock de OpenRouter que ofrece el MISMO id (`beam-contributor`) a precio de pago
    let or_catalog = json!({"data": [
        {"id": "beam-contributor", "name": "Beam", "context_length": 128000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0.000001", "completion": "0.000002"}}
    ]});
    let (or_base, or_mock) = spawn_or_mock(or_catalog).await;

    let yaml = r#"
route:
  - name: ci-or-isolation
    backend:
      - kind: cheaperinference
        base_url: "{ci_base}"
        api_key_env: "{ci_key}"
        discovery:
          refresh_interval_ms: 300000
          overrides:
            exclude: ["beam-contributor"]
      - kind: openrouter_paid
        profile: code
        base_url: "{or_base}"
        api_key_env: "{or_key}"
        discovery:
          refresh_interval_ms: 300000
          allow: ["*"]
"#;
    let gateway = spawn_gateway(yaml, &ci_base, &or_base, "").await;

    // El backend CI tiene `beam-contributor` excluido y no tiene otros modelos.
    // El backend OR ofrece `beam-contributor` y no está afectado por el exclude de CI.
    // El arbitraje debe elegir el candidato de OR.
    let response = chat(&gateway, "ci-or-isolation").await;
    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    // El modelo servido debe venir del backend OpenRouter (su base_url)
    assert!(
        served.contains(&or_base),
        "el modelo debe servirse desde OpenRouter (backend no afectado por exclude de CI): {served}"
    );
    // Verificar que CI no recibió el chat (su modelo estaba excluido)
    assert_eq!(
        ci_mock.count("beam-contributor"),
        0,
        "CI no debe recibir chat porque su modelo está excluido"
    );
    // Verificar que OR sí recibió el chat
    assert_eq!(
        or_mock.count("beam-contributor"),
        1,
        "OR debe atender la petición (su backend no ve el exclude de CI)"
    );
}

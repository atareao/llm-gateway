//! Tests de integración del enrutado dinámico `openrouter_free`.
//!
//! Se levanta un mock de OpenRouter que sirve a la vez `GET /v1/models` (catálogo)
//! y `POST /v1/chat/completions` (comportamiento por modelo), y el gateway real
//! sobre un puerto efímero.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Variable de entorno con la API key de prueba.
const KEY_ENV: &str = "OPENROUTER_FREE_ROUTING_TEST_KEY";

/// Comportamiento de un modelo en el mock de chat.
#[derive(Clone)]
struct Behaviour {
    status: StatusCode,
    retry_after: Option<String>,
}

impl Behaviour {
    fn status(status: StatusCode) -> Self {
        Self {
            status,
            retry_after: None,
        }
    }
}

/// Estado del mock de OpenRouter: catálogo + comportamiento y contadores por modelo.
struct OpenRouterMock {
    catalog: Value,
    /// Si está activo, `GET /models` responde 500.
    models_failing: AtomicBool,
    /// Peticiones recibidas en `GET /v1/models`.
    models_requests: AtomicUsize,
    /// Peticiones a `GET /v1/models` que respondieron error.
    models_failures: AtomicUsize,
    behaviours: Mutex<HashMap<String, Behaviour>>,
    counts: Mutex<HashMap<String, usize>>,
    default: Behaviour,
}

impl OpenRouterMock {
    fn new(catalog: Value) -> Self {
        Self {
            catalog,
            models_failing: AtomicBool::new(false),
            models_requests: AtomicUsize::new(0),
            models_failures: AtomicUsize::new(0),
            behaviours: Mutex::new(HashMap::new()),
            counts: Mutex::new(HashMap::new()),
            default: Behaviour::status(StatusCode::OK),
        }
    }

    /// Simula un fallo de `GET /models` mientras `failing` sea `true`.
    fn set_models_failure(&self, failing: bool) {
        self.models_failing.store(failing, Ordering::SeqCst);
    }

    fn models_failing(&self) -> bool {
        self.models_failing.load(Ordering::SeqCst)
    }

    /// Peticiones totales recibidas en `GET /v1/models`.
    fn models_requests(&self) -> usize {
        self.models_requests.load(Ordering::SeqCst)
    }

    /// Peticiones a `GET /v1/models` que terminaron en error.
    fn models_failures(&self) -> usize {
        self.models_failures.load(Ordering::SeqCst)
    }

    fn set(&self, model: &str, status: StatusCode) {
        self.behaviours
            .lock()
            .expect("lock behaviours")
            .insert(model.to_owned(), Behaviour::status(status));
    }

    fn set_retry_after(&self, model: &str, status: StatusCode, seconds: u64) {
        self.behaviours.lock().expect("lock behaviours").insert(
            model.to_owned(),
            Behaviour {
                status,
                retry_after: Some(seconds.to_string()),
            },
        );
    }

    /// Fija un `Retry-After` con un valor literal (p. ej. una fecha HTTP).
    fn set_retry_after_value(&self, model: &str, status: StatusCode, value: &str) {
        self.behaviours.lock().expect("lock behaviours").insert(
            model.to_owned(),
            Behaviour {
                status,
                retry_after: Some(value.to_owned()),
            },
        );
    }

    fn count(&self, model: &str) -> usize {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .get(model)
            .unwrap_or(&0)
    }

    fn behaviour(&self, model: &str) -> Behaviour {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .entry(model.to_owned())
            .or_insert(0) += 1;
        self.behaviours
            .lock()
            .expect("lock behaviours")
            .get(model)
            .cloned()
            .unwrap_or_else(|| self.default.clone())
    }
}

async fn models_handler(State(mock): State<Arc<OpenRouterMock>>) -> Response {
    mock.models_requests.fetch_add(1, Ordering::SeqCst);
    if mock.models_failing() {
        mock.models_failures.fetch_add(1, Ordering::SeqCst);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            axum::Json(json!({"error": "modelos no disponibles"})),
        )
            .into_response();
    }
    axum::Json(mock.catalog.clone()).into_response()
}

async fn chat_handler(State(mock): State<Arc<OpenRouterMock>>, body: Bytes) -> Response {
    let model = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let behaviour = mock.behaviour(&model);

    let mut headers = HeaderMap::new();
    if let Some(value) = &behaviour.retry_after
        && let Ok(value) = HeaderValue::from_str(value)
    {
        headers.insert(header::RETRY_AFTER, value);
    }

    (
        behaviour.status,
        headers,
        axum::Json(json!({"model": model})),
    )
        .into_response()
}

/// Levanta el mock y devuelve su `base_url` (incluye `/v1`).
async fn spawn_openrouter(catalog: Value) -> (String, Arc<OpenRouterMock>) {
    let mock = Arc::new(OpenRouterMock::new(catalog));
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

/// Espera hasta que el mock registre al menos `at_least` fallos de
/// `GET /v1/models` (los refrescos en segundo plano no han terminado cuando
/// responde la petición que los dispara).
async fn wait_for_models_failures(mock: &OpenRouterMock, at_least: usize) {
    for _ in 0..100 {
        if mock.models_failures() >= at_least {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        mock.models_failures() >= at_least,
        "el mock no registró {at_least} fallo(s) de /v1/models: {} peticiones, {} fallos",
        mock.models_requests(),
        mock.models_failures()
    );
}

/// Catálogo con dos modelos free elegibles (mismo tier y contexto → orden por id).
fn two_model_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa:free", "name": "AA", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/bb:free", "name": "BB", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Catálogo con tres modelos free elegibles (mismo tier y contexto → orden por
/// id). El tercero permite distinguir el failover pegajoso de la rotación: con
/// dos modelos ambos modos sirven el mismo segundo modelo.
fn three_model_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa:free", "name": "AA", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/bb:free", "name": "BB", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/cc:free", "name": "CC", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Catálogo con un único modelo free elegible.
fn one_model_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa:free", "name": "AA", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Catálogo sin modelos elegibles (solo un modelo de pago).
fn no_eligible_catalog() -> Value {
    json!({"data": [
        {"id": "paid/only", "name": "Paid", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"], "pricing": {"prompt": "0.1", "completion": "0.1"}}
    ]})
}

/// Fija la API key de prueba una sola vez por proceso.
///
/// `std::env::set_var` no es seguro frente a lecturas concurrentes de entorno y
/// el resto de tests del binario corre en paralelo, así que la escritura se hace
/// aquí una única vez, antes de construir el primer `AppState`.
fn ensure_test_api_key() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // SAFETY: la escritura es única por proceso y precede a cualquier
        // lector del binario: todo test pasa antes por `ensure_test_api_key()`,
        // así que ningún `getenv` concurrente (`resolve_api_key`) puede
        // solaparse con este `set_var`. La unicidad del `OnceLock` es
        // necesaria, pero la soundness la da ese orden de acceso.
        unsafe { std::env::set_var(KEY_ENV, "test-key") };
    });
}

/// Levanta el gateway con la `yaml` dada (con `{base}` y `{key_env}` sustituidos).
async fn spawn_gateway(yaml: &str, base: &str, cooldown_ms: u64) -> String {
    ensure_test_api_key();
    let yaml = yaml
        .replace("{base}", base)
        .replace("{key_env}", KEY_ENV)
        .replace("{cooldown}", &cooldown_ms.to_string());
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

/// Scenario: Expansión en posición → los modelos dinámicos aparecen entre el
/// primer y el último backend estático.
#[tokio::test]
async fn dynamic_expands_between_static_backends() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("static/first", StatusCode::INTERNAL_SERVER_ERROR);
    mock.set("static/last", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - base_url: "{base}"
        model: "static/first"
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "static/last"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("dyn/aa:free"),
        "debe servir un modelo dinámico, got: {served}"
    );
    assert_eq!(
        mock.count("static/last"),
        0,
        "el último backend estático no debe contactarse si el dinámico responde"
    );
}

/// Scenario: Selección pegajosa por defecto → el primer modelo se mantiene
/// entre peticiones sucesivas mientras siga elegible.
#[tokio::test]
async fn sticky_by_default_keeps_same_model_between_requests() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let first = backend_header(&chat(&gateway, "free-code").await);
    let second = backend_header(&chat(&gateway, "free-code").await);

    // El identificador emitido lleva el modelo expandido, nunca `dynamic`.
    assert_eq!(first, format!("{base}#dyn/aa:free"), "1ª petición");
    assert_eq!(
        second,
        format!("{base}#dyn/aa:free"),
        "sin `rotation` la 2ª petición reutiliza el modelo pegajoso"
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        2,
        "el modelo pegajoso debe recibir ambas peticiones"
    );
    assert_eq!(
        mock.count("dyn/bb:free"),
        0,
        "sin `rotation` el failover no debe usarse mientras `aa` siga elegible"
    );
}

/// Scenario: Rotación round-robin opt-in → el primer modelo rota entre
/// peticiones cuando `discovery.rotation: true`.
#[tokio::test]
async fn rotation_true_rotates_between_requests() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          rotation: true
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let first = backend_header(&chat(&gateway, "free-code").await);
    let second = backend_header(&chat(&gateway, "free-code").await);

    assert_eq!(first, format!("{base}#dyn/aa:free"), "1ª petición");
    assert_eq!(second, format!("{base}#dyn/bb:free"), "2ª petición");
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "la rotación sirve `aa` una vez"
    );
    assert_eq!(
        mock.count("dyn/bb:free"),
        1,
        "la rotación sirve `bb` una vez"
    );
}

/// Scenario: Cambio de pegajoso por blacklist → el 429 marca `aa` y las
/// expansiones sucesivas se quedan en `bb` sin volver a tocar `aa`.
#[tokio::test]
async fn blacklisted_sticky_model_switches_and_stays() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "el modelo en blacklist no debe reintentarse"
    );
    assert_eq!(
        mock.count("dyn/bb:free"),
        2,
        "el nuevo pegajoso debe servir ambas peticiones tras el 429"
    );
}

/// Scenario: Failover pegajoso con tres modelos → tras blacklistear `aa`, la
/// siguiente petición repite `bb` (no avanza a `cc`).
///
/// Con `rotation: true` la 2ª petición serviría `cc` (round-robin sobre el
/// catálogo desplazado por el fallo), mientras que sin rotación repite `bb`.
/// Por eso los conteos `aa == 1`, `bb == 2`, `cc == 0` distinguen ambos modos;
/// con un catálogo de dos modelos la diferencia sería invisible.
#[tokio::test]
async fn sticky_failover_keeps_next_model_after_blacklist() {
    let (base, mock) = spawn_openrouter(three_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::OK);
    mock.set("dyn/cc:free", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let first = backend_header(&chat(&gateway, "free-code").await);
    let second = backend_header(&chat(&gateway, "free-code").await);

    assert_eq!(
        first,
        format!("{base}#dyn/bb:free"),
        "`aa` falla y se blacklistea: la 1ª petición cae a `bb`"
    );
    assert_eq!(
        second,
        format!("{base}#dyn/bb:free"),
        "sin `rotation` la 2ª petición conserva el pegajoso `bb`"
    );
    assert_eq!(mock.count("dyn/aa:free"), 1, "`aa` solo se intenta una vez");
    assert_eq!(mock.count("dyn/bb:free"), 2, "`bb` sirve ambas peticiones");
    assert_eq!(
        mock.count("dyn/cc:free"),
        0,
        "el failover pegajoso no debe avanzar a `cc`"
    );
}

/// Scenario: 429 marca el modelo en blacklist → no se reintenta en la siguiente.
#[tokio::test]
async fn a_429_blacklists_the_model() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "el modelo en blacklist no debe reintentarse"
    );
    assert_eq!(mock.count("dyn/bb:free"), 2);
}

/// Scenario: 5xx marca el modelo en blacklist.
#[tokio::test]
async fn a_5xx_blacklists_the_model() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::SERVICE_UNAVAILABLE);
    mock.set("dyn/bb:free", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "un 503 debe marcar el modelo en blacklist"
    );
}

/// Scenario: Expiración del cooldown → el modelo vuelve a ser elegible.
#[tokio::test]
async fn blacklist_cooldown_expires() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 50
"#;
    let gateway = spawn_gateway(yaml, &base, 50).await;

    // 1ª petición: único modelo elegible, responde 429 y entra en blacklist.
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::BAD_GATEWAY
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    // 2ª petición: el cooldown venció y el modelo vuelve a intentarse.
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::BAD_GATEWAY
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        2,
        "tras expirar el cooldown el modelo vuelve a intentarse"
    );
}

/// Scenario: Retry-After respetado → el modelo queda en blacklist al menos ese tiempo.
#[tokio::test]
async fn retry_after_extends_the_cooldown() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set_retry_after("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS, 30);
    mock.set("dyn/bb:free", StatusCode::OK);

    // Cooldown configurado pequeño; el Retry-After (30 s) debe mandar.
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 50
"#;
    let gateway = spawn_gateway(yaml, &base, 50).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "con Retry-After el modelo sigue en blacklist pasados 200 ms"
    );
}

/// A1: un `Retry-After` con fecha HTTP ya pasada no fuerza la blacklist.
#[tokio::test]
async fn past_http_date_retry_after_does_not_blacklist() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    // 200 (no reintentable) + `Retry-After` en fecha pasada: no debe marcar.
    mock.set_retry_after_value(
        "dyn/aa:free",
        StatusCode::OK,
        "Wed, 21 Oct 2015 07:28:00 GMT",
    );

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        2,
        "una fecha pasada no debe blacklistear el modelo"
    );
}

/// A1: un `Retry-After` con fecha HTTP futura sí marca el modelo.
#[tokio::test]
async fn future_http_date_retry_after_blacklists() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set_retry_after_value(
        "dyn/aa:free",
        StatusCode::OK,
        "Wed, 21 Oct 2099 07:28:00 GMT",
    );

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 50).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    // Muy por encima del cooldown configurado (50 ms): sigue en blacklist.
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "con Retry-After futuro el modelo queda en blacklist"
    );
}

/// Scenario: Free agotados → fallback al backend de pago declarado.
#[tokio::test]
async fn falls_back_to_paid_backend_when_free_fails() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::INTERNAL_SERVER_ERROR);
    mock.set("paid/model", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "paid/model"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&response).contains("paid/model"),
        "debe servirse con el backend de pago, got: {}",
        backend_header(&response)
    );
}

/// Scenario: Ruta sin backends utilizables → `AllBackendsFailed`.
#[tokio::test]
async fn all_backends_failed_when_no_candidates() {
    let (base, _mock) = spawn_openrouter(no_eligible_catalog()).await;
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);
    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["code"], json!("upstream_error"));
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("free-code")),
        "el error debe nombrar la ruta: {body}"
    );
}

/// Scenario: `list_models` refleja los modelos dinámicos elegibles.
#[tokio::test]
async fn list_models_includes_dynamic_models() {
    let (base, _mock) = spawn_openrouter(two_model_catalog()).await;
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    // Una petición previa puebla la caché del catálogo.
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );

    let body: Value = reqwest::Client::new()
        .get(format!("{gateway}/v1/models"))
        .send()
        .await
        .expect("request a /v1/models")
        .json()
        .await
        .expect("json");

    let mut ids: Vec<&str> = body["data"]
        .as_array()
        .expect("data")
        .iter()
        .filter_map(|m| m["id"].as_str())
        .collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        vec!["dyn/aa:free", "dyn/bb:free", "free-code"],
        "solo deben listarse la ruta y los modelos dinámicos elegibles"
    );
}

/// Scenario: catálogo dinámico vacío → el backend estático de respaldo sirve y
/// `/v1/models` no lista modelos dinámicos.
#[tokio::test]
async fn empty_catalog_serves_static_fallback() {
    let (base, mock) = spawn_openrouter(json!({"data": []})).await;
    mock.set("static/fallback", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "static/fallback"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&response).contains("static/fallback"),
        "un catálogo vacío debe dejar el respaldo estático, got: {}",
        backend_header(&response)
    );

    let body: Value = reqwest::Client::new()
        .get(format!("{gateway}/v1/models"))
        .send()
        .await
        .expect("request a /v1/models")
        .json()
        .await
        .expect("json");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .expect("data")
        .iter()
        .filter_map(|model| model["id"].as_str())
        .collect();
    assert!(
        !ids.iter().any(|id| id.starts_with("dyn/")),
        "sin catálogo no debe listarse ningún modelo dinámico: {ids:?}"
    );
}

/// Scenario: TTL vencido + fallo de `/models` → se sirve la caché previa sin
/// error mientras el refresco de fondo falla.
#[tokio::test]
async fn expired_ttl_with_models_failure_reuses_previous_cache() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 50
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let first = chat(&gateway, "free-code").await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&first).contains("dyn/aa:free"),
        "la primera petición puebla la caché: {}",
        backend_header(&first)
    );

    mock.set_models_failure(true);
    tokio::time::sleep(Duration::from_millis(120)).await;

    let second = chat(&gateway, "free-code").await;
    assert_eq!(
        second.status(),
        reqwest::StatusCode::OK,
        "un refresco fallido no debe romper la petición"
    );
    assert!(
        backend_header(&second).contains("dyn/aa:free"),
        "debe reutilizarse el catálogo previo: {}",
        backend_header(&second)
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        2,
        "el modelo cacheado se sirve también con /models caído"
    );
    wait_for_models_failures(&mock, 1).await;
    assert!(
        mock.models_requests() >= 2,
        "un TTL vencido debe volver a pedir /v1/models: {} peticiones",
        mock.models_requests()
    );
    assert!(
        mock.models_failures() >= 1,
        "el refresco del TTL vencido debe fallar y conservar la caché: {} fallos",
        mock.models_failures()
    );
}

/// Scenario complementario: sin caché previa y `/models` fallando → la ruta
/// dinámica no aporta candidatos y responde el backend estático, sin pánico.
#[tokio::test]
async fn models_failure_without_cache_uses_static_fallback() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set_models_failure(true);
    mock.set("static/fallback", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "static/fallback"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&response).contains("static/fallback"),
        "sin catálogo disponible debe servir el respaldo: {}",
        backend_header(&response)
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        0,
        "la caché en frío falló y no debe proponerse ningún modelo dinámico"
    );
    assert!(
        mock.models_requests() >= 1,
        "la caché en frío debe intentar /v1/models al menos una vez"
    );
    assert!(
        mock.models_failures() >= 1,
        "el intento de /v1/models en frío debe contabilizarse como fallo"
    );
}

/// Scenario: blacklist compartida por `base_url` → un 429 desde una ruta
/// excluye el modelo en la otra ruta mientras dure el cooldown.
#[tokio::test]
async fn blacklist_is_shared_between_routes_with_same_base_url() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::TOO_MANY_REQUESTS);
    mock.set("dyn/bb:free", StatusCode::OK);

    // Dos perfiles distintos con el mismo modelo compartido al frente: la
    // blacklist es global, así que el 429 de la ruta A también afecta a la B.
    let yaml = r#"
route:
  - name: route-a
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
          overrides:
            include: ["dyn/aa:free"]
  - name: route-b
    backend:
      - kind: openrouter_free
        profile: writer
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
          overrides:
            include: ["dyn/aa:free"]
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    // Ruta A: el modelo compartido responde 429 y se marca; el failover sirve
    // el siguiente modelo dinámico.
    let first = chat(&gateway, "route-a").await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&first).contains("dyn/bb:free"),
        "la ruta A debe caer al siguiente modelo: {}",
        backend_header(&first)
    );

    // Ruta B: el modelo compartido sigue en blacklist y no recibe una segunda
    // petición; se sirve el otro modelo.
    let second = chat(&gateway, "route-b").await;
    assert_eq!(second.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&second).contains("dyn/bb:free"),
        "la ruta B no debe proponer el modelo en blacklist: {}",
        backend_header(&second)
    );

    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "el modelo compartido solo debe contactarse una vez"
    );
    assert_eq!(
        mock.count("dyn/bb:free"),
        2,
        "cada ruta usa el siguiente modelo"
    );
}

/// Scenario: Perfil sin modelos elegibles → el dinámico se queda sin candidatos
/// por filtrado (`min_context`), no por catálogo vacío, y la ruta continúa con
/// el siguiente backend estático.
#[tokio::test]
async fn min_context_leaves_dynamic_without_candidates_and_uses_static() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;
    mock.set("static/fallback", StatusCode::OK);

    // El catálogo tiene modelos (context_length bajo el min_context del test), pero todos quedan por
    // debajo de `min_context`, así que el dinámico no aporta candidatos.
    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
          min_context: 1000000
      - base_url: "{base}"
        model: "static/fallback"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("static/fallback"),
        "sin modelos que superen min_context debe servir el estático, got: {served}"
    );
    assert!(
        !served.contains("dyn/"),
        "el filtrado no debe dejar ningún candidato dinámico, got: {served}"
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        0,
        "el modelo filtrado no debe contactarse"
    );
    assert_eq!(
        mock.count("dyn/bb:free"),
        0,
        "el modelo filtrado no debe contactarse"
    );
    assert!(
        mock.models_requests() >= 1,
        "el catálogo se consultó; el dinámico se queda sin candidatos por filtrado, no por catálogo vacío"
    );
}

/// Scenario: un único catálogo compartido por `base_url` → dos rutas con la
/// misma `base_url` y el mismo TTL comparten un solo `GET /models`.
#[tokio::test]
async fn same_base_url_shares_one_catalog_fetch_between_routes() {
    let (base, mock) = spawn_openrouter(two_model_catalog()).await;

    let yaml = r#"
route:
  - name: route-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
  - name: route-writer
    backend:
      - kind: openrouter_free
        profile: writer
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let first = chat(&gateway, "route-code").await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&first).contains("dyn/"),
        "la primera ruta debe resolver un modelo dinámico: {}",
        backend_header(&first)
    );

    let second = chat(&gateway, "route-writer").await;
    assert_eq!(second.status(), reqwest::StatusCode::OK);
    assert!(
        backend_header(&second).contains("dyn/"),
        "la segunda ruta debe resolver un modelo dinámico: {}",
        backend_header(&second)
    );

    assert_eq!(
        mock.models_requests(),
        1,
        "las dos rutas con la misma base_url deben compartir un único GET /models"
    );
}

/// Scenario: `/v1/models` deduplica sin duplicados → dos backends dinámicos con
/// perfiles distintos y modelos solapados producen identificadores únicos.
#[tokio::test]
async fn list_models_deduplicates_overlapping_dynamic_models() {
    let (base, _mock) = spawn_openrouter(two_model_catalog()).await;

    let yaml = r#"
route:
  - name: route-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
  - name: route-writer
    backend:
      - kind: openrouter_free
        profile: writer
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let body: Value = reqwest::Client::new()
        .get(format!("{gateway}/v1/models"))
        .send()
        .await
        .expect("request a /v1/models")
        .json()
        .await
        .expect("json");

    let ids: Vec<&str> = body["data"]
        .as_array()
        .expect("data")
        .iter()
        .filter_map(|model| model["id"].as_str())
        .collect();

    assert_eq!(
        ids.len(),
        ids.iter().collect::<HashSet<_>>().len(),
        "ningún identificador debe repetirse: {ids:?}"
    );

    let dynamic: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| id.starts_with("dyn/"))
        .collect();
    let mut expected = dynamic.clone();
    expected.sort_unstable();
    expected.dedup();
    assert_eq!(
        dynamic, expected,
        "los modelos dinámicos solapados deben deduplicarse y quedar ordenados: {dynamic:?}"
    );
    assert_eq!(
        dynamic,
        vec!["dyn/aa:free", "dyn/bb:free"],
        "cada modelo solapado debe aparecer una sola vez"
    );
}

/// Scenario (fix-403-failover-free-tier): un 403 del tier free (indisponibilidad
/// regional) hace failover al fallback estático en vez de devolverse al cliente.
#[tokio::test]
async fn free_tier_403_fails_over_to_static_fallback() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::FORBIDDEN);
    mock.set("paid/model", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "paid/model"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "un 403 del tier free debe hacer failover, no devolverse al cliente"
    );
    assert!(
        backend_header(&response).contains("paid/model"),
        "debe servirse con el fallback estático, got: {}",
        backend_header(&response)
    );
}

/// Scenario (fix-403-failover-free-tier): un 403 del tier free blacklistea el
/// modelo, así una segunda petición no vuelve a intentarlo (va directa al
/// fallback).
#[tokio::test]
async fn free_tier_403_blacklists_model() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::FORBIDDEN);
    mock.set("paid/model", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "paid/model"
        api_key_env: "{key_env}"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "el modelo free con 403 debe intentarse una sola vez"
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "tras el 403 el modelo free queda blacklisteado y no se reintenta"
    );
}

/// Scenario (fix-403-failover-free-tier): un 403 de un backend estático NO hace
/// failover (se devuelve al cliente); el 403 solo es reintentable en el tier
/// free.
#[tokio::test]
async fn static_backend_403_does_not_fail_over() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("static/first", StatusCode::FORBIDDEN);
    mock.set("static/last", StatusCode::OK);

    let yaml = r#"
route:
  - name: static-only
    backend:
      - base_url: "{base}"
        model: "static/first"
      - base_url: "{base}"
        model: "static/last"
"#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "static-only").await;
    assert_eq!(
        response.status(),
        reqwest::StatusCode::FORBIDDEN,
        "un 403 de un backend estático se devuelve al cliente sin failover"
    );
    assert_eq!(
        mock.count("static/last"),
        0,
        "el segundo backend estático no debe contactarse"
    );
}

/// Scenario (fix-404-failover-free-tier): un 404 del tier free hace failover
/// al backend de pago o estático en vez de devolverse al cliente.
#[tokio::test]
async fn free_tier_404_fails_over_to_static_fallback() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::NOT_FOUND);
    mock.set("paid/model", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "paid/model"
        api_key_env: "{key_env}"
 "#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "free-code").await;
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "un 404 del tier free debe hacer failover, no devolverse al cliente"
    );
    assert!(
        backend_header(&response).contains("paid/model"),
        "debe servirse con el fallback de pago, got: {}",
        backend_header(&response)
    );
}

/// Scenario (fix-404-failover-free-tier): un 404 del tier free blacklistea el
/// modelo, así una segunda petición no vuelve a intentarlo (va directa al
/// fallback).
#[tokio::test]
async fn free_tier_404_blacklists_model() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("dyn/aa:free", StatusCode::NOT_FOUND);
    mock.set("paid/model", StatusCode::OK);

    let yaml = r#"
route:
  - name: free-code
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{base}"
        api_key_env: "{key_env}"
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: {cooldown}
      - base_url: "{base}"
        model: "paid/model"
        api_key_env: "{key_env}"
 "#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "el modelo free con 404 debe intentarse una sola vez"
    );
    assert_eq!(
        chat(&gateway, "free-code").await.status(),
        reqwest::StatusCode::OK
    );
    assert_eq!(
        mock.count("dyn/aa:free"),
        1,
        "tras el 404 el modelo free queda blacklisteado y no se reintenta"
    );
}

/// Scenario (fix-404-failover-free-tier): un 404 de un backend estático NO hace
/// failover (se devuelve al cliente); el 404 solo es reintentable en el tier
/// free.
#[tokio::test]
async fn static_backend_404_does_not_fail_over() {
    let (base, mock) = spawn_openrouter(one_model_catalog()).await;
    mock.set("static/first", StatusCode::NOT_FOUND);
    mock.set("static/last", StatusCode::OK);

    let yaml = r#"
route:
  - name: static-only
    backend:
      - base_url: "{base}"
        model: "static/first"
      - base_url: "{base}"
        model: "static/last"
 "#;
    let gateway = spawn_gateway(yaml, &base, 60_000).await;

    let response = chat(&gateway, "static-only").await;
    assert_eq!(
        response.status(),
        reqwest::StatusCode::NOT_FOUND,
        "un 404 de un backend estático se devuelve al cliente sin failover"
    );
    assert_eq!(
        mock.count("static/last"),
        0,
        "el segundo backend estático no debe contactarse"
    );
}

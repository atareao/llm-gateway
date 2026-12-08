//! Tests de integración del gate free dinámico (change
//! `add-dynamic-free-gate`, issue #83).
//!
//! Escenarios de `openspec/changes/add-dynamic-free-gate/specs/gateway/spec.md`:
//! criterios de elegibilidad globales (min_context, exclude_unstable, contexto
//! de la petición), orden por preferencias (implicit-caching), `free_priority`
//! (orden de consumo del free entre proveedores) y gate de cuota por proveedor
//! (salto al siguiente free, pago solo al final).
//!
//! Se levantan mocks de OpenRouter (`/v1/models`, `/v1/chat/completions`,
//! `/v1/key`) y de CheaperInference (`/v1/models`, `/v1/chat/completions`), más
//! el gateway real sobre un puerto efímero. Sin red real.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::persistent_blacklist::{BLACKLIST_FILE, Entry};
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;

/// Serializador global para tests que usan el gauge `llm_gateway_persistent_blacklist`.
/// El gauge es una serie Prometheus global al proceso (sin etiquetas); `Metrics::new`
/// lo pre-registra a 0 en cada arranque de gateway. Bajo paralelismo, los arranques
/// concurrentes reescriben el gauge y causan flakiness (issue #89).
/// Tomamos este lock **una sola vez** al inicio de cada test que levanta gateway.
static GAUGE_SERIAL: OnceLock<AsyncMutex<()>> = OnceLock::new();

async fn serial() -> tokio::sync::MutexGuard<'static, ()> {
    GAUGE_SERIAL
        .get_or_init(|| AsyncMutex::new(()))
        .lock()
        .await
}

/// Variable de entorno con la API key de OpenRouter para estos tests.
const OR_KEY_ENV: &str = "FREE_GATE_OR_TEST_KEY";

/// Variable de entorno con la API key de CheaperInference para estos tests.
const CI_KEY_ENV: &str = "FREE_GATE_CI_TEST_KEY";

/// Fija las API keys de prueba una sola vez por proceso.
fn ensure_test_api_keys() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // SAFETY: escritura única por proceso antes de construir cualquier
        // `AppState`; el resto de tests pasa antes por `ensure_test_api_keys`.
        unsafe {
            std::env::set_var(OR_KEY_ENV, "or-test-key");
            std::env::set_var(CI_KEY_ENV, "ci-test-key");
        }
    });
}

// ---------------------------------------------------------------------------
// Mock de OpenRouter: catálogo + chat por modelo + endpoint de cuota
// ---------------------------------------------------------------------------

/// Respuesta configurada para `POST /v1/chat/completions` de un modelo.
#[derive(Clone)]
struct OrChat {
    status: StatusCode,
    body: Value,
}

impl OrChat {
    fn ok() -> Self {
        Self {
            status: StatusCode::OK,
            body: json!({"choices": [{"message": {"role": "assistant", "content": "hola"}}]}),
        }
    }

    /// `429` de cuota diaria free (`limit_source` autoritativo).
    fn daily_quota() -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            body: json!({"error": {"message": "quota",
                "metadata": {"limit_source": "openrouter_free_tier_daily"}}}),
        }
    }

    /// `200` con una llamada a herramienta: cumple `tool_choice: required`.
    fn with_tool_calls() -> Self {
        Self {
            status: StatusCode::OK,
            body: json!({"choices": [{"message": {"role": "assistant", "content": "",
                "tool_calls": [{"id": "call-1", "type": "function",
                    "function": {"name": "ping", "arguments": "{}"}}]}}]}),
        }
    }
}

/// Estado del mock de OpenRouter.
struct OrMock {
    catalog: Value,
    behaviours: Mutex<HashMap<String, OrChat>>,
    counts: Mutex<HashMap<String, usize>>,
}

impl OrMock {
    fn set(&self, model: &str, behaviour: OrChat) {
        self.behaviours
            .lock()
            .expect("lock behaviours")
            .insert(model.to_owned(), behaviour);
    }

    fn behaviour(&self, model: &str) -> OrChat {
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
            .unwrap_or_else(OrChat::ok)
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
    let behaviour = mock.behaviour(&model);
    (behaviour.status, axum::Json(behaviour.body)).into_response()
}

/// Levanta el mock de OpenRouter y devuelve su `base_url` (incluye `/v1`).
async fn spawn_or(catalog: Value) -> (String, Arc<OrMock>) {
    let mock = Arc::new(OrMock {
        catalog,
        behaviours: Mutex::new(HashMap::new()),
        counts: Mutex::new(HashMap::new()),
    });
    let app = Router::new()
        .route("/v1/models", get(or_models_handler))
        .route("/v1/chat/completions", post(or_chat_handler))
        .with_state(Arc::clone(&mock));
    (format!("{}/v1", spawn(app).await), mock)
}

// ---------------------------------------------------------------------------
// Mock de CheaperInference: catálogo + chat (sin endpoint de cuota)
// ---------------------------------------------------------------------------

/// Estado del mock de CheaperInference.
struct CiMock {
    catalog: Value,
    counts: Mutex<HashMap<String, usize>>,
}

impl CiMock {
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

async fn ci_models_handler(State(mock): State<Arc<CiMock>>) -> Response {
    axum::Json(mock.catalog.clone()).into_response()
}

async fn ci_chat_handler(State(mock): State<Arc<CiMock>>, body: Bytes) -> Response {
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
    (StatusCode::OK, axum::Json(json!({"model": model}))).into_response()
}

/// Levanta el mock de CheaperInference y devuelve su host (`base_url` de config,
/// sin prefijo `/v1`: el proveedor forma la URL con [`api_base`]).
async fn spawn_ci(catalog: Value) -> (String, Arc<CiMock>) {
    let mock = Arc::new(CiMock {
        catalog,
        counts: Mutex::new(HashMap::new()),
    });
    let app = Router::new()
        .route("/v1/models", get(ci_models_handler))
        .route("/v1/chat/completions", post(ci_chat_handler))
        .with_state(Arc::clone(&mock));
    (spawn(app).await, mock)
}

// ---------------------------------------------------------------------------
// Servidores y helpers HTTP
// ---------------------------------------------------------------------------

/// `std::sync::Arc` reexportado para los handlers de estado.
use std::sync::Arc;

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

/// Levanta el gateway con la `yaml` dada (sustituyendo `{or_base}`, `{ci_base}`
/// y las claves).
async fn spawn_gateway(yaml: &str, or_base: &str, ci_base: Option<&str>) -> String {
    spawn_gateway_inner(yaml, or_base, ci_base, None).await
}

/// Como [`spawn_gateway`], pero fija la ruta del fichero de blacklist
/// persistente vía [`AppState::build`]: los tests de persistencia aíslan su
/// estado en disco en un tempdir propio (el registro de métricas y el estado
/// son globales al proceso).
async fn spawn_gateway_with_blacklist(
    yaml: &str,
    or_base: &str,
    ci_base: Option<&str>,
    blacklist: std::path::PathBuf,
) -> String {
    spawn_gateway_inner(yaml, or_base, ci_base, Some(blacklist)).await
}

/// Construye el `AppState` desde `yaml` y lo sirve en un puerto efímero.
async fn spawn_gateway_inner(
    yaml: &str,
    or_base: &str,
    ci_base: Option<&str>,
    blacklist: Option<std::path::PathBuf>,
) -> String {
    ensure_test_api_keys();
    let mut yaml = yaml
        .replace("{or_base}", or_base)
        .replace("{or_key}", OR_KEY_ENV)
        .replace("{ci_key}", CI_KEY_ENV);
    if let Some(ci_base) = ci_base {
        yaml = yaml.replace("{ci_base}", ci_base);
    }
    let config: GatewayConfig = serde_saphyr::from_str(&yaml).expect("config de test válida");
    let state = AppState::build(config, blacklist).expect("construir AppState");
    spawn(router(state)).await
}

/// POST a `/v1/chat/completions` del gateway con el cuerpo dado.
async fn chat_with_body(gateway: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .expect("request al gateway")
}

/// POST con un mensaje de usuario de `chars` caracteres.
async fn chat_with_long_message(gateway: &str, chars: usize) -> reqwest::Response {
    chat_with_body(
        gateway,
        json!({
            "model": "free-gate",
            "messages": [{"role": "user", "content": "a".repeat(chars)}]
        }),
    )
    .await
}

/// POST estándar pidiendo la ruta `model`.
async fn chat(gateway: &str, model: &str) -> reqwest::Response {
    chat_with_body(
        gateway,
        json!({"model": model, "messages": [{"role": "user", "content": "hola"}]}),
    )
    .await
}

fn backend_header(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("x-gateway-backend")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

async fn get_metrics(gateway: &str) -> String {
    reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics")
}

// ---------------------------------------------------------------------------
// Catálogos (contexto 200000: por encima del min_context por defecto salvo
// que el test lo esté ejerciendo)
// ---------------------------------------------------------------------------

/// Catálogo OpenRouter free: un modelo con `tools`+`tool_choice`.
fn or_free_catalog(id: &str, context: u32, extra_params: &[&str]) -> Value {
    let mut params = vec!["tools", "tool_choice"];
    params.extend_from_slice(extra_params);
    json!({"data": [{
        "id": id, "name": id, "context_length": context,
        "supported_parameters": params,
        "pricing": {"prompt": "0", "completion": "0"}
    }]})
}

/// Catálogo OpenRouter free con dos modelos de igual contexto y precio: uno
/// declara `implicit_caching` y otro no (los ids fuerzan el orden por id).
fn or_free_caching_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/a-nocache:free", "name": "A", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/b-cache:free", "name": "B", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice", "implicit_caching"],
         "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Catálogo CI: un free con `tool-use` y contexto `context`.
fn ci_free_catalog(id: &str, context: u32) -> Value {
    json!({"object": "list", "data": [{
        "id": id,
        "context_length": context,
        "type": "text",
        "capabilities": {"vision": false, "video": false, "reasoning": false,
                         "streaming": true, "image_generation": false,
                         "image_edit": false},
        "features": ["tool-use"],
        "is_free": true,
        "pricing": {"input_per_million": "0.000000", "output_per_million": "0.000000",
                    "discount_percent": "0.00"}
    }]})
}

/// Bloque de backend CheaperInference para las rutas de test.
fn ci_backend() -> String {
    "      - kind: cheaperinference\n        base_url: \"{ci_base}\"\n        api_key_env: \"{ci_key}\"\n        discovery:\n          refresh_interval_ms: 300000\n"
        .to_owned()
}

/// Bloque de backend OpenRouter free para las rutas de test.
fn or_free_backend() -> String {
    "      - kind: openrouter_free\n        profile: code\n        base_url: \"{or_base}\"\n        api_key_env: \"{or_key}\"\n        discovery:\n          refresh_interval_ms: 300000\n"
        .to_owned()
}

/// Bloque de backend estático de pago apuntando al mock de OR (el chat cae en
/// el mismo handler del mock, que responde 200 por defecto).
fn static_paid_backend() -> String {
    "      - base_url: \"{or_base}\"\n        model: \"paid/model\"\n".to_owned()
}

// ---------------------------------------------------------------------------
// Criterios de elegibilidad globales
// ---------------------------------------------------------------------------

/// Scenario: min_context por defecto 128k — un free CI con contexto 8192 no se
/// selecciona aunque sea el único candidato del catálogo.
#[tokio::test]
async fn default_min_context_excludes_small_free_models() {
    let _guard = serial().await;
    let ci_catalog = ci_free_catalog("small-free", 8_192);
    let (ci_base, ci_mock) = spawn_ci(ci_catalog).await;
    let yaml = format!(
        "route:\n  - name: free-gate\n    backend:\n{}",
        ci_backend()
    );
    let gateway = spawn_gateway(&yaml, "http://127.0.0.1:1", Some(&ci_base)).await;

    let response = chat(&gateway, "free-gate").await;

    assert!(
        !response.status().is_success(),
        "sin candidatos que superen min_context la petición no debe atenderse"
    );
    assert_eq!(
        ci_mock.count("small-free"),
        0,
        "el modelo con contexto 8192 < 128000 no debe recibir ningún intento"
    );
}

/// Scenario: contexto 1M configurable en la ruta — con `min_context: 1000000`
/// un free de 200000 queda fuera.
#[tokio::test]
async fn configured_min_context_excludes_models_below_it() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/aa:free", 200_000, &[])).await;
    let yaml = format!(
        "free_gate:\n  eligibility:\n    min_context: 1000000\nroute:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    let response = chat(&gateway, "free-gate").await;

    assert!(
        !response.status().is_success(),
        "con min_context 1M el free de 200000 no debe atender la petición"
    );
    assert_eq!(
        or_mock.count("dyn/aa:free"),
        0,
        "el free de 200000 < 1000000 no debe recibir ningún intento"
    );
}

/// Scenario: modelos inestables — con `exclude_unstable: true`,
/// `dyn/tinsel-alpha:free` se excluye.
#[tokio::test]
async fn exclude_unstable_drops_alpha_models() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/tinsel-alpha:free", 200_000, &[])).await;
    let yaml = format!(
        "free_gate:\n  eligibility:\n    exclude_unstable: true\nroute:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    let response = chat(&gateway, "free-gate").await;

    assert!(
        !response.status().is_success(),
        "con exclude_unstable el id inestable no debe atender la petición"
    );
    assert_eq!(
        or_mock.count("dyn/tinsel-alpha:free"),
        0,
        "el modelo inestable no debe recibir ningún intento"
    );
}

/// Scenario: sin `exclude_unstable` (default false) el mismo id inestable es
/// elegible (guarda de regresión del default).
#[tokio::test]
async fn unstable_ids_stay_eligible_by_default() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/tinsel-alpha:free", 200_000, &[])).await;
    let yaml = format!(
        "route:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        or_mock.count("dyn/tinsel-alpha:free"),
        1,
        "con exclude_unstable: false el inestable se selecciona"
    );
}

/// Scenario: petición mayor que el contexto del modelo — con una estimación de
/// ~150k tokens, un candidato de 100000 tokens de contexto se excluye aunque
/// supere el `min_context` configurado (1000).
#[tokio::test]
async fn request_estimate_excludes_undersized_models() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/small:free", 100_000, &[])).await;
    let yaml = format!(
        "free_gate:\n  eligibility:\n    min_context: 1000\nroute:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    // ~600000 chars / 4 ≈ 150000 tokens estimados > 100000 de contexto.
    let big = chat_with_long_message(&gateway, 600_000).await;
    assert!(
        !big.status().is_success(),
        "la petición estimada en 150k tokens no debe atenderla un modelo de 100k"
    );
    assert_eq!(
        or_mock.count("dyn/small:free"),
        0,
        "el candidato pequeño no debe recibir intentos para la petición grande"
    );

    // Control: con una petición pequeña el mismo modelo sirve.
    let small = chat(&gateway, "free-gate").await;
    assert_eq!(small.status(), StatusCode::OK);
    assert_eq!(
        or_mock.count("dyn/small:free"),
        1,
        "con una petición pequeña el modelo sí es elegible"
    );
}

/// Scenario: preferir caché implícita — a igual contexto y salud, el modelo que
/// declara `implicit_caching` se prefiere aunque su id ordene después.
#[tokio::test]
async fn implicit_caching_wins_among_equal_free_models() {
    let _guard = serial().await;
    let (or_base, _or_mock) = spawn_or(or_free_caching_catalog()).await;
    let yaml = format!(
        "route:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("dyn/b-cache:free"),
        "el modelo con implicit_caching debe preferirse: {served}"
    );
}

// ---------------------------------------------------------------------------
// Prioridad explícita de proveedores free
// ---------------------------------------------------------------------------

/// Scenario: orden por prioridad — `free_priority: [openrouter,
/// cheaperinference]` consume el free de OpenRouter antes que el de CI, aunque
/// CI vaya primero en la config de la ruta.
#[tokio::test]
async fn free_priority_consumes_openrouter_before_ci() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/aa:free", 200_000, &[])).await;
    let (ci_base, ci_mock) = spawn_ci(ci_free_catalog("beam-contributor", 128_000)).await;
    // CI primero en la ruta (canónico propio), OR free detrás.
    let yaml = format!(
        "free_gate:\n  free_priority:\n    - \"openrouter\"\n    - \"cheaperinference\"\nroute:\n  - name: free-gate\n    backend:\n{}{}",
        ci_backend(),
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, Some(&ci_base)).await;

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("dyn/aa:free"),
        "el free de openrouter (primero en free_priority) debe consumirse antes: {served}"
    );
    assert_eq!(
        or_mock.count("dyn/aa:free"),
        1,
        "openrouter free recibe el primer intento"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        0,
        "el free de CI debe quedar sin consumir mientras quede free en OR"
    );
}

/// Scenario: orden por prioridad dentro del mismo canónico — dos free
/// equivalentes (`deepseek-v3.1` por CI y `deepseek/deepseek-v3.1:free` por OR)
/// comparten grupo canónico; `free_priority` decide cuál se consume.
#[tokio::test]
async fn free_priority_decides_within_same_canonical_group() {
    let _guard = serial().await;
    let (or_base, or_mock) =
        spawn_or(or_free_catalog("deepseek/deepseek-v3.1:free", 200_000, &[])).await;
    let (ci_base, ci_mock) = spawn_ci(ci_free_catalog("deepseek-v3.1", 128_000)).await;
    let yaml = format!(
        "free_gate:\n  free_priority:\n    - \"openrouter\"\n    - \"cheaperinference\"\nroute:\n  - name: free-gate\n    backend:\n{}{}",
        ci_backend(),
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, Some(&ci_base)).await;

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(response.status(), StatusCode::OK);
    let served = backend_header(&response);
    assert!(
        served.contains("deepseek/deepseek-v3.1:free"),
        "el free de openrouter debe preferirse en el grupo compartido: {served}"
    );
    assert_eq!(
        or_mock.count("deepseek/deepseek-v3.1:free"),
        1,
        "openrouter free (primero en free_priority) recibe el intento"
    );
    assert_eq!(
        ci_mock.count("deepseek-v3.1"),
        0,
        "CI free queda de reserva aunque vaya primero en la config"
    );
}

/// Scenario: proveedor no configurado — `free_priority` nombra a
/// cheaperinference pero la ruta no tiene backend CI: se ignora sin error y
/// sirve el free de OR.
#[tokio::test]
async fn free_priority_ignores_provider_without_backend() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/aa:free", 200_000, &[])).await;
    let yaml = format!(
        "free_gate:\n  free_priority:\n    - \"cheaperinference\"\n    - \"openrouter\"\nroute:\n  - name: free-gate\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "el proveedor ausente de la ruta no debe romper la selección"
    );
    assert_eq!(
        or_mock.count("dyn/aa:free"),
        1,
        "el free de OR atiende al no haber CI"
    );
}

// ---------------------------------------------------------------------------
// Gate de cuota por proveedor y salto a pago
// ---------------------------------------------------------------------------

/// Scenario: agotamiento del primer proveedor — el free de OpenRouter responde
/// `429` diario; la petición salta al free de CheaperInference y el pago ni se
/// intenta.
#[tokio::test]
async fn exhausted_openrouter_free_jumps_to_ci_free() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/aa:free", 200_000, &[])).await;
    let (ci_base, ci_mock) = spawn_ci(ci_free_catalog("beam-contributor", 128_000)).await;
    // OR free primero, pago estático de reserva y CI free al final: el salto
    // correcto pasa por encima del pago.
    let yaml = format!(
        "free_gate:\n  free_priority:\n    - \"openrouter\"\n    - \"cheaperinference\"\nroute:\n  - name: free-gate\n    backend:\n{}{}{}",
        or_free_backend(),
        static_paid_backend(),
        ci_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, Some(&ci_base)).await;
    or_mock.set("dyn/aa:free", OrChat::daily_quota());

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "el free de CI debe atender tras el 429 diario de OR"
    );
    let served = backend_header(&response);
    assert!(
        served.contains(&format!("{ci_base}/v1#beam-contributor")),
        "el salto debe ir al siguiente proveedor free, no al pago: {served}"
    );
    assert_eq!(
        or_mock.count("dyn/aa:free"),
        1,
        "OR free se intenta una vez (el 429 abre su gate)"
    );
    assert_eq!(
        ci_mock.count("beam-contributor"),
        1,
        "CI free recibe el intento de failover"
    );
}

/// Scenario: proveedor sin endpoint de cuota — el free de CI atiende
/// peticiones sucesivas sin gate (su mock ni siquiera expone `/v1/key`).
#[tokio::test]
async fn ci_free_without_quota_endpoint_never_gates() {
    let _guard = serial().await;
    let (ci_base, ci_mock) = spawn_ci(ci_free_catalog("beam-contributor", 128_000)).await;
    let yaml = format!(
        "route:\n  - name: free-gate\n    backend:\n{}",
        ci_backend()
    );
    let gateway = spawn_gateway(&yaml, "http://127.0.0.1:1", Some(&ci_base)).await;

    for _ in 0..2 {
        let response = chat(&gateway, "free-gate").await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "sin endpoint de cuota el free de CI no se agota"
        );
    }
    assert_eq!(
        ci_mock.count("beam-contributor"),
        2,
        "CI free atiende todas las peticiones"
    );
}

/// Scenario: salto a pago solo con todo el free agotado — con OR free en 429
/// diario y sin CI en la ruta, el pago estático atiende (guarda de regresión
/// del comportamiento actual).
#[tokio::test]
async fn paid_serves_after_all_free_exhausted() {
    let _guard = serial().await;
    let (or_base, or_mock) = spawn_or(or_free_catalog("dyn/aa:free", 200_000, &[])).await;
    let yaml = format!(
        "route:\n  - name: free-gate\n    backend:\n{}{}",
        or_free_backend(),
        static_paid_backend()
    );
    let gateway = spawn_gateway(&yaml, &or_base, None).await;
    or_mock.set("dyn/aa:free", OrChat::daily_quota());

    let response = chat(&gateway, "free-gate").await;

    assert_eq!(
        response.status(),
        StatusCode::OK,
        "agotado el único free, el pago atiende"
    );
    assert!(
        backend_header(&response).contains("paid/model"),
        "el pago es el último recurso: {}",
        backend_header(&response)
    );
}

// ---------------------------------------------------------------------------
// Blacklist persistente (change `add-dynamic-free-gate`)
// ---------------------------------------------------------------------------

/// POST exigiendo llamada a herramienta (`tools` + `tool_choice: required`).
async fn chat_requiring_tool(gateway: &str, model: &str) -> reqwest::Response {
    chat_with_body(
        gateway,
        json!({
            "model": model,
            "messages": [{"role": "user", "content": "¿qué hora es?"}],
            "tools": [{"type": "function", "function": {
                "name": "hora", "description": "hora actual",
                "parameters": {"type": "object", "properties": {}}}}],
            "tool_choice": "required"
        }),
    )
    .await
}

/// Catálogo OpenRouter free con dos modelos que declaran herramientas: el
/// primero (por id) responderá sin `tool_calls` en runtime y el segundo sí.
fn or_free_liar_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/aa-mentira:free", "name": "A", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0", "completion": "0"}},
        {"id": "dyn/bb-honesto:free", "name": "B", "context_length": 200000,
         "supported_parameters": ["tools", "tool_choice"],
         "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Valor numérico de una línea de serie Prometheus (`nombre{labels} valor`).
fn metric_value(line: &str) -> u64 {
    line.rsplit(' ')
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0)
}

/// Espera (sondeando hasta 3 s) a que la serie cuyo nombre empieza por `name`
/// y contiene `contains` alcance `min`.
///
/// Las series de blacklist son globales al proceso: el registro es compartido
/// y los arranques de otras instancias reescriben el gauge a 0, así que basta
/// con UNA muestra que alcance `min` (*latch*). Los contadores son acumulativos
/// y crecen, de modo que `min` es un `>=` sobre todo el proceso de tests.
async fn wait_metric_min(gateway: &str, name: &str, contains: &str, min: u64) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let text = get_metrics(gateway).await;
        if let Some(line) = text
            .lines()
            .find(|line| line.starts_with(name) && line.contains(contains))
            && metric_value(line) >= min
        {
            return line.to_owned();
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("la serie {name} no alcanzó {min} en 3s:\n{text}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Scenario «marca por capacidad incumplida»: con `tool_choice: required`, el
/// free que responde `200` sin `tool_calls` entra en la blacklist persistente
/// (gauge, contador de exclusiones y fichero en tempdir) y deja de consultarse;
/// el honesto atiende.
#[tokio::test]
async fn no_tool_call_marks_persistent_blacklist_and_stops_retries() {
    let _guard = serial().await;
    let temp = tempfile::TempDir::new().expect("tempdir");
    let blacklist = temp.path().join(BLACKLIST_FILE);
    let (or_base, or_mock) = spawn_or(or_free_liar_catalog()).await;
    or_mock.set("dyn/aa-mentira:free", OrChat::ok());
    or_mock.set("dyn/bb-honesto:free", OrChat::with_tool_calls());
    let yaml = format!(
        "route:\n  - name: free-gate-marca\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway_with_blacklist(&yaml, &or_base, None, blacklist.clone()).await;

    let response = chat_requiring_tool(&gateway, "free-gate-marca").await;
    assert_eq!(response.status(), StatusCode::OK, "el honesto atiende");
    assert!(
        backend_header(&response).contains("dyn/bb-honesto:free"),
        "el mentiroso no puede atender con tool_choice required: {}",
        backend_header(&response)
    );
    assert_eq!(
        or_mock.count("dyn/aa-mentira:free"),
        1,
        "se intentó el mentiroso exactamente una vez"
    );
    assert_eq!(
        or_mock.count("dyn/bb-honesto:free"),
        1,
        "el honesto atendió"
    );

    // Segunda petición (sin tools): el marcado ni se consulta.
    let response = chat(&gateway, "free-gate-marca").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        or_mock.count("dyn/aa-mentira:free"),
        1,
        "el modelo en blacklist persistente deja de consultarse"
    );
    assert_eq!(or_mock.count("dyn/bb-honesto:free"), 2);

    // Métricas del change: gauge de tamaño y exclusiones razonadas.
    wait_metric_min(&gateway, "llm_gateway_persistent_blacklist", "", 1).await;
    wait_metric_min(
        &gateway,
        "llm_gateway_candidate_exclusions_total",
        r#"reason="persistent_blacklist""#,
        1,
    )
    .await;

    // El fichero del tempdir queda con la entrada razonada.
    let file = std::fs::read_to_string(&blacklist).expect("leer blacklist persistente");
    assert!(
        file.contains(r#""provider":"openrouter""#)
            && file.contains(r#""model":"dyn/aa-mentira:free""#)
            && file.contains(r#""reason":"no_tool_call""#),
        "entrada de la marca en el fichero:\n{file}"
    );
}

/// Catálogo OpenRouter free con un modelo que NO declara herramientas: con
/// `capabilities: [text]` en la config es elegible aunque la petición exija
/// `tool_choice`, y en runtime responderá texto (nunca prometió `tool_calls`).
fn or_free_text_only_catalog() -> Value {
    json!({"data": [
        {"id": "dyn/solo-texto:free", "name": "T", "context_length": 200000,
         "supported_parameters": ["temperature"],
         "pricing": {"prompt": "0", "completion": "0"}}
    ]})
}

/// Scenario «sin declaración no hay marca»: con `capabilities: [text]`, un
/// modelo que nunca declaró `tool_use` recibe una petición con
/// `tool_choice: required`, responde texto y se descarta el intento — pero NO
/// entra en la blacklist persistente. La spec solo marca a quien **declaró**
/// la capacidad y falló en runtime: sin declaración no hay promesa rota.
#[tokio::test]
async fn undeclared_tool_use_is_not_persistently_blacklisted() {
    let _guard = serial().await;
    let temp = tempfile::TempDir::new().expect("tempdir");
    let blacklist = temp.path().join(BLACKLIST_FILE);
    let (or_base, or_mock) = spawn_or(or_free_text_only_catalog()).await;
    or_mock.set("dyn/solo-texto:free", OrChat::ok());
    let yaml = format!(
        "free_gate:\n  eligibility:\n    capabilities: [text]\nroute:\n  - name: free-gate-texto\n    backend:\n{}",
        or_free_backend()
    );
    let gateway = spawn_gateway_with_blacklist(&yaml, &or_base, None, blacklist.clone()).await;

    // Primera petición exigiendo tool_call: el modelo responde texto (2xx sin
    // `tool_calls`) y no queda nadie más: la petición no puede atenderse.
    let response = chat_requiring_tool(&gateway, "free-gate-texto").await;
    assert!(
        !response.status().is_success(),
        "sin tool_calls la petición no puede atenderse"
    );
    assert_eq!(or_mock.count("dyn/solo-texto:free"), 1);

    // Sin marca persistente: una segunda petición con tools vuelve a
    // consultar al modelo y el fichero del tempdir no contiene la entrada.
    let response = chat_requiring_tool(&gateway, "free-gate-texto").await;
    assert!(!response.status().is_success());
    assert_eq!(
        or_mock.count("dyn/solo-texto:free"),
        2,
        "sin declaración de tool_use no hay marca persistente: el modelo se reintenta"
    );
    let file = std::fs::read_to_string(&blacklist).unwrap_or_default();
    assert!(
        !file.contains("dyn/solo-texto:free"),
        "el modelo nunca declaró tool_use y no debe estar en la blacklist:\n{file}"
    );
}

/// Scenario «reinicio»: la entrada marcada por la primera instancia sobrevive
/// al reinicio sobre el mismo tempdir — la segunda instancia excluye el modelo
/// sin consultarlo.
#[tokio::test]
async fn persistent_blacklist_survives_restart() {
    let _guard = serial().await;
    let temp = tempfile::TempDir::new().expect("tempdir");
    let blacklist = temp.path().join(BLACKLIST_FILE);
    let (or_base, or_mock) = spawn_or(or_free_liar_catalog()).await;
    or_mock.set("dyn/aa-mentira:free", OrChat::ok());
    or_mock.set("dyn/bb-honesto:free", OrChat::with_tool_calls());
    let yaml = format!(
        "route:\n  - name: free-gate-reinicio\n    backend:\n{}",
        or_free_backend()
    );

    // Instancia 1: marca por capacidad incumplida.
    let first = spawn_gateway_with_blacklist(&yaml, &or_base, None, blacklist.clone()).await;
    let response = chat_requiring_tool(&first, "free-gate-reinicio").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(or_mock.count("dyn/aa-mentira:free"), 1);
    let file = std::fs::read_to_string(&blacklist).expect("leer blacklist persistente");
    assert!(
        file.contains(r#""model":"dyn/aa-mentira:free""#),
        "la marca quedó en disco:\n{file}"
    );

    // Instancia 2 sobre el mismo fichero: excluye al marcado sin llamarlo.
    let second = spawn_gateway_with_blacklist(&yaml, &or_base, None, blacklist).await;
    let response = chat(&second, "free-gate-reinicio").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        backend_header(&response).contains("dyn/bb-honesto:free"),
        "el honesto atiende tras el reinicio: {}",
        backend_header(&response)
    );
    assert_eq!(
        or_mock.count("dyn/aa-mentira:free"),
        1,
        "la segunda instancia no consulta el modelo cargado de la blacklist"
    );
    assert_eq!(or_mock.count("dyn/bb-honesto:free"), 2);
}

/// Scenario «fichero pre-sembrado»: una entrada cargada del disco excluye al
/// modelo de CI desde el arranque, sin consultarlo, y contabiliza la exclusión.
#[tokio::test]
async fn preseeded_blacklist_excludes_ci_model() {
    let _guard = serial().await;
    let temp = tempfile::TempDir::new().expect("tempdir");
    let blacklist = temp.path().join(BLACKLIST_FILE);
    let seeded = vec![Entry {
        provider: "cheaperinference".to_owned(),
        model: "dyn/ci-mentiroso".to_owned(),
        reason: "no_tool_call".to_owned(),
        marked_at_ms: 1_700_000_000_000,
    }];
    std::fs::write(
        &blacklist,
        serde_json::to_vec(&seeded).expect("serializar semilla"),
    )
    .expect("sembrar fichero de blacklist");

    let (ci_base, ci_mock) = spawn_ci(ci_free_catalog("dyn/ci-mentiroso", 200_000)).await;
    let (or_base, _or_mock) = spawn_or(or_free_catalog("dyn/or-libre:free", 200_000, &[])).await;
    let yaml = format!(
        "route:\n  - name: free-gate-semilla\n    backend:\n{}{}",
        or_free_backend(),
        ci_backend()
    );
    let gateway = spawn_gateway_with_blacklist(&yaml, &or_base, Some(&ci_base), blacklist).await;

    let response = chat(&gateway, "free-gate-semilla").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        ci_mock.count("dyn/ci-mentiroso"),
        0,
        "el modelo sembrado en la blacklist no se consulta"
    );
    // La carga inicial ya publica el gauge con el tamaño cargado.
    wait_metric_min(&gateway, "llm_gateway_persistent_blacklist", "", 1).await;
    wait_metric_min(
        &gateway,
        "llm_gateway_candidate_exclusions_total",
        r#"reason="persistent_blacklist""#,
        1,
    )
    .await;
}

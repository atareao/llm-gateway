//! Tests de integración del tope configurable del cuerpo de la petición
//! (`limits.max_request_bytes`).
//!
//! Sigue el patrón de `tests/secrets.rs`: un mock axum que hace de backend
//! OpenAI-compatible y un gateway real levantado en un puerto efímero.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Límite usado por los tests con bloque `limits`.
const LIMIT_BYTES: usize = 1_048_576;

/// Contador compartido de peticiones que llegan al mock.
#[derive(Clone)]
struct BackendState {
    hits: Arc<AtomicUsize>,
}

/// Mock no-stream que cuenta peticiones y devuelve (echo) el JSON recibido.
async fn spawn_echo_backend(hits: Arc<AtomicUsize>) -> String {
    async fn echo(State(state): State<BackendState>, body: Bytes) -> Response {
        state.hits.fetch_add(1, Ordering::SeqCst);
        let value: Value = serde_json::from_slice(&body).expect("mock: cuerpo JSON");
        axum::Json(value).into_response()
    }

    // El mock debe aceptar cuerpos grandes: el límite por defecto de axum
    // (2 MiB) recortaría casos como el del default de 32 MiB.
    let app = Router::new()
        .route("/v1/chat/completions", post(echo))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(BackendState { hits });
    spawn(app).await
}

/// Levanta `app` en un puerto efímero y devuelve su base URL.
async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    format!("http://{addr}/v1")
}

/// Arranca el gateway; `limits` a `None` omite el bloque y usa el default.
async fn spawn_gateway(backend: &str, limits: Option<usize>) -> String {
    let mut yaml = format!(
        "route:\n  - name: mech-writer\n    backend:\n      - base_url: \"{backend}\"\n        model: \"qwen2.5:7b-instruct\"\n"
    );
    if let Some(max_request_bytes) = limits {
        yaml.push_str(&format!(
            "limits:\n  max_request_bytes: {max_request_bytes}\n"
        ));
    }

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

/// Cuerpo de chat con `padding` bytes de relleno en el `content` del usuario.
fn chat_body_with_padding(padding: usize) -> Vec<u8> {
    json!({
        "model": "mech-writer",
        "messages": [{"role": "user", "content": "x".repeat(padding)}],
    })
    .to_string()
    .into_bytes()
}

/// Cuerpo de chat JSON válido cuyo tamaño serializado es exactamente `target`.
fn chat_body_of_size(target: usize) -> Vec<u8> {
    let skeleton = chat_body_with_padding(0).len();
    let padding = target
        .checked_sub(skeleton)
        .expect("el tamaño objetivo debe superar el esqueleto del JSON");
    let body = chat_body_with_padding(padding);
    assert_eq!(
        body.len(),
        target,
        "el cuerpo debe medir exactamente {target} bytes"
    );
    body
}

/// `POST /v1/chat/completions` con un cuerpo crudo.
async fn post_raw(gateway: &str, body: Vec<u8>) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .expect("request al gateway")
}

/// Scenario: cuerpo por encima del límite → `413 payload_too_large`, sin tocar
/// el backend.
#[tokio::test]
async fn body_above_limit_returns_413_and_never_reaches_backend() {
    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, Some(LIMIT_BYTES)).await;

    let response = post_raw(&gateway, chat_body_of_size(2_097_152)).await;
    assert_eq!(response.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);

    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["code"], json!("payload_too_large"));
    assert_eq!(body["error"]["type"], json!("invalid_request_error"));

    let message = body["error"]["message"]
        .as_str()
        .expect("el mensaje de error debe ser una cadena");
    assert!(
        message.contains("1048576"),
        "el mensaje debe incluir el límite configurado: {message}"
    );
    assert!(
        message.contains("limits.max_request_bytes"),
        "el mensaje debe nombrar la clave de configuración: {message}"
    );

    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "una petición rechazada por tamaño no debe llegar al backend"
    );
}

/// Scenario: cuerpo por debajo del límite → flujo normal y el backend recibe
/// exactamente una petición.
#[tokio::test]
async fn body_below_limit_is_forwarded_to_backend() {
    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, Some(LIMIT_BYTES)).await;

    let response = post_raw(&gateway, chat_body_of_size(512 * 1024)).await;
    assert_eq!(response.status(), reqwest::StatusCode::OK);

    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "el backend debe recibir la petición"
    );
}

/// Scenario: JSON inválido y pequeño sigue siendo `400 invalid_request`.
#[tokio::test]
async fn malformed_small_json_still_returns_400_invalid_request() {
    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, Some(LIMIT_BYTES)).await;

    let response = post_raw(
        &gateway,
        br#"{"model": "mech-writer", "messages": ["#.to_vec(),
    )
    .await;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);

    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["code"], json!("invalid_request"));

    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "un cuerpo inválido no debe llegar al backend"
    );
}

/// Scenario: default de 32 MiB → un cuerpo de 4 MiB se procesa con normalidad.
#[tokio::test]
async fn four_mib_body_is_accepted_with_default_limit() {
    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, None).await;

    let response = post_raw(&gateway, chat_body_of_size(4 * 1024 * 1024)).await;
    assert_ne!(
        response.status(),
        reqwest::StatusCode::PAYLOAD_TOO_LARGE,
        "con el default de 32 MiB un cuerpo de 4 MiB no debe rechazarse por tamaño"
    );
    assert_eq!(response.status(), StatusCode::OK);

    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "el backend debe recibir la petición"
    );
}

/// Scenario: borde exacto del límite → `L` bytes se procesan y `L + 1` se
/// rechaza por tamaño.
///
/// El límite se aplica al bufferizar (`http_body_util::Limited`), que admite
/// exactamente `L` bytes y falla en cuanto se intenta leer uno más; por eso el
/// assert puede ser estricto (`== L` ⇒ 200, `== L + 1` ⇒ 413).
#[tokio::test]
async fn exact_limit_bytes_are_accepted_and_one_more_is_rejected() {
    const LIMIT: usize = 4_096;

    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, Some(LIMIT)).await;

    let at_limit = post_raw(&gateway, chat_body_of_size(LIMIT)).await;
    assert_eq!(
        at_limit.status(),
        StatusCode::OK,
        "un cuerpo de exactamente {LIMIT} bytes debe procesarse"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let above_limit = post_raw(&gateway, chat_body_of_size(LIMIT + 1)).await;
    assert_eq!(
        above_limit.status(),
        reqwest::StatusCode::PAYLOAD_TOO_LARGE,
        "un cuerpo de {LIMIT} + 1 bytes debe rechazarse"
    );
    let body: Value = above_limit.json().await.expect("json de error");
    assert_eq!(body["error"]["code"], json!("payload_too_large"));

    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "el rechazo por tamaño no debe llegar al backend"
    );
}

/// Scenario: endpoints sin cuerpo → el límite (aquí 1 KiB) no les afecta.
#[tokio::test]
async fn endpoints_without_body_are_not_limited() {
    let hits = Arc::new(AtomicUsize::new(0));
    let backend = spawn_echo_backend(Arc::clone(&hits)).await;
    let gateway = spawn_gateway(&backend, Some(1_024)).await;

    let client = reqwest::Client::new();
    for path in ["/v1/models", "/healthz", "/metrics"] {
        let response = client
            .get(format!("{gateway}{path}"))
            .send()
            .await
            .expect("request al gateway");
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "GET {path} debe responder 200 con el límite activo"
        );
    }

    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "los endpoints sin cuerpo no deben tocar ningún backend"
    );
}

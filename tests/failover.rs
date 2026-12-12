//! Tests de integración del failover antes del primer token.
//!
//! Cada ruta tiene un primario y un fallback; se simulan backends caídos con
//! puertos sin nadie escuchando o mocks que devuelven `429`/`500`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::proxy::{AppState, backend_id, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

mod common;

/// Comportamiento de un modelo en el mock de chat dinámico.
#[derive(Clone, Debug)]
struct DynamicChatBehaviour {
    status: StatusCode,
    /// Si `Some`, el handler nunca responde (cuelga hasta timeout del gateway).
    hang: bool,
}

/// Estado del mock de backend dinámico (estilo OpenRouter): catálogo + comportamiento y contadores por modelo.
struct DynamicBackendMock {
    catalog: Value,
    behaviours: Mutex<HashMap<String, DynamicChatBehaviour>>,
    counts: Mutex<HashMap<String, usize>>,
    default: DynamicChatBehaviour,
}

impl DynamicBackendMock {
    fn new(catalog: Value) -> Self {
        Self {
            catalog,
            behaviours: Mutex::new(HashMap::new()),
            counts: Mutex::new(HashMap::new()),
            default: DynamicChatBehaviour {
                status: StatusCode::OK,
                hang: false,
            },
        }
    }

    /// Configura un modelo para que cuelgue (FirstByteTimeout).
    fn set_hang(&self, model: &str) {
        self.behaviours.lock().expect("lock behaviours").insert(
            model.to_owned(),
            DynamicChatBehaviour {
                status: StatusCode::OK,
                hang: true,
            },
        );
    }

    /// Devuelve el contador de peticiones a `/v1/chat/completions` para un modelo.
    fn count(&self, model: &str) -> usize {
        *self
            .counts
            .lock()
            .expect("lock counts")
            .get(model)
            .unwrap_or(&0)
    }

    fn behaviour(&self, model: &str) -> DynamicChatBehaviour {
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

/// Handler para `GET /v1/models` del mock dinámico.
async fn dynamic_models_handler(State(mock): State<Arc<DynamicBackendMock>>) -> Response {
    axum::Json(mock.catalog.clone()).into_response()
}

/// Handler para `POST /v1/chat/completions` del mock dinámico.
/// Si `hang == true`, nunca responde (simula FirstByteTimeout).
async fn dynamic_chat_handler(
    State(mock): State<Arc<DynamicBackendMock>>,
    body: Bytes,
) -> Response {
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

    if behaviour.hang {
        // Nunca responde: el gateway aplicará su timeout (FirstByteTimeout).
        std::future::pending::<()>().await;
        unreachable!()
    }

    (behaviour.status, axum::Json(json!({"model": model}))).into_response()
}

/// Levanta un mock de backend dinámico (OpenRouter-style) que sirve `GET /v1/models`
/// y `POST /v1/chat/completions` en el mismo host. Devuelve su `base_url` (incluye `/v1`).
async fn spawn_dynamic_backend(catalog: Value) -> (String, Arc<DynamicBackendMock>) {
    let mock = Arc::new(DynamicBackendMock::new(catalog));
    let app = Router::new()
        .route("/v1/models", get(dynamic_models_handler))
        .route("/v1/chat/completions", post(dynamic_chat_handler))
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

/// Levanta un mock de backend dinámico que sirve `GET /v1/models` normalmente
/// pero en `POST /v1/chat/completions` **cierra la conexión TCP sin responder**,
/// provocando un error de transporte (`SendError::Transport`) en reqwest.
///
/// Esto simula un servidor que acepta la conexión pero la cierra abruptamente
/// antes de enviar cualquier respuesta HTTP. Usa un listener TCP crudo para
/// tener control total sobre el cierre de la conexión.
async fn spawn_dynamic_backend_with_transport_error(
    catalog: Value,
) -> (String, Arc<DynamicBackendMock>) {
    let mock = Arc::new(DynamicBackendMock::new(catalog));
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");

    // Clonamos el mock para el task spawned, el original se devuelve.
    let mock_for_task = Arc::clone(&mock);

    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((mut stream, _)) => {
                    let mock = Arc::clone(&mock_for_task);
                    tokio::spawn(async move {
                        use tokio::io::{AsyncReadExt, AsyncWriteExt};
                        let mut buf = [0u8; 4096];
                        let n = match stream.read(&mut buf).await {
                            Ok(n) if n > 0 => n,
                            _ => return,
                        };
                        let request = String::from_utf8_lossy(&buf[..n]);

                        // Parseamos la primera línea.
                        let first_line = request.lines().next().unwrap_or("");
                        let is_models = first_line.starts_with("GET /v1/models");
                        let is_chat = first_line.starts_with("POST /v1/chat/completions");

                        if is_models {
                            // Respondemos 200 con el catálogo.
                            let catalog_json =
                                serde_json::to_vec(&mock.catalog).expect("catalog json");
                            let response = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
                                catalog_json.len()
                            );
                            let _ = stream.write_all(response.as_bytes()).await;
                            let _ = stream.write_all(&catalog_json).await;
                            let _ = stream.shutdown().await;
                        } else if is_chat {
                            // Extraemos el modelo del body para contar.
                            if let Some(body_start) = request.find("\r\n\r\n") {
                                let body = &request[body_start + 4..];
                                if let Ok(value) = serde_json::from_str::<Value>(body.trim())
                                    && let Some(model) = value.get("model").and_then(Value::as_str)
                                {
                                    *mock
                                        .counts
                                        .lock()
                                        .expect("lock counts")
                                        .entry(model.to_owned())
                                        .or_insert(0) += 1;
                                }
                            }
                            // Cerramos SIN respuesta → transport error.
                            let _ = stream.shutdown().await;
                        } else {
                            // 404 para lo demás.
                            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
                            let _ = stream.write_all(response.as_bytes()).await;
                            let _ = stream.shutdown().await;
                        }
                    });
                }
                Err(_) => tokio::task::yield_now().await,
            }
        }
    });

    (format!("http://{addr}/v1"), mock)
}

/// Mock estático que cuelga (FirstByteTimeout) y cuenta peticiones.
async fn spawn_counting_hang_backend() -> (String, Arc<AtomicUsize>) {
    let counter = Arc::new(AtomicUsize::new(0));

    async fn hang_handler(State(counter): State<Arc<AtomicUsize>>) -> Response {
        counter.fetch_add(1, Ordering::SeqCst);
        std::future::pending::<()>().await;
        unreachable!()
    }

    let app = Router::new()
        .route("/v1/chat/completions", post(hang_handler))
        .with_state(Arc::clone(&counter));

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    (format!("http://{addr}/v1"), counter)
}

/// Catálogo con un modelo free elegible (con tool-calling, pricing 0).
fn dynamic_hang_catalog() -> Value {
    json!({"data": [{
        "id": "free/hang-model:free",
        "name": "Hang Model",
        "context_length": 200000,
        "supported_parameters": ["tools", "tool_choice"],
        "pricing": {"prompt": "0", "completion": "0"}
    }]})
}

/// Mock que devuelve (echo) el JSON recibido.
async fn spawn_echo_backend() -> String {
    async fn echo(body: Bytes) -> Response {
        let value: Value = serde_json::from_slice(&body).expect("mock: cuerpo JSON");
        axum::Json(value).into_response()
    }
    let app = Router::new().route("/v1/chat/completions", post(echo));
    common::spawn(app).await
}

/// Mock que cuenta peticiones y responde `200`.
async fn spawn_counting_backend() -> (String, Arc<AtomicUsize>) {
    async fn reply(State(counter): State<Arc<AtomicUsize>>) -> Response {
        counter.fetch_add(1, Ordering::SeqCst);
        axum::Json(json!({"ok": true})).into_response()
    }
    let counter = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/v1/chat/completions", post(reply))
        .with_state(Arc::clone(&counter));
    (common::spawn(app).await, counter)
}

/// Mock que acepta la conexión pero **nunca responde** (se queda colgado hasta
/// que el gateway aplica su timeout).
async fn spawn_hang_backend() -> String {
    async fn hang() -> Response {
        std::future::pending::<()>().await;
        unreachable!()
    }
    let app = Router::new().route("/v1/chat/completions", post(hang));
    common::spawn(app).await
}

/// Mock que responde `200` con cabeceras `application/json` pero un cuerpo que
/// **nunca** produce datos: el cliente recibe las cabeceras y se queda esperando
/// el cuerpo indefinidamente (hasta que actúe el timeout).
async fn spawn_hang_body_backend() -> String {
    async fn hang_body() -> Response {
        let stream = futures_util::stream::pending::<Result<Bytes, std::io::Error>>();
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from_stream(stream))
            .expect("respuesta")
    }
    let app = Router::new().route("/v1/chat/completions", post(hang_body));
    common::spawn(app).await
}

/// Mock que responde siempre con un `status` y cuerpo fijos.
async fn spawn_status_backend(status: StatusCode, body: Value) -> String {
    async fn reply(State((status, body)): State<(StatusCode, Arc<Value>)>) -> Response {
        (status, axum::Json((*body).clone())).into_response()
    }
    let app = Router::new()
        .route("/v1/chat/completions", post(reply))
        .with_state((status, Arc::new(body)));
    common::spawn(app).await
}

struct Backends {
    primary: String,
    primary_model: String,
    fallback: String,
    fallback_model: String,
}

/// Levanta el gateway con la ruta `mech-writer` = [primario, fallback].
async fn spawn_gateway(b: &Backends) -> String {
    let yaml = format!(
        r#"
route:
  - name: mech-writer
    backend:
      - base_url: "{}"
        model: "{}"
      - base_url: "{}"
        model: "{}"
"#,
        b.primary, b.primary_model, b.fallback, b.fallback_model
    );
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

/// Levanta el gateway con una ruta de un único backend (sin fallback).
async fn spawn_gateway_single(base_url: &str, model: &str) -> String {
    spawn_gateway_from_yaml(&format!(
        r#"
route:
  - name: mech-writer
    backend:
      - base_url: "{base_url}"
        model: "{model}"
"#
    ))
    .await
}

/// Levanta el gateway con primario y fallback, aplicando `timeout_ms` al primario.
async fn spawn_gateway_with_primary_timeout(b: &Backends, timeout_ms: u64) -> String {
    spawn_gateway_from_yaml(&format!(
        r#"
route:
  - name: mech-writer
    backend:
      - base_url: "{}"
        model: "{}"
        timeout_ms: {timeout_ms}
      - base_url: "{}"
        model: "{}"
"#,
        b.primary, b.primary_model, b.fallback, b.fallback_model
    ))
    .await
}

/// Arranca un gateway a partir de un YAML de configuración dado.
async fn spawn_gateway_from_yaml(yaml: &str) -> String {
    let config: GatewayConfig = serde_saphyr::from_str(yaml).expect("config de test válida");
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

fn backend_header(response: &reqwest::Response) -> String {
    response
        .headers()
        .get("x-gateway-backend")
        .expect("cabecera x-gateway-backend presente")
        .to_str()
        .expect("valor de cabecera ASCII")
        .to_owned()
}

async fn post_chat(gateway: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{gateway}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .expect("request al gateway")
}

/// Scenario: Primario caído → responde el fallback y se identifica en la cabecera.
#[tokio::test]
async fn primary_down_fails_over_to_fallback() {
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary: common::dead_backend().await,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );

    let body: Value = response.json().await.expect("json de respuesta");
    assert_eq!(body["model"], json!("qwen/qwen3-8b"));
}

/// Scenario: Primario OK → NO se usa el fallback.
#[tokio::test]
async fn primary_ok_does_not_touch_fallback() {
    let primary = spawn_echo_backend().await;
    let (fallback, counter) = spawn_counting_backend().await;
    let b = Backends {
        primary: primary.clone(),
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{primary}#qwen2.5:7b-instruct")
    );
    assert_eq!(
        counter.load(Ordering::SeqCst),
        0,
        "el fallback no debe recibir peticiones si el primario responde"
    );
}

/// Scenario: Todos los backends caídos → `502` estilo OpenAI.
#[tokio::test]
async fn all_backends_down_returns_502() {
    let b = Backends {
        primary: common::dead_backend().await,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: common::dead_backend().await,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);

    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["type"], json!("api_error"));
}

/// Scenario: `429` del primario → sí hay failover.
#[tokio::test]
async fn primary_429_fails_over() {
    let primary =
        spawn_status_backend(StatusCode::TOO_MANY_REQUESTS, json!({"error": "slow down"})).await;
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
}

/// Scenario: `500` del primario → sí hay failover.
#[tokio::test]
async fn primary_500_fails_over() {
    let primary =
        spawn_status_backend(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": "boom"})).await;
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
}

/// Scenario: `400` del primario → NO hay failover, se devuelve tal cual.
#[tokio::test]
async fn primary_400_does_not_fail_over() {
    let error_body = json!({
        "error": {
            "message": "bad request",
            "type": "invalid_request_error",
            "code": "bad_request"
        }
    });
    let primary = spawn_status_backend(StatusCode::BAD_REQUEST, error_body.clone()).await;
    let (fallback, counter) = spawn_counting_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await;

    assert_eq!(response.status(), reqwest::StatusCode::BAD_REQUEST);
    let body: Value = response.json().await.expect("json de respuesta");
    assert_eq!(body, error_body);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        0,
        "un 400 no debe provocar failover"
    );
}

/// Scenario: en no-stream, el primario acepta la conexión pero nunca responde.
/// Sin `timeout_ms`, se aplica el timeout total por defecto (120 s); el reloj se
/// virtualiza con `start_paused` y `advance` para no esperar tiempo real. Al
/// vencer, hay failover y responde el fallback.
#[tokio::test(start_paused = true)]
async fn no_stream_hanging_primary_applies_default_timeout_and_fails_over() {
    let primary = spawn_hang_backend().await;
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let handle = tokio::spawn(async move {
        post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await
    });
    tokio::time::advance(Duration::from_secs(121)).await;
    let response = handle.await.expect("join del request");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
}

/// Scenario: en no-stream, ruta con un único backend sin `timeout_ms` que nunca
/// responde → el timeout por defecto se aplica y se devuelve `502` (no cuelga).
#[tokio::test(start_paused = true)]
async fn no_stream_single_hanging_backend_applies_default_timeout_and_502() {
    let gateway = spawn_gateway_single(&spawn_hang_backend().await, "qwen2.5:7b-instruct").await;

    let handle = tokio::spawn(async move {
        post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await
    });
    tokio::time::advance(Duration::from_secs(121)).await;
    let response = handle.await.expect("join del request");

    assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);
    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["type"], json!("api_error"));
}

/// Scenario: en no-stream, el primario entrega cabeceras pero nunca el cuerpo,
/// y no define `timeout_ms`. El timeout total por defecto (120 s) se aplica al
/// ciclo completo de la petición, dispara el failover y responde el fallback.
#[tokio::test(start_paused = true)]
async fn no_stream_hanging_body_applies_default_timeout_and_fails_over() {
    let primary = spawn_hang_body_backend().await;
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let handle = tokio::spawn(async move {
        post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await
    });
    tokio::time::advance(Duration::from_secs(121)).await;
    let response = handle.await.expect("join del request");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
}

/// Scenario: en no-stream con `timeout_ms` explícito corto, se respeta ese valor
/// en vez del default de 120 s (el primario colgado da paso al fallback).
#[tokio::test(start_paused = true)]
async fn no_stream_explicit_short_timeout_is_respected() {
    let primary = spawn_hang_backend().await;
    let fallback = spawn_echo_backend().await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway_with_primary_timeout(&b, 300).await;

    let handle = tokio::spawn(async move {
        post_chat(&gateway, json!({"model": "mech-writer", "messages": []})).await
    });
    // Muy por debajo del default (120 s): si se usara el default, no habría
    // respuesta con este avance.
    tokio::time::advance(Duration::from_millis(400)).await;
    let response = handle.await.expect("join del request");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
}

/// Comprobación de que el identificador de backend es el documentado.
#[test]
fn backend_id_format_is_base_url_hash_model() {
    let backend = llm_gateway_rs::config::Backend {
        kind: llm_gateway_rs::config::BackendKind::Static,
        cost_markup: None,
        base_url: "http://localhost:11434/v1".to_owned(),
        model: Some("qwen2.5:7b-instruct".to_owned()),
        api_key_env: None,
        timeout_ms: None,
        profile: None,
        discovery: None,
        warmup: None,
    };
    assert_eq!(
        backend_id(&backend),
        "http://localhost:11434/v1#qwen2.5:7b-instruct"
    );
}

/// Cuerpo de petición con `tools` no vacío y el `tool_choice` indicado.
fn tool_request(tool_choice: Value) -> Value {
    json!({
        "model": "mech-writer",
        "messages": [{"role": "user", "content": "¿Qué tiempo hace?"}],
        "tools": [{
            "type": "function",
            "function": {"name": "get_weather", "parameters": {"type": "object"}}
        }],
        "tool_choice": tool_choice
    })
}

/// Scenario: `tool_choice: "required"` y el primario responde `200` sin
/// `tool_calls` → se considera intento fallido y responde el fallback.
#[tokio::test]
async fn required_tool_choice_fails_over_when_primary_has_no_tool_calls() {
    let (primary, _primary_hits) = common::spawn_json_backend(common::text_body()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, tool_request(json!("required"))).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 1);

    let body: Value = response.json().await.expect("json de respuesta");
    assert_eq!(
        body["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
        json!("get_weather")
    );
}

/// Scenario: `tool_choice: "auto"` con primario `200` sin `tool_calls` → NO se
/// aplica la condición post-respuesta ni se contacta el fallback.
#[tokio::test]
async fn auto_tool_choice_does_not_fail_over() {
    let primary_body = common::text_body();
    let (primary, _primary_hits) = common::spawn_json_backend(primary_body.clone()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary: primary.clone(),
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, tool_request(json!("auto"))).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{primary}#qwen2.5:7b-instruct")
    );
    assert_eq!(
        fallback_hits.load(Ordering::SeqCst),
        0,
        "con tool_choice auto no debe contactarse el fallback"
    );
    let body: Value = response.json().await.expect("json de respuesta");
    assert_eq!(body, primary_body);
}

/// Scenario: `tool_choice` ausente → NO se contacta el fallback.
#[tokio::test]
async fn missing_tool_choice_does_not_fail_over() {
    let (primary, _primary_hits) = common::spawn_json_backend(common::text_body()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary: primary.clone(),
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(
        &gateway,
        json!({
            "model": "mech-writer",
            "messages": [],
            "tools": [{"type": "function", "function": {"name": "get_weather"}}]
        }),
    )
    .await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{primary}#qwen2.5:7b-instruct")
    );
    assert_eq!(
        fallback_hits.load(Ordering::SeqCst),
        0,
        "sin tool_choice no debe contactarse el fallback"
    );
}

/// Scenario: `tool_choice` como objeto que nombra una función → failover.
#[tokio::test]
async fn function_tool_choice_fails_over() {
    let (primary, _primary_hits) = common::spawn_json_backend(common::text_body()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback: fallback.clone(),
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(
        &gateway,
        tool_request(json!({"type": "function", "function": {"name": "get_weather"}})),
    )
    .await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{fallback}#qwen/qwen3-8b")
    );
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 1);
}

/// Scenario: todos los backends responden `200` sin `tool_calls` → `502` con
/// código `no_tool_call`.
#[tokio::test]
async fn all_backends_without_tool_calls_return_502_no_tool_call() {
    let (primary, _primary_hits) = common::spawn_json_backend(common::text_body()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::text_body()).await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, tool_request(json!("any"))).await;

    assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);
    assert_eq!(fallback_hits.load(Ordering::SeqCst), 1);

    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body["error"]["type"], json!("api_error"));
    assert_eq!(body["error"]["code"], json!("no_tool_call"));
}

/// Scenario: el primario responde `200` **con** `tool_calls` → no hay failover.
#[tokio::test]
async fn primary_with_tool_calls_does_not_fail_over() {
    let (primary, _primary_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary: primary.clone(),
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, tool_request(json!("required"))).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        backend_header(&response),
        format!("{primary}#qwen2.5:7b-instruct")
    );
    assert_eq!(
        fallback_hits.load(Ordering::SeqCst),
        0,
        "con tool_calls en la respuesta no debe contactarse el fallback"
    );
}

/// Scenario: un `4xx` cuyo cuerpo, aunque "parezca" una completion sin
/// `tool_calls`, NO dispara el failover por tool_choice: se devuelve tal cual.
#[tokio::test]
async fn error_status_without_tool_calls_is_passed_through() {
    let error_body = json!({
        "error": {
            "message": "upstream 4xx",
            "type": "invalid_request_error",
            "code": "bad_request"
        },
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "sin tools"}
        }]
    });
    let primary = spawn_status_backend(StatusCode::BAD_REQUEST, error_body.clone()).await;
    let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
    let b = Backends {
        primary,
        primary_model: "qwen2.5:7b-instruct".to_owned(),
        fallback,
        fallback_model: "qwen/qwen3-8b".to_owned(),
    };
    let gateway = spawn_gateway(&b).await;

    let response = post_chat(&gateway, tool_request(json!("required"))).await;

    assert_eq!(
        response.status(),
        reqwest::StatusCode::BAD_REQUEST,
        "un 4xx no debe convertirse en failover ni en 502 no_tool_call"
    );
    assert_eq!(
        fallback_hits.load(Ordering::SeqCst),
        0,
        "un 4xx no debe contactar el fallback"
    );
    let body: Value = response.json().await.expect("json de error");
    assert_eq!(body, error_body);
}

/// Scenario: la condición post-respuesta solo aplica con `tools` no vacío **y**
/// `tool_choice` exigente; estas variantes NO disparan failover aunque el
/// primario responda sin `tool_calls`.
#[tokio::test]
async fn tool_choice_condition_does_not_apply_to_other_shapes() {
    let cases = [
        // `tools` como lista vacía.
        json!({
            "model": "mech-writer",
            "messages": [],
            "tools": [],
            "tool_choice": "required"
        }),
        // `tools` ausente.
        json!({
            "model": "mech-writer",
            "messages": [],
            "tool_choice": "required"
        }),
        // `tool_choice` objeto sin clave `function`.
        json!({
            "model": "mech-writer",
            "messages": [],
            "tools": [{"type": "function", "function": {"name": "f"}}],
            "tool_choice": {"type": "function"}
        }),
    ];

    for body in cases {
        let (primary, _) = common::spawn_json_backend(common::text_body()).await;
        let (fallback, fallback_hits) = common::spawn_json_backend(common::tool_call_body()).await;
        let b = Backends {
            primary: primary.clone(),
            primary_model: "qwen2.5:7b-instruct".to_owned(),
            fallback,
            fallback_model: "qwen/qwen3-8b".to_owned(),
        };
        let gateway = spawn_gateway(&b).await;

        let response = post_chat(&gateway, body.clone()).await;

        assert_eq!(
            response.status(),
            reqwest::StatusCode::OK,
            "body inesperado: {body}"
        );
        assert_eq!(
            backend_header(&response),
            format!("{primary}#qwen2.5:7b-instruct"),
            "body inesperado: {body}"
        );
        assert_eq!(
            fallback_hits.load(Ordering::SeqCst),
            0,
            "no debe contactarse el fallback para el body: {body}"
        );
    }
}

/// Scenario: el puerto reservado por `dead_backend()` no puede reutilizarlo
/// otro test, o el "primario caído" reviviría y devolvería 404.
#[tokio::test]
async fn dead_backend_port_is_not_reusable() {
    let url = common::dead_backend().await;
    let addr: std::net::SocketAddr = url
        .trim_start_matches("http://")
        .split('/')
        .next()
        .expect("host:puerto")
        .parse()
        .expect("dirección válida");

    assert!(
        TcpListener::bind(addr).await.is_err(),
        "el puerto de dead_backend no debe quedar libre: {addr}"
    );
}

/// Variable de entorno con la API key de prueba para los tests de failover.
const FAILOVER_TEST_KEY: &str = "FAILOVER_TEST_KEY";

/// Fija la API key de prueba una sola vez por proceso.
///
/// `std::env::set_var` no es seguro frente a lecturas concurrentes de entorno y
/// el resto de tests del binario corre en paralelo, así que la escritura se hace
/// aquí una única vez, antes de construir el primer `AppState`.
fn ensure_failover_test_api_key() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        // SAFETY: la escritura es única por proceso y precede a cualquier
        // lector del binario: todo test pasa antes por `ensure_failover_test_api_key()`,
        // así que ningún `getenv` concurrente (`resolve_api_key`) puede
        // solaparse con este `set_var`. La unicidad del `OnceLock` es
        // necesaria, pero la soundness la da ese orden de acceso.
        unsafe { std::env::set_var(FAILOVER_TEST_KEY, "fake-key") };
    });
}

/// Scenario (bug #87): backend dinámico con `FirstByteTimeout` → el modelo
/// debe entrar en blacklist transitoria y no reintentarse en la siguiente petición.
///
/// - Backend dinámico `openrouter_free` con `discovery.blacklist_cooldown_ms`
///   y un modelo `free/hang-model:free` cuyo chat cuelga (FirstByteTimeout).
/// - Fallback estático que responde 200 OK.
/// - 1ª petición: dinámico cuelga → timeout → failover al fallback.
/// - 2ª petición: modelo ya en blacklist → solo fallback (dinámico NO contactado).
///
/// Antes del fix: la 2ª petición vuelve a contactar el dinámico (contador = 2).
/// Tras el fix: contador del chat del dinámico se queda en 1.
#[tokio::test]
async fn dynamic_backend_first_byte_timeout_blacklists_model() {
    // Configura el mock dinámico: catálogo con un modelo free que declara tools.
    let catalog = dynamic_hang_catalog();
    let (dyn_base, dyn_mock) = spawn_dynamic_backend(catalog).await;
    // El modelo cuelga en chat (FirstByteTimeout).
    dyn_mock.set_hang("free/hang-model:free");

    // Fallback estático que responde 200 OK y cuenta peticiones.
    let (fallback_base, fallback_counter) = spawn_counting_backend().await;

    // Config YAML: ruta con dinámico (timeout corto) + fallback estático.
    let yaml = format!(
        r#"
route:
  - name: hang-route
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{dyn_base}"
        api_key_env: "{FAILOVER_TEST_KEY}"
        timeout_ms: 300
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 60000
      - base_url: "{fallback_base}"
        model: "fallback/model"
"#
    );

    // Fija la API key falsa para el backend dinámico (patrón OnceLock seguro).
    ensure_failover_test_api_key();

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
    let gateway = format!("http://{addr}");

    // 1ª petición: dinámico cuelga → timeout (300 ms) → failover al fallback.
    let response1 = post_chat(&gateway, json!({"model": "hang-route", "messages": []})).await;
    assert_eq!(
        response1.status(),
        reqwest::StatusCode::OK,
        "1ª petición debe atenderse por fallback"
    );
    assert_eq!(
        backend_header(&response1),
        format!("{fallback_base}#fallback/model"),
        "1ª petición debe ser servida por el fallback"
    );
    // El dinámico debe haber sido contactado exactamente 1 vez.
    assert_eq!(
        dyn_mock.count("free/hang-model:free"),
        1,
        "el dinámico debe recibir exactamente 1 intento en la 1ª petición"
    );
    // Fallback recibe 1 petición.
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        1,
        "el fallback debe recibir 1 petición en la 1ª ronda"
    );

    // 2ª petición: el modelo del dinámico ya debe estar en blacklist transitoria
    // (cooldown 60s >> tiempo entre peticiones), así que NO debe generar candidatos.
    let response2 = post_chat(&gateway, json!({"model": "hang-route", "messages": []})).await;
    assert_eq!(
        response2.status(),
        reqwest::StatusCode::OK,
        "2ª petición debe atenderse"
    );
    assert_eq!(
        backend_header(&response2),
        format!("{fallback_base}#fallback/model"),
        "2ª petición debe ser servida por el fallback (dinámico en blacklist)"
    );
    // CLAVE DEL BUG: el contador del chat del dinámico DEBE seguir en 1.
    // Antes del fix, volvería a contactar el dinámico y el contador sería 2.
    assert_eq!(
        dyn_mock.count("free/hang-model:free"),
        1,
        "BUG #87: el modelo en blacklist no debe reintentarse; contador debe ser 1, no 2"
    );
    // Fallback recibe la 2ª petición (total 2).
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        2,
        "el fallback debe recibir la 2ª petición"
    );
}

/// Scenario: error de transporte (conexión cerrada sin respuesta) marca el
/// modelo dinámico en la blacklist transitoria.
///
/// - Backend dinámico `openrouter_free` con `discovery.blacklist_cooldown_ms`
///   y un modelo cuyo chat cierra la conexión TCP sin responder (error de transporte).
/// - Fallback estático que responde 200 OK.
/// - 1ª petición: dinámico produce error de transporte → failover al fallback.
/// - 2ª petición: modelo ya en blacklist → solo fallback (dinámico NO contactado).
///
/// Esto cubre el caso `SendError::Transport` del spec: cuando el servidor cierra
/// la conexión sin responder (o conexión rechazada), reqwest devuelve un error
/// de transporte y el gateway debe marcar el modelo dinámico.
#[tokio::test]
async fn dynamic_backend_transport_error_blacklists_model() {
    // Mock dinámico que sirve catálogo en GET /v1/models pero cierra el socket
    // en POST /v1/chat/completions sin escribir respuesta (transport error).
    let catalog = dynamic_hang_catalog();
    let (dyn_base, dyn_mock) = spawn_dynamic_backend_with_transport_error(catalog).await;

    // Fallback estático que responde 200 OK y cuenta peticiones.
    let (fallback_base, fallback_counter) = spawn_counting_backend().await;

    // Config YAML: ruta con dinámico (timeout corto) + fallback estático.
    let yaml = format!(
        r#"
route:
  - name: transport-route
    backend:
      - kind: openrouter_free
        profile: code
        base_url: "{dyn_base}"
        api_key_env: "{FAILOVER_TEST_KEY}"
        timeout_ms: 300
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 60000
      - base_url: "{fallback_base}"
        model: "fallback/model"
"#
    );

    ensure_failover_test_api_key();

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
    let gateway = format!("http://{addr}");

    // 1ª petición: dinámico cierra conexión → error de transporte → failover al fallback.
    let response1 = post_chat(
        &gateway,
        json!({"model": "transport-route", "messages": []}),
    )
    .await;
    assert_eq!(
        response1.status(),
        reqwest::StatusCode::OK,
        "1ª petición debe atenderse por fallback"
    );
    assert_eq!(
        backend_header(&response1),
        format!("{fallback_base}#fallback/model"),
        "1ª petición debe ser servida por el fallback"
    );
    // El dinámico debe haber sido contactado exactamente 1 vez.
    assert_eq!(
        dyn_mock.count("free/hang-model:free"),
        1,
        "el dinámico debe recibir exactamente 1 intento en la 1ª petición"
    );
    // Fallback recibe 1 petición.
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        1,
        "el fallback debe recibir 1 petición en la 1ª ronda"
    );

    // 2ª petición: el modelo del dinámico ya debe estar en blacklist transitoria
    // (cooldown 60s >> tiempo entre peticiones), así que NO debe generar candidatos.
    let response2 = post_chat(
        &gateway,
        json!({"model": "transport-route", "messages": []}),
    )
    .await;
    assert_eq!(
        response2.status(),
        reqwest::StatusCode::OK,
        "2ª petición debe atenderse"
    );
    assert_eq!(
        backend_header(&response2),
        format!("{fallback_base}#fallback/model"),
        "2ª petición debe ser servida por el fallback (dinámico en blacklist)"
    );
    // CLAVE: el contador del chat del dinámico DEBE seguir en 1.
    assert_eq!(
        dyn_mock.count("free/hang-model:free"),
        1,
        "el modelo en blacklist no debe reintentarse; contador debe ser 1, no 2"
    );
    // Fallback recibe la 2ª petición (total 2).
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        2,
        "el fallback debe recibir la 2ª petición"
    );
}

/// Scenario: un backend estático NO se marca en la blacklist transitoria ante
/// fallos de transporte o timeout de primer byte.
///
/// - Primario estático que cuelga (FirstByteTimeout).
/// - Fallback estático que responde 200 OK.
/// - 1ª petición: primario cuelga → timeout → failover al fallback.
/// - 2ª petición: el primario estático NO está en blacklist → se vuelve a contactar.
///
/// Los backends estáticos no tienen `dynamic_cooldown`, así que sus fallos no
/// provocan marca en la blacklist transitoria. El contador del primario debe
/// ser 2 tras dos peticiones.
#[tokio::test]
async fn static_backend_failure_does_not_blacklist() {
    // Primario estático que cuelga (FirstByteTimeout) y cuenta peticiones.
    let (primary_base, primary_counter) = spawn_counting_hang_backend().await;
    // Fallback estático que responde 200 OK y cuenta peticiones.
    let (fallback_base, fallback_counter) = spawn_counting_backend().await;

    let yaml = format!(
        r#"
route:
  - name: static-hang-route
    backend:
      - base_url: "{primary_base}"
        model: "static/primary"
        timeout_ms: 300
      - base_url: "{fallback_base}"
        model: "fallback/model"
"#
    );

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
    let gateway = format!("http://{addr}");

    // 1ª petición: primario cuelga → timeout (300 ms) → failover al fallback.
    let response1 = post_chat(
        &gateway,
        json!({"model": "static-hang-route", "messages": []}),
    )
    .await;
    assert_eq!(
        response1.status(),
        reqwest::StatusCode::OK,
        "1ª petición debe atenderse por fallback"
    );
    assert_eq!(
        backend_header(&response1),
        format!("{fallback_base}#fallback/model"),
        "1ª petición debe ser servida por el fallback"
    );
    assert_eq!(
        primary_counter.load(Ordering::SeqCst),
        1,
        "el primario debe recibir 1 intento en la 1ª petición"
    );
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        1,
        "el fallback debe recibir 1 petición en la 1ª ronda"
    );

    // 2ª petición: el primario estático NO debe estar en blacklist (no tiene
    // dynamic_cooldown), así que se vuelve a contactar.
    let response2 = post_chat(
        &gateway,
        json!({"model": "static-hang-route", "messages": []}),
    )
    .await;
    assert_eq!(
        response2.status(),
        reqwest::StatusCode::OK,
        "2ª petición debe atenderse"
    );
    assert_eq!(
        backend_header(&response2),
        format!("{fallback_base}#fallback/model"),
        "2ª petición debe ser servida por el fallback (primario vuelve a fallar)"
    );
    // CLAVE: el contador del primario DEBE ser 2 (se vuelve a contactar).
    assert_eq!(
        primary_counter.load(Ordering::SeqCst),
        2,
        "un backend estático no se blacklistea; contador debe ser 2, no 1"
    );
    // Fallback recibe la 2ª petición (total 2).
    assert_eq!(
        fallback_counter.load(Ordering::SeqCst),
        2,
        "el fallback debe recibir la 2ª petición"
    );
}

//! Tests de integración del watchdog de presupuesto (issue #80).
//!
//! Escenarios de `openspec/changes/add-budget-watchdog`: umbral excedido con
//! `degrade` (HTTP 429 a rutas remotas, locales atendidos) y con `notify`
//! (una notificación de escritorio por cruce, doble inyectado: nunca se
//! ejecuta `notify-send` de verdad).
//!
//! El gasto se genera con un mock de proveedor de pago con precios conocidos
//! (patrón de `tests/request_event.rs`): 1000 in · 2 USD/Mtok + 200 out ·
//! 8 USD/Mtok = 0.0036 USD por petición.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::Router;
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::notify::DesktopNotifier;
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

/// Doble de notificador que registra las notificaciones recibidas.
#[derive(Clone, Default)]
struct FakeNotifier {
    sent: Arc<Mutex<Vec<String>>>,
}

impl DesktopNotifier for FakeNotifier {
    fn notify(&self, _title: &str, body: &str) {
        self.sent
            .lock()
            .expect("lock fake notifier")
            .push(body.to_owned());
    }
}

/// Fija la API key una vez por binario de test (la exigen los intentos).
fn ensure_api_key() {
    static SET: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    SET.get_or_init(|| unsafe {
        std::env::set_var("OPENROUTER_API_KEY", "test-key");
    });
}

/// Mock del proveedor de pago: catálogo en `/models` y chat en
/// `/chat/completions`, con contador de peticiones recibidas.
async fn spawn_paid_mock() -> (String, Arc<AtomicUsize>) {
    let counter = Arc::new(AtomicUsize::new(0));
    let hits = Arc::clone(&counter);
    let app = Router::new()
        .route(
            "/models",
            get(|| async { Json(serde_json::from_str::<Value>(CATALOG_JSON).expect("catálogo")) }),
        )
        .route(
            "/chat/completions",
            post(move || async move {
                hits.fetch_add(1, Ordering::SeqCst);
                Json(serde_json::from_str::<Value>(CHAT_JSON).expect("chat mock"))
            }),
        );
    let base_url = spawn(app).await;
    (base_url, counter)
}

/// Mock local `static`: responde el chat con éxito sin catálogo.
async fn spawn_local_mock() -> String {
    let app = Router::new().route(
        "/chat/completions",
        post(|| async { Json(json!({"choices": [{"message": {"role": "assistant"}}]})) }),
    );
    spawn(app).await
}

async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind efímero");
    let addr = listener.local_addr().expect("addr local");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("serve mock");
    });
    // Sin `/v1`: las rutas del mock cuelgan de la raíz y la `base_url` del
    // backend se pasa tal cual (patrón de `tests/request_event.rs`).
    format!("http://{addr}")
}

/// Levanta el gateway con el YAML dado y el notificador indicado.
async fn spawn_gateway(yaml: &str, notifier: Option<FakeNotifier>) -> String {
    let config: GatewayConfig = serde_saphyr::from_str(yaml).expect("config de test válida");
    let state = AppState::new(config).expect("construir AppState");
    if let Some(notifier) = notifier {
        state.notifier.install(Arc::new(notifier));
    }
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

/// Petición de chat al gateway para la ruta indicada.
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

/// Bloque YAML de un backend dinámico de pago sobre `base_url`.
fn paid_backend(base_url: &str) -> String {
    format!(
        r#"
  - name: code
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{base_url}"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          refresh_interval_ms: 300000
          allow: ["acme/flash-*"]"#
    )
}

/// YAML con rutas y `budget` en modo `on_exceed` (persist desactivado para no
/// tocar el disco).
fn budget_yaml(routes: &str, on_exceed: &str) -> String {
    format!(
        "route:{routes}

budget:
  daily_usd: 0.001
  on_exceed: {on_exceed}
  persist: false
"
    )
}

/// Scenario «umbral excedido con degrade»: la primera petición cruza el
/// umbral al completarse; la siguiente petición remota responde 429 sin
/// llegar a llamar al proveedor.
#[tokio::test]
async fn degrade_returns_429_after_threshold_for_remote_route() {
    ensure_api_key();
    let (mock, hits) = spawn_paid_mock().await;
    let gateway = spawn_gateway(&budget_yaml(&paid_backend(&mock), "degrade"), None).await;

    let first = post_chat(&gateway, "code").await;
    let status = first.status();
    let first_body = first.text().await.unwrap_or_default();
    assert_eq!(
        status,
        reqwest::StatusCode::OK,
        "primera dentro del presupuesto: {first_body}"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "la primera llegó al upstream"
    );

    let second = post_chat(&gateway, "code").await;
    assert_eq!(
        second.status(),
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        "tras cruzar el umbral las remotas se degradan"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "el 429 no debe contactar al proveedor"
    );

    let body: Value = second.json().await.expect("cuerpo JSON del 429");
    assert_eq!(
        body["error"]["code"], "budget_exceeded",
        "código compatible con OpenAI: {body}"
    );
}

/// El tráfico degradado aparece en `/metrics`: el 429 del watchdog se cuenta
/// como `outcome="degraded"` en `llm_gateway_requests_total` (el early-return
/// saltaba `record_request` y el 429 era invisible).
///
/// El meter es global del proceso, así que la ruta usa un nombre único para
/// que sus series no mezclen el tráfico de otros tests del binario.
#[tokio::test]
async fn degraded_request_counts_in_metrics() {
    ensure_api_key();
    let (mock, hits) = spawn_paid_mock().await;
    // Ruta remota con nombre propio (serie aislada del resto de tests).
    let yaml = format!(
        r#"route:
  - name: degrade-metrics
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{mock}"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          refresh_interval_ms: 300000
          allow: ["acme/flash-*"]

budget:
  daily_usd: 0.001
  on_exceed: degrade
  persist: false
"#
    );
    let gateway = spawn_gateway(&yaml, None).await;

    let first = post_chat(&gateway, "degrade-metrics").await;
    assert_eq!(first.status(), reqwest::StatusCode::OK, "cruza el umbral");
    let second = post_chat(&gateway, "degrade-metrics").await;
    assert_eq!(
        second.status(),
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        "la segunda se degrada"
    );

    let metrics = reqwest::get(format!("{gateway}/metrics"))
        .await
        .expect("GET /metrics")
        .text()
        .await
        .expect("cuerpo de /metrics");
    let series = |outcome: &str| {
        metrics
            .lines()
            .find(|line| {
                line.starts_with("llm_gateway_requests_total")
                    && line.contains(r#"route="degrade-metrics""#)
                    && line.contains(r#"streaming="false""#)
                    && line.contains(&format!(r#"outcome="{outcome}""#))
            })
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse::<f64>().ok())
    };
    assert_eq!(
        series("degraded"),
        Some(1.0),
        "el 429 del watchdog se cuenta como 'degraded': {metrics}"
    );
    assert_eq!(
        series("success"),
        Some(1.0),
        "la atendida antes del umbral también: {metrics}"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "el degrade no toca al proveedor"
    );
}

/// Scenario «ruta local tras umbral»: con el umbral superado, la petición
/// que resuelve a backend `static` (inferencia local) se atiende con
/// normalidad.
#[tokio::test]
async fn degrade_keeps_serving_local_route() {
    ensure_api_key();
    let (mock, hits) = spawn_paid_mock().await;
    let local = spawn_local_mock().await;
    let local_backend = format!(
        r#"
  - name: local
    backend:
      - base_url: "{local}"
        model: "qwen2.5:7b-instruct""#
    );
    let yaml = budget_yaml(
        &format!("{}{}", paid_backend(&mock), local_backend),
        "degrade",
    );
    let gateway = spawn_gateway(&yaml, None).await;

    let remote = post_chat(&gateway, "code").await;
    assert_eq!(remote.status(), reqwest::StatusCode::OK, "cruza el umbral");
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let local_response = post_chat(&gateway, "local").await;
    assert_eq!(
        local_response.status(),
        reqwest::StatusCode::OK,
        "la ruta local sigue atendiendo tras el umbral"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "la ruta local no debe tocar el proveedor remoto"
    );
}

/// Scenario «umbral excedido con notify»: una única notificación de
/// escritorio en el cruce; las peticiones siguientes (ya superadas) no
/// notifican de nuevo y el gateway sigue atendiendo.
#[tokio::test]
async fn notify_mode_sends_one_desktop_notification_on_crossing() {
    ensure_api_key();
    let (mock, _hits) = spawn_paid_mock().await;
    let fake = FakeNotifier::default();
    let gateway = spawn_gateway(
        &budget_yaml(&paid_backend(&mock), "notify"),
        Some(fake.clone()),
    )
    .await;

    let first = post_chat(&gateway, "code").await;
    assert_eq!(first.status(), reqwest::StatusCode::OK);

    // El cruce ocurre al completarse la petición; el envío va en background,
    // así que se cede el turno para que las tareas del runtime progrese.
    tokio::task::yield_now().await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let (count, body) = {
        let sent = fake.sent.lock().expect("lock fake notifier");
        (sent.len(), sent.first().cloned().unwrap_or_default())
    };
    assert_eq!(count, 1, "una notificación por cruce");
    assert!(
        body.contains("presupuesto") && body.contains("0.001") && body.contains("0.0036"),
        "la notificación debe informar de gasto y umbral: {body}"
    );

    let second = post_chat(&gateway, "code").await;
    assert_eq!(
        second.status(),
        reqwest::StatusCode::OK,
        "notify no degrada"
    );
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(
        fake.sent.lock().expect("lock fake notifier").len(),
        1,
        "ya superado: la notificación no se repite"
    );
}

/// `NotifierSlot` vacío (sin notificador instalado): el cruce no debe
/// paniquear ni fallar; el WARN del journal se emite igualmente.
#[tokio::test]
async fn notify_crossing_without_notifier_is_harmless() {
    ensure_api_key();
    let (mock, _hits) = spawn_paid_mock().await;
    let gateway = spawn_gateway(&budget_yaml(&paid_backend(&mock), "notify"), None).await;

    let response = post_chat(&gateway, "code").await;
    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "sin D-Bus se sigue sirviendo"
    );
}

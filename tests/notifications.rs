//! Tests de integración de las notificaciones de eventos (issue #80).
//!
//! Escenarios de `openspec/changes/add-budget-watchdog`: el cambio de modelo
//! atendido llega como notificación de escritorio (doble inyectado: nunca se
//! ejecuta `notify-send` de verdad), una petición que fracasa no notifica y
//! los toggles del bloque `notificaciones.eventos` silencian por evento.
//!
//! El cambio de modelo se fuerza con un mock cuyo catálogo `/models` rota por
//! llamada (`acme/one` → `acme/two` → …): el refresco del catálogo
//! (`refresh_interval_ms: 50`) reparte los modelos entre peticiones.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Json;
use axum::Router;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use llm_gateway_rs::config::GatewayConfig;
use llm_gateway_rs::notify::DesktopNotifier;
use llm_gateway_rs::proxy::{AppState, router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Respuesta de chat con `usage` completo (el coste no importa aquí).
const CHAT_JSON: &str = r#"{
    "choices": [{"message": {"role": "assistant", "content": "hola"}, "finish_reason": "stop"}],
    "usage": {"prompt_tokens": 1000, "completion_tokens": 200}
}"#;

/// Catálogos del mock: el mismo modelo con ids distintos, para que el
/// seleccionado cambie entre refrescos.
const CATALOG_ONE: &str = r#"{
    "data": [{
        "id": "acme/one",
        "context_length": 200000,
        "pricing": {"prompt": "0.000002", "completion": "0.000008"},
        "supported_parameters": ["tools", "tool_choice"]
    }]
}"#;

const CATALOG_TWO: &str = r#"{
    "data": [{
        "id": "acme/two",
        "context_length": 200000,
        "pricing": {"prompt": "0.000002", "completion": "0.000008"},
        "supported_parameters": ["tools", "tool_choice"]
    }]
}"#;

const CATALOG_THREE: &str = r#"{
    "data": [{
        "id": "acme/three",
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

/// Mock cuyo catálogo rota por llamada (`catalogs[i]`, el último se queda) y
/// cuyo chat devuelve 500 exactamente en la llamada `fail_chat_at` (1-based;
/// `None` jamás).
async fn spawn_flipping_mock(
    catalogs: &'static [&'static str],
    fail_chat_at: Option<usize>,
) -> String {
    let catalog_hits = Arc::new(AtomicUsize::new(0));
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let catalog_hits_for_models = Arc::clone(&catalog_hits);
    let chat_hits_for_chat = Arc::clone(&chat_hits);
    let app = Router::new()
        .route(
            "/models",
            get(move || {
                let hits = Arc::clone(&catalog_hits_for_models);
                async move {
                    let hit = hits.fetch_add(1, Ordering::SeqCst);
                    let index = hit.min(catalogs.len() - 1);
                    Json(serde_json::from_str::<Value>(catalogs[index]).expect("catálogo"))
                }
            }),
        )
        .route(
            "/chat/completions",
            post(move || {
                let hits = Arc::clone(&chat_hits_for_chat);
                async move {
                    let hit = hits.fetch_add(1, Ordering::SeqCst);
                    if fail_chat_at.is_some_and(|call| hit + 1 == call) {
                        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                    }
                    Json(serde_json::from_str::<Value>(CHAT_JSON).expect("chat mock"))
                        .into_response() as Response
                }
            }),
        );
    spawn(app).await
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

/// YAML con un único backend dinámico de pago y la caché de catálogo a 50 ms,
/// para que las peticiones vean el catálogo rotado del mock.
fn flipping_yaml(notificaciones: &str, base_url: &str) -> String {
    format!(
        r#"route:
  - name: code
    backend:
      - kind: openrouter_paid
        profile: code
        base_url: "{base_url}"
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          refresh_interval_ms: 50
          blacklist_cooldown_ms: 50
          allow: ["acme/*"]
{notificaciones}"#
    )
}

/// Pausa suficiente para que el refresco en background del catálogo
/// (disparado por la petición anterior) haya terminado.
async fn let_discovery_refresh() {
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
}

/// Cuatro peticiones contra el mock rotante; devuelve los estados en orden.
async fn four_requests(gateway: &str) -> [reqwest::StatusCode; 4] {
    let mut statuses = [reqwest::StatusCode::OK; 4];
    for (index, status) in statuses.iter_mut().enumerate() {
        let response = post_chat(gateway, "code").await;
        *status = response.status();
        let_discovery_refresh().await;
        let _ = index;
    }
    statuses
}

/// Scenario «cambio de modelo notificado»: el catálogo rota de `acme/one` a
/// `acme/two`; la petición que sirve el modelo nuevo dispara una única
/// notificación de escritorio que cita ruta y modelos.
#[tokio::test]
async fn model_change_notifies_through_the_gateway() {
    ensure_api_key();
    let mock = spawn_flipping_mock(&[CATALOG_ONE, CATALOG_TWO], None).await;
    let fake = FakeNotifier::default();
    let gateway = spawn_gateway(&flipping_yaml("", &mock), Some(fake.clone())).await;

    let statuses = four_requests(&gateway).await;
    assert!(
        statuses.iter().all(|status| status.is_success()),
        "las cuatro peticiones deben servirse: {statuses:?}"
    );

    let sent = fake.sent.lock().expect("lock fake notifier");
    assert_eq!(sent.len(), 1, "un cambio de modelo: {sent:?}");
    let body = &sent[0];
    assert!(
        body.contains("modelo")
            && body.contains("code")
            && body.contains("acme/one")
            && body.contains("acme/two"),
        "la notificación debe citar ruta, modelo saliente y entrante: {body}"
    );
}

/// Scenario «solo el éxito notifica»: la tercera petición fracasa upstream
/// (el mock devuelve 500) y no genera notificación alguna; el cambio legítimo
/// que llega después (cuando el modelo rota de nuevo) es la única.
#[tokio::test]
async fn failed_request_does_not_notify() {
    ensure_api_key();
    let mock = spawn_flipping_mock(&[CATALOG_ONE, CATALOG_TWO, CATALOG_THREE], Some(3)).await;
    let fake = FakeNotifier::default();
    let gateway = spawn_gateway(&flipping_yaml("", &mock), Some(fake.clone())).await;

    let statuses = four_requests(&gateway).await;
    assert!(statuses[0].is_success(), "primera servida: {statuses:?}");
    assert!(statuses[1].is_success(), "segunda servida: {statuses:?}");
    assert_eq!(
        statuses[2],
        reqwest::StatusCode::BAD_GATEWAY,
        "la tercera fracasa upstream (el gateway responde 502): {statuses:?}"
    );
    assert!(statuses[3].is_success(), "cuarta servida: {statuses:?}");

    let sent = fake.sent.lock().expect("lock fake notifier");
    assert_eq!(
        sent.len(),
        1,
        "el fallo no notifica; solo el cambio legítimo: {sent:?}"
    );
}

/// Scenario «toggle por evento»: con `eventos.model_change: false` el cambio
/// de modelo no notifica aunque el canal siga activo.
#[tokio::test]
async fn disabled_model_change_toggle_is_silent() {
    ensure_api_key();
    let mock = spawn_flipping_mock(&[CATALOG_ONE, CATALOG_TWO], None).await;
    let fake = FakeNotifier::default();
    let gateway = spawn_gateway(
        &flipping_yaml(
            "notificaciones:\n  eventos:\n    model_change: false",
            &mock,
        ),
        Some(fake.clone()),
    )
    .await;

    let statuses = four_requests(&gateway).await;
    assert!(
        statuses.iter().all(|status| status.is_success()),
        "las cuatro peticiones deben servirse: {statuses:?}"
    );

    assert!(
        fake.sent.lock().expect("lock fake notifier").is_empty(),
        "model_change desactivado: sin notificación"
    );
}

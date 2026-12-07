use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use llm_gateway_rs::notify::{LifecycleEvent, NotifySend};
use llm_gateway_rs::proxy::{AppState, router};

/// Dirección de escucha por defecto.
const DEFAULT_LISTEN_ADDR: &str = "127.0.0.1:8080";

/// Cadencia del ticker de coalescing de las notificaciones de eventos; al
/// expirar la ventana abierta se emite la notificación agregada.
const EVENT_TICK_INTERVAL: Duration = Duration::from_secs(60);

/// Tope de espera por la notificación de parada al cerrar: suficiente para
/// que `notify-send` arranque y termine, sin colgar el cierre si no hay
/// sesión D-Bus o el binario tarda.
const NOTIFY_STOP_TIMEOUT: Duration = Duration::from_secs(2);

#[tokio::main]
async fn main() -> Result<()> {
    // La configuración se lee antes de instalar el subscriber: si falla, el
    // error se propaga igualmente (exit code ≠ 0) sin necesidad de logging.
    let config = llm_gateway_rs::config::load_default()?;

    // `telemetry::init` instala el subscriber de `tracing` (texto o JSON según
    // `GATEWAY_LOG_FORMAT`) más los layers OTLP que pida la config, y deja los
    // `MeterProvider`/`TracerProvider`/`LoggerProvider` globales listos. Debe
    // ir ANTES de construir `AppState`, cuyos instrumentos los toman del
    // `MeterProvider` global.
    let telemetry =
        llm_gateway_rs::telemetry::init(&config).context("no se pudo inicializar la telemetría")?;

    tracing::info!(routes = config.route.len(), "configuración cargada");

    let addr: SocketAddr = std::env::var("GATEWAY_LISTEN")
        .unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.to_owned())
        .parse()
        .context("GATEWAY_LISTEN no es una dirección válida (host:puerto)")?;

    let state = AppState::new(config).context("no se pudo construir el cliente HTTP")?;
    let app = router(state.clone());

    // Se conservan los handles de keep-alive para abortarlos en el cierre.
    let warmup_handles = llm_gateway_rs::warmup::spawn_warmup(state.clone());
    // Refresco en segundo plano del catálogo dinámico (patrón de `warmup`).
    let discovery_handles = state.discovery.spawn_refresh();
    // Sondeo proactivo de la cuota diaria free (patrón de `spawn_refresh`).
    let quota_handles = state.discovery.spawn_quota_poll();

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("no se pudo escuchar en {addr}"))?;

    // Canal de notificaciones de escritorio (`notify-send`), solo si
    // `notificaciones.desktop` lo pide (ausente ⇒ activo). Sin canal, todos
    // los eventos se descartan en silencio; un fallo posterior (sin sesión
    // D-Bus, headless…) nunca es error, solo log.
    let desktop = state
        .config
        .notificaciones
        .as_ref()
        .is_none_or(|n| n.desktop);
    if desktop {
        state.notifier.install(Arc::new(NotifySend::system()));
    }

    // Ticker de coalescing (issue #80): agrega los cambios rápidos en una
    // única notificación al expirar la ventana de eventos. Sin escritorio no
    // hay canal: la tarea no existe y el cierre no tiene nada que abortar.
    let event_ticker = desktop.then(|| {
        let event_notifier = Arc::clone(&state.event_notifier);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval_at(
                tokio::time::Instant::now() + EVENT_TICK_INTERVAL,
                EVENT_TICK_INTERVAL,
            );
            loop {
                interval.tick().await;
                event_notifier.tick();
            }
        })
    });

    state
        .event_notifier
        .on_lifecycle(LifecycleEvent::Started(addr.to_string()));

    tracing::info!(%addr, "gateway escuchando");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("error en el servidor HTTP")?;

    // El apagado ordenado completado es parte de `eventos.lifecycle`. La
    // notificación final se espera con tope corto: sin ella, el runtime se
    // apagaría antes de que `notify-send` llegue a lanzarse y se perdería;
    // el tope evita colgar el cierre si el binario tarda o no hay D-Bus.
    if let Some(handle) = state
        .event_notifier
        .on_lifecycle_tracked(LifecycleEvent::Stopped)
    {
        let _ = tokio::time::timeout(NOTIFY_STOP_TIMEOUT, handle).await;
    }

    // Apagado ordenado: primero se detiene el keep-alive para que ningún warmup
    // en vuelo registre señales contra instrumentos ya cerrados, y después se
    // vacían las señales OTLP pendientes. Aunque este flush no llegase a
    // ejecutarse, `TelemetryGuard` lo repite al dropearse.
    for handle in &warmup_handles {
        handle.abort();
    }
    for handle in &discovery_handles {
        handle.abort();
    }
    for handle in &quota_handles {
        handle.abort();
    }
    if let Some(ticker) = &event_ticker {
        ticker.abort();
    }
    telemetry.flush();
    tracing::info!(
        tasks = warmup_handles.len()
            + discovery_handles.len()
            + quota_handles.len()
            + usize::from(event_ticker.is_some()),
        "cierre ordenado completado"
    );

    Ok(())
}

/// Resuelve al recibir una señal de terminación: SIGINT (Ctrl-C) o SIGTERM.
///
/// Si no se puede instalar un manejador de señales, se registra un `warn` y esa
/// rama queda inerte en lugar de abortar el arranque.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %err, "no se pudo esperar SIGINT");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => {
                tracing::warn!(error = %err, "no se pudo instalar el manejador de SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}

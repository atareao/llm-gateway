//! Canal de notificaciones de escritorio (change `add-budget-watchdog`).
//!
//! Mecanismo elegido: el binario `notify-send` (libnotify) lanzado con
//! [`tokio::process`], en vez de una dependencia D-Bus nativa (`notify-rust`
//! arrastra `zbus` completo para un simple fork+exec). El envío es siempre
//! *fire-and-forget*: se lanza en background y ningún fallo (binario ausente,
//! sin sesión D-Bus, headless…) se propaga como error, solo se registra.
//!
//! La inyección va por [`DesktopNotifier`]: el binario instala el notificador
//! real al arrancar y los tests inyectan dobles, de modo que **ningún test
//! ejecuta `notify-send` de verdad**.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use tokio::task::JoinHandle;

use crate::config::{BackendKind, Eventos};
use crate::providers::provider_name;

/// Notificador de escritorio.
///
/// [`DesktopNotifier::notify`] devuelve inmediatamente: el envío real ocurre
/// en background, sin añadir latencia a la petición que lo origina.
pub trait DesktopNotifier: Send + Sync {
    /// Envía la notificación en background. Nunca bloquea ni propaga error.
    fn notify(&self, title: &str, body: &str);

    /// Envía la notificación devolviendo la tarea que la ejecuta, para que el
    /// llamador pueda esperarla con tope de tiempo (solo el cierre ordenado
    /// lo usa, para no perder la notificación final al salir de `main`).
    ///
    /// Por defecto no hay tarea esperable (`None`): cubre a los dobles de
    /// test y a cualquier envío síncrono.
    fn notify_tracked(&self, title: &str, body: &str) -> Option<JoinHandle<()>> {
        self.notify(title, body);
        None
    }
}

/// Ranura intercambiable del notificador activo.
///
/// Arranca vacía (sin notificador): las notificaciones se descartan en
/// silencio. `main` instala el notificador real al arrancar; los tests
/// inyectan un doble. Los consumidores (watchdog de presupuesto, eventos)
/// guardan un clon de la ranura y nunca conocen la implementación concreta.
#[derive(Clone, Default)]
pub struct NotifierSlot {
    inner: Arc<RwLock<Option<Arc<dyn DesktopNotifier>>>>,
}

impl NotifierSlot {
    /// Instala el notificador activo (sustituye al anterior).
    pub fn install(&self, notifier: Arc<dyn DesktopNotifier>) {
        *self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(notifier);
    }

    /// ¿Hay algún notificador instalado?
    pub fn is_enabled(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    /// Envía una notificación si hay notificador instalado; si no, la
    /// descarta en silencio (la ausencia de D-Bus nunca es un error).
    pub fn notify(&self, title: &str, body: &str) {
        self.notify_tracked(title, body);
    }

    /// [`NotifierSlot::notify`] que devuelve la tarea de envío (si la hay)
    /// para poder esperarla con tope de tiempo.
    pub fn notify_tracked(&self, title: &str, body: &str) -> Option<JoinHandle<()>> {
        let notifier = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        notifier.and_then(|notifier| notifier.notify_tracked(title, body))
    }
}

/// Ventana de coalescing de los cambios de eventos: un flapping de catálogo
/// no debe generar una lluvia de notificaciones de escritorio.
pub(crate) const EVENT_WINDOW: Duration = Duration::from_secs(60);

/// Decisión del tracker al registrar un cambio dentro de su ventana.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChangeDecision {
    /// Primer cambio de la ventana: notificación individual.
    Individual,
    /// Cambio absorbido por la ventana abierta: solo se cuenta.
    Counted,
}

/// Resumen de la ventana al expirar, para componer la notificación agregada.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WindowSummary {
    /// Cambios registrados en la ventana (incluido el primero, que salió
    /// como notificación individual).
    pub(crate) changes: usize,
    /// Descripción del último cambio visto.
    pub(crate) last: String,
}

/// Ventana abierta de un [`ChangeTracker`].
#[derive(Debug)]
struct Window {
    /// Instante de apertura de la ventana.
    start: Instant,
    /// Cambios registrados (el primero incluido).
    changes: usize,
    /// Descripción del último cambio.
    last: String,
}

/// Coalescing de cambios de un mismo tipo de evento.
///
/// El primer cambio de la ventana se notifica individualmente
/// ([`ChangeDecision::Individual`]); los siguientes dentro de
/// [`EVENT_WINDOW`] se cuentan. [`ChangeTracker::tick`] al expirar la ventana
/// devuelve el agregado ([`WindowSummary`]) si hubo más de un cambio.
///
/// Lógica pura: el tiempo entra como argumento (`Instant`), así que los tests
/// lo controlan sin relojes ni esperas.
#[derive(Debug, Default)]
pub(crate) struct ChangeTracker {
    /// Ventana abierta, si la hay.
    window: Option<Window>,
}

impl ChangeTracker {
    /// Registra un cambio en el instante `now`.
    pub(crate) fn register(&mut self, now: Instant, change: impl Into<String>) -> ChangeDecision {
        let change = change.into();
        let expired_or_absent = match self.window.as_ref() {
            Some(window) => elapsed(window.start, now) >= EVENT_WINDOW,
            None => true,
        };
        if expired_or_absent {
            // Ventana nueva: el primer cambio sale como notificación
            // individual. Una ventana vencida sin tick previo se sustituye
            // aquí (autocuración si el ticker dejara de correr).
            self.window = Some(Window {
                start: now,
                changes: 1,
                last: change,
            });
            return ChangeDecision::Individual;
        }
        if let Some(window) = self.window.as_mut() {
            window.changes += 1;
            window.last = change;
        }
        ChangeDecision::Counted
    }

    /// Procesa la expiración de la ventana en el instante `now`.
    ///
    /// Devuelve el agregado solo si la ventana está vencida y registró más
    /// de un cambio (con uno solo la individual ya salió). El `tick` resetea
    /// la ventana vencida aunque no toque notificar.
    pub(crate) fn tick(&mut self, now: Instant) -> Option<WindowSummary> {
        let expired = self
            .window
            .as_ref()
            .is_some_and(|window| elapsed(window.start, now) >= EVENT_WINDOW);
        if !expired {
            return None;
        }
        let summary = self.window.take().map(|window| WindowSummary {
            changes: window.changes,
            last: window.last,
        });
        summary.filter(|summary| summary.changes > 1)
    }
}

/// Tiempo transcurrido desde `start` hasta `now` (0 si el reloj retrocediera:
/// los `Instant` son monótonos, pero el trato defensivo es gratuito).
fn elapsed(start: Instant, now: Instant) -> Duration {
    now.checked_duration_since(start).unwrap_or_default()
}

/// Evento del ciclo de vida del gateway.
#[derive(Debug, Clone)]
pub enum LifecycleEvent {
    /// El gateway empezó a escuchar en la dirección dada.
    Started(String),
    /// El gateway completó el apagado ordenado.
    Stopped,
}

/// Estado del [`EventNotifier`]: línea base por ruta y trackers por evento.
struct NotifierState {
    /// Último estado servido por ruta (modelo, proveedor y tier).
    served: HashMap<String, ServedState>,
    /// Tracker de cambios de modelo atendido.
    model: ChangeTracker,
    /// Tracker de cambios de proveedor atendido.
    provider: ChangeTracker,
    /// Tracker de cambios de tier atendido.
    tier: ChangeTracker,
}

/// Último estado conocido de una ruta, para detectar cambios.
struct ServedState {
    /// Modelo que atendió la última petición exitosa.
    model: String,
    /// Proveedor que atendió la última petición exitosa.
    provider: String,
    /// `true` si la última petición exitosa salió por el tier free.
    free_tier: bool,
}

/// Notificador de eventos del gateway (bloque `notificaciones.eventos`).
///
/// Observa lo que el gateway atiende (petición servida con éxito) y notifica
/// **cambios** —de modelo, de proveedor o de tier— sobre el
/// [`NotifierSlot`], con la ventana de coalescing de [`ChangeTracker`] para
/// no llenar el escritorio cuando el catálogo flapea.
pub struct EventNotifier {
    /// Canal de notificaciones (los tests inyectan dobles aquí).
    slot: NotifierSlot,
    /// Toggles del bloque `notificaciones.eventos`.
    toggles: Eventos,
    /// Línea base por ruta y trackers, protegida por `Mutex` sin `await`.
    state: Mutex<NotifierState>,
}

impl EventNotifier {
    /// Construye el notificador de eventos sobre el canal dado.
    pub fn new(slot: NotifierSlot, toggles: Eventos) -> Self {
        Self {
            slot,
            toggles,
            state: Mutex::new(NotifierState {
                served: HashMap::new(),
                model: ChangeTracker::default(),
                provider: ChangeTracker::default(),
                tier: ChangeTracker::default(),
            }),
        }
    }

    /// Registra la atención de una petición. El proxy solo lo llama con
    /// peticiones atendidas con éxito; el primer avistamiento de una ruta
    /// fija la línea base sin notificar.
    pub fn on_served(&self, route: &str, model: &str, provider: &str, free_tier: bool) {
        self.on_served_at(Instant::now(), route, model, provider, free_tier);
    }

    /// [`EventNotifier::on_served`] con tiempo explícito (tests).
    pub(crate) fn on_served_at(
        &self,
        now: Instant,
        route: &str,
        model: &str,
        provider: &str,
        free_tier: bool,
    ) {
        let outgoing = {
            let mut state = self.lock();
            let Some(ServedState {
                model: previous_model,
                provider: previous_provider,
                free_tier: previous_free_tier,
            }) = state.served.get(route)
            else {
                // Primer avistamiento de la ruta: fija la línea base sin
                // notificar (no hay nada que cambiar).
                state.served.insert(
                    route.to_owned(),
                    ServedState {
                        model: model.to_owned(),
                        provider: provider.to_owned(),
                        free_tier,
                    },
                );
                return;
            };
            let previous_model = previous_model.clone();
            let previous_provider = previous_provider.clone();
            let previous_free_tier = *previous_free_tier;

            let mut outgoing = Vec::new();
            if previous_model != model && self.toggles.model_change {
                let change =
                    format!("cambio de modelo en la ruta '{route}': {previous_model} → {model}");
                if state.model.register(now, change.clone()) == ChangeDecision::Individual {
                    outgoing.push(change);
                }
            }
            if previous_provider != provider && self.toggles.provider_change {
                let change = format!(
                    "cambio de proveedor en la ruta '{route}': {previous_provider} → {provider}"
                );
                if state.provider.register(now, change.clone()) == ChangeDecision::Individual {
                    outgoing.push(change);
                }
            }
            // Un backend `static` es inferencia local: no es «pago» ni
            // «free», así que un failover que entra o sale de él no anuncia
            // cambio de tier (static→openrouter_free no es «pago → free»).
            // El cambio de proveedor, ese sí, se notifica aparte.
            if previous_free_tier != free_tier
                && self.toggles.tier_change
                && previous_provider != provider_name(BackendKind::Static)
                && provider != provider_name(BackendKind::Static)
            {
                let change = format!(
                    "cambio de tier en la ruta '{route}': {} → {}",
                    tier_label(previous_free_tier),
                    tier_label(free_tier),
                );
                if state.tier.register(now, change.clone()) == ChangeDecision::Individual {
                    outgoing.push(change);
                }
            }
            // La línea base se actualiza aunque el evento esté silenciado por
            // toggle: el estado real del gateway no depende de qué se notifica.
            state.served.insert(
                route.to_owned(),
                ServedState {
                    model: model.to_owned(),
                    provider: provider.to_owned(),
                    free_tier,
                },
            );
            outgoing
        };
        for body in outgoing {
            self.slot.notify("llm-gateway", &body);
        }
    }

    /// Procesa la expiración de las ventanas de coalescing; `main` lo llama
    /// periódicamente desde una tarea en segundo plano.
    pub fn tick(&self) {
        self.tick_at(Instant::now());
    }

    /// [`EventNotifier::tick`] con tiempo explícito (tests).
    pub(crate) fn tick_at(&self, now: Instant) {
        let outgoing = {
            let mut state = self.lock();
            // Reborrow del guard: los tres préstamos mutables afectan a
            // campos distintos de la estructura, no al guard completo.
            let state = &mut *state;
            let mut outgoing = Vec::new();
            for (kind, tracker) in [
                ("modelo", &mut state.model),
                ("proveedor", &mut state.provider),
                ("tier", &mut state.tier),
            ] {
                if let Some(summary) = tracker.tick(now) {
                    outgoing.push(format!(
                        "{kind}: {} cambios en los últimos {} s; último: {}",
                        summary.changes,
                        EVENT_WINDOW.as_secs(),
                        summary.last
                    ));
                }
            }
            outgoing
        };
        for body in outgoing {
            self.slot.notify("llm-gateway", &body);
        }
    }

    /// Notifica un evento del ciclo de vida (`eventos.lifecycle`).
    pub fn on_lifecycle(&self, event: LifecycleEvent) {
        self.on_lifecycle_tracked(event);
    }

    /// [`EventNotifier::on_lifecycle`] que devuelve la tarea de envío (si la
    /// hay) para que el cierre pueda esperarla con tope de tiempo.
    pub fn on_lifecycle_tracked(&self, event: LifecycleEvent) -> Option<JoinHandle<()>> {
        if !self.toggles.lifecycle {
            return None;
        }
        let body = match event {
            LifecycleEvent::Started(addr) => format!("gateway escuchando en {addr}"),
            LifecycleEvent::Stopped => "gateway detenido".to_owned(),
        };
        self.slot.notify_tracked("llm-gateway", &body)
    }

    fn lock(&self) -> MutexGuard<'_, NotifierState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Etiqueta del tier para el cuerpo de la notificación.
fn tier_label(free_tier: bool) -> &'static str {
    if free_tier { "free" } else { "pago" }
}

/// Notificador real de escritorio: binario `notify-send` (libnotify) lanzado
/// con [`tokio::process`].
///
/// El envío es *fire-and-forget*: [`DesktopNotifier::notify`] devuelve al
/// instante (el proceso arranca en background) y ningún fallo —binario
/// ausente, sin sesión D-Bus, headless— se propaga como error, solo se
/// registra. Debe llamarse desde un runtime tokio (handlers y `main` lo
/// garantizan); fuera de él la notificación se descarta con un log.
pub struct NotifySend {
    /// Programa a lanzar: `notify-send` del sistema o binario explícito.
    program: PathBuf,
}

impl NotifySend {
    /// Notificador del sistema: `notify-send` resuelto en el `PATH`.
    pub fn system() -> Self {
        Self {
            program: PathBuf::from("notify-send"),
        }
    }

    /// Notificador con binario explícito (tests: fake lento o grabador).
    #[cfg(test)]
    pub(crate) fn with_program(program: PathBuf) -> Self {
        Self { program }
    }
}

impl DesktopNotifier for NotifySend {
    fn notify(&self, title: &str, body: &str) {
        self.notify_tracked(title, body);
    }

    fn notify_tracked(&self, title: &str, body: &str) -> Option<JoinHandle<()>> {
        // Fire-and-forget: `tokio::process` exige un runtime tokio (handlers y
        // `main` lo garantizan); fuera de él la notificación se descarta con
        // un log, sin pánico.
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            tracing::debug!(title = %title, "notificación descartada: sin runtime tokio");
            return None;
        };
        let program = self.program.clone();
        let title = title.to_owned();
        let body = body.to_owned();
        // La tarea vive en background: la petición que origina la notificación
        // no espera al binario. Cualquier fallo (binario ausente, sin sesión
        // D-Bus, headless…) solo se registra, nunca se propaga. El handle
        // queda disponible para quien necesite esperar el envío (el cierre).
        let task = handle.spawn(async move {
            match tokio::process::Command::new(&program)
                .arg("-a")
                .arg("llm-gateway")
                .arg(&title)
                .arg(&body)
                .output()
                .await
            {
                Ok(output) if output.status.success() => {
                    tracing::debug!(
                        program = %program.display(),
                        "notificación de escritorio enviada"
                    );
                }
                Ok(output) => {
                    tracing::warn!(
                        program = %program.display(),
                        status = %output.status,
                        "notify-send terminó con error; la notificación puede no haberse mostrado"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        program = %program.display(),
                        error = %err,
                        "no se pudo lanzar el binario de notificaciones"
                    );
                }
            }
        });
        Some(task)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Doble que registra las notificaciones recibidas, sin spawn.
    #[derive(Clone, Default)]
    struct FakeNotifier {
        sent: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl DesktopNotifier for FakeNotifier {
        fn notify(&self, title: &str, body: &str) {
            self.sent
                .lock()
                .expect("lock fake notifier")
                .push((title.to_owned(), body.to_owned()));
        }
    }

    #[test]
    fn slot_without_notifier_discards_silently() {
        let slot = NotifierSlot::default();
        assert!(!slot.is_enabled());
        slot.notify("título", "cuerpo"); // no debe paniquear
    }

    #[test]
    fn slot_with_notifier_delivers_to_the_active_one() {
        let slot = NotifierSlot::default();
        let fake = FakeNotifier::default();
        slot.install(Arc::new(fake.clone()));
        assert!(slot.is_enabled());

        slot.notify("título", "cuerpo");
        assert_eq!(
            fake.sent.lock().expect("lock fake notifier").as_slice(),
            [("título".to_owned(), "cuerpo".to_owned())]
        );
    }

    // --- ChangeTracker ----------------------------------------------------

    /// Instante base de los tests de ventana.
    fn t0() -> Instant {
        Instant::now()
    }

    #[test]
    fn tracker_first_change_is_individual() {
        let mut tracker = ChangeTracker::default();
        assert_eq!(
            tracker.register(t0(), "code: a/one → a/two"),
            ChangeDecision::Individual
        );
    }

    #[test]
    fn tracker_change_within_window_is_counted() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        assert_eq!(tracker.register(now, "primero"), ChangeDecision::Individual);
        assert_eq!(
            tracker.register(now + Duration::from_secs(5), "segundo"),
            ChangeDecision::Counted
        );
    }

    #[test]
    fn tracker_tick_before_expiry_is_silent() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        tracker.register(now, "primero");
        tracker.register(now + Duration::from_secs(5), "segundo");

        assert_eq!(tracker.tick(now + Duration::from_secs(10)), None);
    }

    #[test]
    fn tracker_tick_after_expiry_aggregates_changes() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        tracker.register(now, "primero");
        tracker.register(now + Duration::from_secs(5), "segundo");

        assert_eq!(
            tracker.tick(now + EVENT_WINDOW + Duration::from_secs(1)),
            Some(WindowSummary {
                changes: 2,
                last: "segundo".to_owned(),
            })
        );
    }

    #[test]
    fn tracker_tick_after_expiry_with_single_change_is_silent() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        tracker.register(now, "único");

        assert_eq!(
            tracker.tick(now + EVENT_WINDOW + Duration::from_secs(1)),
            None
        );
    }

    #[test]
    fn tracker_change_after_expiry_without_tick_opens_new_window() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        tracker.register(now, "primero");
        tracker.register(now + Duration::from_secs(5), "segundo");

        // La ventana venció sin tick previo: el cambio abre ventana nueva
        // (autocuración) y vuelve a notificarse individualmente.
        assert_eq!(
            tracker.register(now + EVENT_WINDOW + Duration::from_secs(1), "tercero"),
            ChangeDecision::Individual
        );
        // Y la ventana vencida no reaparece en un tick posterior.
        assert_eq!(
            tracker.tick(now + EVENT_WINDOW + Duration::from_secs(2)),
            None
        );
    }

    #[test]
    fn tracker_window_rearms_after_tick() {
        let mut tracker = ChangeTracker::default();
        let now = t0();
        tracker.register(now, "primero");
        tracker.register(now + Duration::from_secs(5), "segundo");
        assert!(
            tracker
                .tick(now + EVENT_WINDOW + Duration::from_secs(1))
                .is_some()
        );

        // Tras el tick la ventana arranca de nuevo.
        assert_eq!(
            tracker.register(now + EVENT_WINDOW + Duration::from_secs(2), "tercero"),
            ChangeDecision::Individual
        );
    }

    // --- EventNotifier ----------------------------------------------------

    /// Todos los eventos activos.
    fn toggles_all_on() -> Eventos {
        Eventos::default()
    }

    /// Notificador de eventos con doble instalado.
    fn notifier(toggles: Eventos) -> (EventNotifier, FakeNotifier) {
        let fake = FakeNotifier::default();
        let slot = NotifierSlot::default();
        slot.install(Arc::new(fake.clone()));
        (EventNotifier::new(slot, toggles), fake)
    }

    #[test]
    fn first_serving_is_baseline_without_notification() {
        let (notifier, fake) = notifier(toggles_all_on());
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);

        assert!(
            fake.sent.lock().expect("lock fake notifier").is_empty(),
            "la primera atención fija la línea base y no notifica"
        );
    }

    #[test]
    fn model_change_notifies_individual() {
        let (notifier, fake) = notifier(toggles_all_on());
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);
        notifier.on_served_at(t0(), "code", "acme/two", "openrouter", false);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(sent.len(), 1, "un cambio de modelo: {sent:?}");
        let (_, body) = &sent[0];
        assert!(
            body.contains("modelo")
                && body.contains("code")
                && body.contains("acme/one")
                && body.contains("acme/two"),
            "el cuerpo debe describir ruta y modelos: {body}"
        );
    }

    #[test]
    fn provider_change_notifies_individual() {
        let (notifier, fake) = notifier(toggles_all_on());
        // Mismo modelo en ambos proveedores: el fixture solo cambia la
        // dimensión proveedor (las tres son independientes; cambiar también
        // el modelo dispararía su propia notificación).
        notifier.on_served_at(t0(), "code", "acme/one", "static", false);
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(sent.len(), 1, "un cambio de proveedor: {sent:?}");
        let (_, body) = &sent[0];
        assert!(
            body.contains("proveedor") && body.contains("static") && body.contains("openrouter"),
            "el cuerpo debe describir proveedores: {body}"
        );
    }

    #[test]
    fn tier_change_notifies_individual() {
        let (notifier, fake) = notifier(toggles_all_on());
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", true);
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(sent.len(), 1, "un cambio de tier: {sent:?}");
        let (_, body) = &sent[0];
        assert!(
            body.contains("tier"),
            "el cuerpo debe describir el tier: {body}"
        );
    }

    /// Failover static → openrouter_free: cambia el proveedor (se notifica),
    /// pero no hay cambio de tier — un backend `static` no es «pago», así que
    /// «pago → free» sería un anuncio falso.
    #[test]
    fn tier_change_suppressed_when_provider_is_static() {
        let (notifier, fake) = notifier(toggles_all_on());
        notifier.on_served_at(t0(), "code", "acme/one", "static", false);
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", true);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(
            sent.len(),
            1,
            "solo el cambio de proveedor, sin tier falso: {sent:?}"
        );
        let (_, body) = &sent[0];
        assert!(
            body.contains("proveedor"),
            "el failover sigue notificando el cambio de proveedor: {body}"
        );
        assert!(!body.contains("tier"), "sin cambio de tier: {body}");
    }

    #[test]
    fn routes_are_tracked_independently() {
        let (notifier, fake) = notifier(toggles_all_on());
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);
        notifier.on_served_at(t0(), "writer", "acme/one", "openrouter", false);
        notifier.on_served_at(t0(), "code", "acme/two", "openrouter", false);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(
            sent.len(),
            1,
            "el cambio de 'code' no toca a 'writer': {sent:?}"
        );
        let (_, body) = &sent[0];
        assert!(
            body.contains("code") && !body.contains("writer"),
            "solo la ruta cambiada: {body}"
        );
    }

    #[test]
    fn disabled_event_kind_is_silent() {
        let toggles = Eventos {
            lifecycle: true,
            model_change: false,
            provider_change: true,
            tier_change: true,
        };
        let (notifier, fake) = notifier(toggles);
        notifier.on_served_at(t0(), "code", "acme/one", "openrouter", false);
        notifier.on_served_at(t0(), "code", "acme/two", "openrouter", false);

        assert!(
            fake.sent.lock().expect("lock fake notifier").is_empty(),
            "model_change desactivado: sin notificación"
        );
    }

    #[test]
    fn rapid_changes_aggregate_on_tick() {
        let (notifier, fake) = notifier(toggles_all_on());
        let now = t0();
        notifier.on_served_at(now, "code", "acme/one", "openrouter", false);
        notifier.on_served_at(
            now + Duration::from_secs(1),
            "code",
            "acme/two",
            "openrouter",
            false,
        );
        notifier.on_served_at(
            now + Duration::from_secs(2),
            "code",
            "acme/three",
            "openrouter",
            false,
        );

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(
            sent.len(),
            1,
            "solo la individual del primer cambio: {sent:?}"
        );
        drop(sent);

        notifier.tick_at(now + EVENT_WINDOW + Duration::from_secs(1));
        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(sent.len(), 2, "el tick agrega: {sent:?}");
        let (_, body) = &sent[1];
        assert!(
            body.contains('2') && body.contains("acme/three"),
            "el agregado debe contar los cambios y citar el último: {body}"
        );
    }

    #[test]
    fn lifecycle_started_and_stopped_notify() {
        let (notifier, fake) = notifier(toggles_all_on());

        notifier.on_lifecycle(LifecycleEvent::Started("127.0.0.1:8080".to_owned()));
        notifier.on_lifecycle(LifecycleEvent::Stopped);

        let sent = fake.sent.lock().expect("lock fake notifier");
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(
            sent[0].1.contains("127.0.0.1:8080"),
            "el arranque cita la dirección: {sent:?}"
        );
        assert!(sent[1].1.contains("detenido"), "{sent:?}");
    }

    #[test]
    fn lifecycle_disabled_is_silent() {
        let toggles = Eventos {
            lifecycle: false,
            model_change: true,
            provider_change: true,
            tier_change: true,
        };
        let (notifier, fake) = notifier(toggles);

        notifier.on_lifecycle(LifecycleEvent::Started("127.0.0.1:8080".to_owned()));
        notifier.on_lifecycle(LifecycleEvent::Stopped);

        assert!(
            fake.sent.lock().expect("lock fake notifier").is_empty(),
            "lifecycle desactivado: sin notificación"
        );
    }

    // --- NotifySend -------------------------------------------------------

    use std::os::unix::fs::PermissionsExt;

    /// El binario fake tarda 2 s en ejecutarse: `notify` debe devolver al
    /// instante y el proceso corre en background (marker al final).
    #[tokio::test]
    async fn slow_notify_send_does_not_delay_the_caller() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let marker = dir.path().join("marker");
        let script = dir.path().join("notify-send");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nsleep 2\ntouch {}", marker.display()),
        )
        .expect("script fake");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("permisos ejecutables");

        let notifier = NotifySend::with_program(script);
        let start = Instant::now();
        notifier.notify("llm-gateway", "prueba de no-latencia");
        let elapsed = start.elapsed();

        assert!(
            elapsed < Duration::from_millis(500),
            "notify() debe devolver al instante, no esperar al binario: {elapsed:?}"
        );

        // El binario corre en background: el marker aparece al terminar el sleep.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !marker.exists() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(marker.exists(), "el binario fake debe haberse ejecutado");
    }
}

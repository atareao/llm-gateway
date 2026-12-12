//! Watchdog de presupuesto diario (change `add-budget-watchdog`, issue #80).
//!
//! Acumula el `cost_usd` de las peticiones atendidas por proveedor **remoto**
//! (`openrouter`, `cheaperinference`); la inferencia local (backends `static`)
//! no gasta presupuesto. Al superar `budget.daily_usd` reacciona según
//! `on_exceed`: WARN coalescido en el journal (siempre), notificación de
//! escritorio por cruce (`notify`) o HTTP 429 a rutas remotas (`degrade`).
//!
//! El acumulador se reinicia a medianoche hora local y, con `persist: true`,
//! escribe un snapshot `{date, spent_usd}` atómico en el directorio de estado
//! que se recupera al arrancar si la fecha sigue siendo hoy.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::config::{BackendKind, Budget, OnExceed, Route};
use crate::metrics::Metrics;
use crate::notify::NotifierSlot;
use crate::providers::provider_name;

/// Intervalo mínimo entre WARNs del journal con el umbral superado: el aviso
/// es coalescido, no uno por petición.
pub(crate) const WARN_INTERVAL: Duration = Duration::from_secs(60);

/// Nombre del fichero de snapshot dentro del directorio de estado.
pub(crate) const SNAPSHOT_FILE: &str = "budget-snapshot.json";

/// Fuente de tiempo del watchdog, inyectable para los tests.
pub trait Clock: Send + Sync {
    /// Fecha local de hoy: la que gobierna el reset a medianoche.
    fn today(&self) -> Date;
    /// Reloj monótono para el coalescing de WARNs.
    fn now(&self) -> Instant;
}

/// Reloj del sistema: fecha local (`jiff`) y monótono (`Instant`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> Date {
        jiff::ZonedDateTime::now().date()
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Estado mutable del acumulador diario.
struct BudgetState {
    /// Fecha local a la que pertenece `spent`; un cambio de fecha reinicia.
    date: Date,
    /// Gasto acumulado del día, en USD.
    spent: f64,
    /// Notificación de escritorio ya enviada en el cruce actual: una por
    /// cruce del umbral, no en bucle.
    notified: bool,
    /// Último WARN emitido con el umbral superado, para el coalescing.
    last_warn: Option<Instant>,
}

/// Watchdog de presupuesto diario compartido por los handlers.
///
/// Vive detrás de un `Arc` en [`crate::proxy::AppState`]; el estado interno
/// se protege con un `Mutex` síncrono (nunca se espera dentro del lock).
pub struct BudgetWatchdog {
    /// Configuración del bloque `budget`.
    cfg: Budget,
    /// Ruta del snapshot `{date, spent_usd}`; `None` con `persist: false`.
    snapshot: Option<PathBuf>,
    /// Fuente de tiempo inyectable.
    clock: Arc<dyn Clock>,
    /// Canal de notificaciones de escritorio (para `on_exceed: notify`).
    notifier: NotifierSlot,
    /// Gauges `gateway_budget_spent_usd` / `gateway_budget_remaining_usd`.
    metrics: Arc<Metrics>,
    /// Estado del acumulador protegido por `Mutex` (secciones sin `await`).
    state: Mutex<BudgetState>,
}

impl BudgetWatchdog {
    /// Construye el watchdog con los derivados del sistema: reloj real y,
    /// con `persist` activo, snapshot en el directorio de estado (ver
    /// [`state_dir`]).
    pub fn system(cfg: Budget, notifier: NotifierSlot, metrics: Arc<Metrics>) -> Arc<Self> {
        let snapshot = if cfg.persist {
            state_dir().map(|dir| dir.join(SNAPSHOT_FILE))
        } else {
            None
        };
        Self::build(cfg, snapshot, Arc::new(SystemClock), notifier, metrics)
    }

    /// Construcción completa, con reloj y snapshot inyectables (tests).
    ///
    /// Si el snapshot existe y su fecha es hoy, el gasto acumulado se
    /// recupera (restart a mitad de día); un snapshot de otro día se ignora.
    pub(crate) fn build(
        cfg: Budget,
        snapshot: Option<PathBuf>,
        clock: Arc<dyn Clock>,
        notifier: NotifierSlot,
        metrics: Arc<Metrics>,
    ) -> Arc<Self> {
        let today = clock.today();
        if let Some(path) = &snapshot
            && let Some(parent) = path.parent()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            tracing::warn!(
                dir = %parent.display(),
                error = %err,
                "no se pudo crear el directorio de estado del presupuesto; el snapshot no persistirá"
            );
        }
        let recovered = snapshot
            .as_deref()
            .and_then(|path| load_snapshot(path, today));
        if let Some(spent) = recovered {
            // El gasto recuperado debe verse en los gauges desde el arranque,
            // no solo tras la primera petición.
            metrics.set_budget(spent);
        }
        Arc::new(Self {
            cfg,
            snapshot,
            clock,
            notifier,
            metrics,
            state: Mutex::new(BudgetState {
                date: today,
                spent: recovered.unwrap_or(0.0),
                notified: false,
                last_warn: None,
            }),
        })
    }

    /// Registra el coste de una petición atendida por proveedor remoto.
    ///
    /// Secuencia: roll de fecha (medianoche local reinicia el acumulador) →
    /// suma → snapshot (si `persist`) → gauges → reacción al cruce del
    /// umbral (WARN coalescido, notificación de escritorio).
    pub fn accumulate(&self, cost: f64) {
        let spent = {
            let mut state = self.lock();
            self.roll_if_new_day(&mut state);
            state.spent += cost;
            // El snapshot se escribe DENTRO del mutex: los escritores quedan
            // serializados y ningún `persist_snapshot` concurrente puede
            // entrelazar escritura y `rename` sobre el mismo `.tmp` (carrera
            // detectada en review: dos writers podían dejar el snapshot
            // ilegible). La escritura son ~40 bytes, así que el tramo crítico
            // apenas se alarga; los gauges y la reacción al cruce siguen
            // fuera (la notificación nunca debe sostener el lock).
            if let Some(path) = &self.snapshot {
                persist_snapshot(path, state.date, state.spent);
            }
            state.spent
        };
        self.metrics.set_budget(spent);
        self.react_if_over(spent, cost);
    }

    /// Acumula el coste del evento `request` si es contabilizable: proveedor
    /// remoto con coste conocido (ver [`countable`]). Es el punto de enganche
    /// único del proxy para la acumulación.
    pub(crate) fn accumulate_event(&self, provider: Option<&str>, cost: Option<f64>) {
        if countable(provider, cost)
            && let Some(cost) = cost
        {
            self.accumulate(cost);
        }
    }

    /// ¿Corresponde degradar (HTTP 429) ahora mismo?
    ///
    /// Solo con `on_exceed: degrade`, y solo mientras el gasto del día siga
    /// por encima del umbral: el roll de medianoche lo levanta. El roll se
    /// hace aquí también para que la primera petición tras medianoche vea el
    /// acumulador ya reiniciado (y los gauges lo reflejen) aunque nadie haya
    /// acumulado todavía.
    pub fn should_degrade(&self) -> bool {
        if self.cfg.on_exceed != OnExceed::Degrade {
            return false;
        }
        let spent = {
            let mut state = self.lock();
            self.roll_if_new_day(&mut state);
            state.spent
        };
        self.metrics.set_budget(spent);
        spent >= self.cfg.daily_usd
    }

    /// Gasto acumulado del día, en USD (sin resetear por cambio de fecha).
    pub fn spent(&self) -> f64 {
        self.lock().spent
    }

    /// Umbral diario configurado, en USD.
    pub fn daily_usd(&self) -> f64 {
        self.cfg.daily_usd
    }

    /// Reinicia el acumulador si la fecha local ya no es la del estado.
    fn roll_if_new_day(&self, state: &mut BudgetState) {
        let today = self.clock.today();
        if state.date == today {
            return;
        }
        *state = BudgetState {
            date: today,
            spent: 0.0,
            notified: false,
            last_warn: None,
        };
    }

    /// Reacción al umbral superado: WARN coalescido en el journal (siempre) y
    /// notificación de escritorio en el cruce (solo `on_exceed: notify`).
    ///
    /// Se llama fuera del lock: la notificación nunca debe sostenerlo.
    fn react_if_over(&self, spent: f64, last_cost: f64) {
        if spent < self.cfg.daily_usd {
            return;
        }
        let now = self.clock.now();
        let (warn, notify) = {
            let mut state = self.lock();
            let warn = state.last_warn.is_none_or(|last| {
                now.checked_duration_since(last)
                    .is_some_and(|elapsed| elapsed >= WARN_INTERVAL)
            });
            if warn {
                state.last_warn = Some(now);
            }
            let notify = self.cfg.on_exceed == OnExceed::Notify && !state.notified;
            if notify {
                state.notified = true;
            }
            (warn, notify)
        };
        if warn {
            tracing::warn!(
                spent_usd = spent,
                daily_usd = self.cfg.daily_usd,
                "presupuesto diario agotado: {spent:.4} USD de {:.4} USD en proveedores remotos; el reset a medianoche lo rearma",
                self.cfg.daily_usd
            );
        }
        if notify {
            self.notifier.notify(
                "llm-gateway",
                &format!(
                    "presupuesto diario agotado: {spent:.4} USD de {:.4} USD (última petición: +{last_cost:.4} USD)",
                    self.cfg.daily_usd
                ),
            );
        }
    }

    fn lock(&self) -> MutexGuard<'_, BudgetState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// ¿Debe contabilizarse en el acumulador una petición atendida así?
///
/// Solo cuentan los proveedores remotos y solo con coste conocido; la
/// inferencia local (`static`) no gasta presupuesto y un coste desconocido
/// nunca se inventa.
pub(crate) fn countable(provider: Option<&str>, cost: Option<f64>) -> bool {
    provider.is_some_and(|provider| provider != provider_name(BackendKind::Static))
        && cost.is_some()
}

/// ¿Resuelve esta ruta en primer lugar a un proveedor remoto?
///
/// El `degrade` solo bloquea las rutas cuyo **primer backend** es remoto
/// (`openrouter_free`, `openrouter_paid`, `cheaperinference`); los backends
/// `static` (inferencia local) no se degradan, de modo que una ruta con el
/// backend local delante sigue atendiendo (failover hacia lo barato).
pub fn is_remote_first(route: &Route) -> bool {
    route
        .backend
        .first()
        .is_some_and(|backend| backend.kind != BackendKind::Static)
}

/// Directorio de estado del gateway: `GATEWAY_STATE_DIR` si está definida y
/// no vacía; si no, `$XDG_STATE_HOME/llm-gateway`; si no,
/// `~/.local/state/llm-gateway`.
///
/// `GATEWAY_STATE_DIR` apunta directamente al directorio del gateway (sin
/// subdirectorio adicional); los defaults XDG añaden el subdirectorio
/// `llm-gateway` para no mezclarse con el estado de otras aplicaciones.
/// `None` solo si ni siquiera hay `HOME` (entornos sin usuario).
pub(crate) fn state_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("GATEWAY_STATE_DIR")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir));
    }
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("llm-gateway"));
    }
    std::env::var("HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join(".local/state/llm-gateway"))
}

/// Snapshot del acumulador diario, tal y como vive en disco:
/// `{"date": "YYYY-MM-DD", "spent_usd": 12.34}`.
#[derive(Debug, Serialize, Deserialize)]
struct Snapshot {
    /// Fecha local a la que pertenece el gasto (`jiff` la serializa ISO-8601).
    date: Date,
    /// Gasto acumulado del día, en USD.
    spent_usd: f64,
}

/// Lee el snapshot del disco si su fecha es `today`; si no (fichero ausente,
/// de otro día, ilegible o con gasto inválido), `None` y se parte de 0.
///
/// Nunca es un error fatal: el snapshot es una optimización de reinicio, no
/// una fuente de verdad crítica.
fn load_snapshot(path: &Path, today: Date) -> Option<f64> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "no se pudo leer el snapshot de presupuesto; se parte de 0"
            );
            return None;
        }
    };
    let snapshot: Snapshot = match serde_json::from_slice(&bytes) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "snapshot de presupuesto ilegible; se parte de 0"
            );
            return None;
        }
    };
    if snapshot.date != today {
        // Snapshot de otro día: cada día empieza en 0, sin aviso (es lo normal
        // tras un reinicio en fecha distinta).
        return None;
    }
    if !snapshot.spent_usd.is_finite() || snapshot.spent_usd < 0.0 {
        tracing::warn!(
            path = %path.display(),
            spent_usd = snapshot.spent_usd,
            "snapshot de presupuesto con gasto inválido; se parte de 0"
        );
        return None;
    }
    Some(snapshot.spent_usd)
}

/// Escribe el snapshot de forma atómica: fichero temporal + `rename`.
///
/// El nombre del temporal es fijo (`budget-snapshot.json.tmp`), así que las
/// llamadas deben llegar **serializadas**: `accumulate` lo invoca bajo el
/// mutex del estado del watchdog, que es lo que garantiza la exclusión.
///
/// Un fallo (disco lleno, permisos, directorio de estado inexistente) se
/// registra y se ignora: el watchdog sigue funcionando, solo perdería el
/// acumulador en el próximo reinicio.
fn persist_snapshot(path: &Path, date: Date, spent: f64) {
    let bytes = match serde_json::to_vec(&Snapshot {
        date,
        spent_usd: spent,
    }) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(error = %err, "snapshot de presupuesto no serializable; se omite");
            return;
        }
    };
    // `budget-snapshot.json` → `budget-snapshot.json.tmp` en el mismo
    // directorio: el `rename` es atómico en el mismo filesystem.
    let tmp = path.with_extension("json.tmp");
    if let Err(err) = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)) {
        tracing::warn!(
            path = %path.display(),
            error = %err,
            "no se pudo escribir el snapshot de presupuesto"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use serde_json::json;
    use tempfile::TempDir;
    use tracing::field::{Field, Visit};
    use tracing::{Event, Level, Subscriber};
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
    use tracing_subscriber::registry;

    use super::*;
    use crate::config::{Backend, GatewayConfig, Limits, OnExceed};
    use crate::notify::DesktopNotifier;

    // --- Dobles de test ---------------------------------------------------

    /// Reloj falso: fecha local y monótono controlados por el test.
    struct FakeClock {
        inner: StdMutex<FakeTime>,
    }

    struct FakeTime {
        date: Date,
        now: Instant,
    }

    impl FakeClock {
        /// Nace en la fecha dada, con el monótono en el instante real actual.
        fn new(date: Date) -> Self {
            Self {
                inner: StdMutex::new(FakeTime {
                    date,
                    now: Instant::now(),
                }),
            }
        }

        fn set_date(&self, date: Date) {
            self.inner.lock().expect("lock fake clock").date = date;
        }

        /// Avanza el reloj monótono sin tocar la fecha local.
        fn advance(&self, delta: Duration) {
            let mut time = self.inner.lock().expect("lock fake clock");
            time.now += delta;
        }
    }

    impl Clock for FakeClock {
        fn today(&self) -> Date {
            self.inner.lock().expect("lock fake clock").date
        }

        fn now(&self) -> Instant {
            self.inner.lock().expect("lock fake clock").now
        }
    }

    /// Doble de notificador que registra lo recibido, sin spawn.
    #[derive(Clone, Default)]
    struct FakeNotifier {
        sent: Arc<StdMutex<Vec<(String, String)>>>,
    }

    impl DesktopNotifier for FakeNotifier {
        fn notify(&self, title: &str, body: &str) {
            self.sent
                .lock()
                .expect("lock fake notifier")
                .push((title.to_owned(), body.to_owned()));
        }
    }

    // --- Helpers ----------------------------------------------------------

    /// Fecha ISO `YYYY-MM-DD` para los tests.
    fn day(text: &str) -> Date {
        text.parse().expect("fecha ISO-8601")
    }

    /// `Metrics` mínimo con el watchdog de presupuesto activo; toma el lock
    /// del gauge global como el resto de tests del repo.
    fn test_metrics(daily: f64) -> Arc<Metrics> {
        let _guard = crate::metrics::BlacklistGaugeGuard::lock();
        let config = GatewayConfig {
            route: vec![],
            observability: None,
            limits: Limits::default(),
            model_aliases: None,
            free_gate: crate::config::FreeGate::default(),
            budget: Some(Budget {
                daily_usd: daily,
                on_exceed: OnExceed::Log,
                persist: false,
            }),
            notificaciones: None,
        };
        Arc::new(Metrics::new(&config))
    }

    /// Watchdog de test: reloj falso, snapshot opcional y notificador falso.
    fn watchdog(
        daily: f64,
        on_exceed: OnExceed,
        snapshot: Option<&TempDir>,
        clock: Arc<dyn Clock>,
        notifier: &NotifierSlot,
    ) -> Arc<BudgetWatchdog> {
        BudgetWatchdog::build(
            Budget {
                daily_usd: daily,
                on_exceed,
                persist: snapshot.is_some(),
            },
            snapshot.map(|dir| dir.path().join(SNAPSHOT_FILE)),
            clock,
            notifier.clone(),
            test_metrics(daily),
        )
    }

    /// Captura los logs `WARN` emitidos dentro del closure con un suscriptor
    /// local al hilo (sin tocar el suscriptor global del proceso).
    fn capture_warns(f: impl FnOnce()) -> Vec<String> {
        /// Visitante que retiene el mensaje del evento.
        struct MessageVisitor(String);

        impl Visit for MessageVisitor {
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }

        struct WarnLayer(Arc<StdMutex<Vec<String>>>);

        impl<S: Subscriber> Layer<S> for WarnLayer {
            fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
                if event.metadata().level() != &Level::WARN {
                    return;
                }
                let mut visitor = MessageVisitor(String::new());
                event.record(&mut visitor);
                self.0.lock().expect("lock warn capture").push(visitor.0);
            }
        }

        let messages = Arc::new(StdMutex::new(Vec::new()));
        let subscriber = registry().with(WarnLayer(Arc::clone(&messages)));
        let guard = tracing::subscriber::set_default(subscriber);
        f();
        drop(guard);
        messages.lock().expect("lock warn capture").clone()
    }

    // --- Escenarios -------------------------------------------------------

    /// Scenario «petición remota suma al acumulador»: el coste conocido de
    /// una petición remota incrementa el gasto del día.
    #[test]
    fn accumulate_sums_remote_cost() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(5.0, OnExceed::Log, None, clock, &NotifierSlot::default());

        watchdog.accumulate(0.0009);
        assert!(
            (watchdog.spent() - 0.0009).abs() < 1e-9,
            "{}",
            watchdog.spent()
        );
    }

    /// Scenario «reset a medianoche»: al cruzar el día local el acumulador
    /// empieza desde 0.
    #[test]
    fn midnight_reset_starts_from_zero() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(
            5.0,
            OnExceed::Log,
            None,
            clock.clone(),
            &NotifierSlot::default(),
        );

        watchdog.accumulate(3.2);
        clock.set_date(day("2026-12-08"));
        watchdog.accumulate(0.5);
        assert!(
            (watchdog.spent() - 0.5).abs() < 1e-9,
            "{}",
            watchdog.spent()
        );
    }

    /// Scenario «restart a mitad de día»: el snapshot de hoy se recupera al
    /// reconstruir el watchdog.
    #[test]
    fn snapshot_recovers_when_snapshot_date_is_today() {
        let dir = TempDir::new().expect("tempdir");
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let first = watchdog(
            5.0,
            OnExceed::Log,
            Some(&dir),
            clock.clone(),
            &NotifierSlot::default(),
        );
        first.accumulate(3.2);

        let second = watchdog(
            5.0,
            OnExceed::Log,
            Some(&dir),
            clock,
            &NotifierSlot::default(),
        );
        assert!((second.spent() - 3.2).abs() < 1e-9, "{}", second.spent());
    }

    /// El snapshot de una fecha pasada no se recupera: cada día empieza en 0.
    #[test]
    fn snapshot_ignores_stale_date() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join(SNAPSHOT_FILE);
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({"date": "2026-12-06", "spent_usd": 9.9}))
                .expect("snapshot de test"),
        )
        .expect("escribir snapshot");

        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(
            5.0,
            OnExceed::Log,
            Some(&dir),
            clock,
            &NotifierSlot::default(),
        );
        assert!(watchdog.spent().abs() < 1e-9, "{}", watchdog.spent());
    }

    /// Carrera de escritores sobre el snapshot: acumulaciones concurrentes no
    /// corrompen el fichero ni dejan temporales huérfanos, y el valor final
    /// es el total acumulado (el mutex del estado serializa los `rename`, y
    /// el último siempre refleja el acumulador más reciente).
    #[test]
    fn snapshot_survives_concurrent_accumulation() {
        let dir = TempDir::new().expect("tempdir");
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        // Umbral alto: ninguna acumulación del test cruza el umbral y no hay
        // reacciones (WARN/notificación) que ensucien la observación.
        let watchdog = watchdog(
            1_000.0,
            OnExceed::Log,
            Some(&dir),
            clock,
            &NotifierSlot::default(),
        );

        const THREADS: usize = 8;
        const EACH: usize = 50;
        const COST: f64 = 0.0036;
        let mut handles = Vec::new();
        for _ in 0..THREADS {
            let watchdog = Arc::clone(&watchdog);
            handles.push(std::thread::spawn(move || {
                for _ in 0..EACH {
                    watchdog.accumulate(COST);
                }
            }));
        }
        for handle in handles {
            handle.join().expect("hilo de acumulación");
        }

        let bytes = std::fs::read(dir.path().join(SNAPSHOT_FILE)).expect("leer el snapshot final");
        let snapshot: Snapshot = serde_json::from_slice(&bytes).expect("snapshot JSON íntegro");
        let expected = (THREADS * EACH) as f64 * COST;
        assert!(
            (snapshot.spent_usd - expected).abs() < 1e-9,
            "el snapshot final debe ser el total acumulado: {} ≠ {expected}",
            snapshot.spent_usd
        );
        assert_eq!(snapshot.date, day("2026-12-07"));
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("leer tempdir")
            .collect();
        assert_eq!(
            leftovers.len(),
            1,
            "solo el snapshot, sin temporales huérfanos: {leftovers:?}"
        );
    }

    /// Con `persist: true` el snapshot se escribe; con `persist: false`, no
    /// queda fichero alguno.
    #[test]
    fn persist_enabled_writes_snapshot_and_disabled_writes_none() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));

        let enabled_dir = TempDir::new().expect("tempdir");
        let enabled = watchdog(
            5.0,
            OnExceed::Log,
            Some(&enabled_dir),
            clock.clone(),
            &NotifierSlot::default(),
        );
        enabled.accumulate(1.0);
        assert!(
            enabled_dir.path().join(SNAPSHOT_FILE).exists(),
            "persist: true debe escribir el snapshot"
        );

        let disabled_dir = TempDir::new().expect("tempdir");
        let disabled = watchdog(5.0, OnExceed::Log, None, clock, &NotifierSlot::default());
        disabled.accumulate(1.0);
        let leftovers: Vec<_> = std::fs::read_dir(disabled_dir.path())
            .expect("leer tempdir")
            .collect();
        assert!(
            leftovers.is_empty(),
            "persist: false no debe escribir nada: {leftovers:?}"
        );
    }

    /// `on_exceed: notify`: una única notificación de escritorio por cruce
    /// del umbral; los cruces posteriores (tras el reset diario) vuelven a
    /// notificar.
    #[test]
    fn crossing_notifies_once_per_crossing() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let fake = FakeNotifier::default();
        let slot = NotifierSlot::default();
        slot.install(Arc::new(fake.clone()));
        let watchdog = watchdog(5.0, OnExceed::Notify, None, clock.clone(), &slot);

        watchdog.accumulate(3.0);
        assert!(fake.sent.lock().expect("lock").is_empty(), "aún no cruza");

        watchdog.accumulate(2.5); // 5.5 >= 5.0: cruce
        assert_eq!(fake.sent.lock().expect("lock").len(), 1, "una por cruce");

        watchdog.accumulate(1.0); // ya superado: sin nueva notificación
        assert_eq!(fake.sent.lock().expect("lock").len(), 1, "no en bucle");

        clock.set_date(day("2026-12-08")); // el reset rearma el cruce
        watchdog.accumulate(6.0);
        assert_eq!(
            fake.sent.lock().expect("lock").len(),
            2,
            "nuevo cruce, nuevo aviso"
        );
    }

    /// El WARN del journal es coalescido: uno al cruzar y como máximo uno
    /// cada 60 s mientras siga superado el umbral.
    #[test]
    fn warn_is_coalesced_every_60s() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(
            5.0,
            OnExceed::Log,
            None,
            clock.clone(),
            &NotifierSlot::default(),
        );

        let first = capture_warns(|| watchdog.accumulate(6.0));
        assert_eq!(count_budget_warns(&first), 1, "{first:?}");

        let repeated = capture_warns(|| watchdog.accumulate(1.0));
        assert_eq!(count_budget_warns(&repeated), 0, "{repeated:?}");

        clock.advance(WARN_INTERVAL + Duration::from_secs(1));
        let later = capture_warns(|| watchdog.accumulate(0.5));
        assert_eq!(count_budget_warns(&later), 1, "{later:?}");
    }

    /// `on_exceed: notify` es aditivo: notificación de escritorio **y** WARN
    /// en el journal en el mismo cruce.
    #[test]
    fn notify_mode_also_warns_in_journal() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let fake = FakeNotifier::default();
        let slot = NotifierSlot::default();
        slot.install(Arc::new(fake.clone()));
        let watchdog = watchdog(5.0, OnExceed::Notify, None, clock, &slot);

        let warns = capture_warns(|| watchdog.accumulate(6.0));
        assert_eq!(count_budget_warns(&warns), 1, "{warns:?}");
        assert_eq!(fake.sent.lock().expect("lock").len(), 1);
    }

    /// `on_exceed: degrade`: `should_degrade` solo es cierto con el umbral
    /// superado (y con `degrade` configurado).
    #[test]
    fn degrade_blocks_only_after_threshold() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(
            5.0,
            OnExceed::Degrade,
            None,
            clock,
            &NotifierSlot::default(),
        );

        assert!(!watchdog.should_degrade(), "aún dentro del presupuesto");
        watchdog.accumulate(3.0);
        assert!(!watchdog.should_degrade(), "3.0 < 5.0");
        watchdog.accumulate(2.5);
        assert!(watchdog.should_degrade(), "5.5 >= 5.0");
    }

    /// Con `on_exceed: log` el watchdog nunca degrada, aunque el gasto
    /// supere el umbral.
    #[test]
    fn log_mode_never_degrades() {
        let clock = Arc::new(FakeClock::new(day("2026-12-07")));
        let watchdog = watchdog(5.0, OnExceed::Log, None, clock, &NotifierSlot::default());
        watchdog.accumulate(9.9);
        assert!(!watchdog.should_degrade());
    }

    /// Solo las peticiones remotas con coste conocido cuentan; la inferencia
    /// local (`static`) y el coste desconocido no.
    #[test]
    fn only_remote_requests_with_known_cost_count() {
        let remote = provider_name(BackendKind::OpenrouterPaid);
        let local = provider_name(BackendKind::Static);
        assert!(countable(Some(remote), Some(0.0009)));
        assert!(!countable(Some(local), Some(0.0009)), "local no cuenta");
        assert!(
            !countable(Some(remote), None),
            "coste desconocido no cuenta"
        );
        assert!(!countable(None, Some(0.0009)), "sin proveedor no cuenta");
    }

    /// El `degrade` solo bloquea rutas cuyo primer backend es remoto.
    #[test]
    fn only_remote_first_routes_are_degradable() {
        let route = |kind| Route {
            name: "code".to_owned(),
            backend: vec![Backend {
                kind,
                cost_markup: None,
                base_url: "http://localhost:11434/v1".to_owned(),
                model: Some("qwen2.5:7b-instruct".to_owned()),
                api_key_env: None,
                timeout_ms: None,
                profile: None,
                discovery: None,
                warmup: None,
            }],
        };
        assert!(is_remote_first(&route(BackendKind::OpenrouterFree)));
        assert!(is_remote_first(&route(BackendKind::OpenrouterPaid)));
        assert!(is_remote_first(&route(BackendKind::CheaperInference)));
        assert!(
            !is_remote_first(&route(BackendKind::Static)),
            "local no se degrada"
        );
    }

    /// Cuenta los WARNs del watchdog de presupuesto en los logs capturados.
    fn count_budget_warns(messages: &[String]) -> usize {
        messages
            .iter()
            .filter(|message| message.contains("presupuesto"))
            .count()
    }
}

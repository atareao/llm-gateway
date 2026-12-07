//! Blacklist persistente de modelos (change `add-dynamic-free-gate`, issue
//! #83).
//!
//! Registro **en disco** de modelos que declaran una capacidad y fallan en
//! runtime (p. ej. una petición que exige `tool_use` recibe un `2xx` sin
//! `tool_calls`). La clave es `proveedor + modelo`; no hay caducidad: la
//! limpieza es manual (borrar la entrada del fichero).
//!
//! Es **independiente** de la blacklist transitoria por cooldown
//! ([`crate::discovery::Blacklist`], 429/5xx): esa sigue siendo en memoria,
//! con caducidad, y no escribe nada a disco.
//!
//! El fichero vive en el directorio de estado del gateway
//! ([`crate::budget::state_dir`]): `persistent-model-blacklist.json`. La
//! escritura es atómica (fichero temporal + `rename`), como el snapshot del
//! presupuesto. Un fallo de E/S se registra y no bloquea el tráfico: la
//! blacklist persistente es una optimización de memoria, no una fuente de
//! verdad crítica.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crate::metrics::Metrics;

/// Nombre del fichero de estado dentro del directorio de estado del gateway
/// ([`crate::budget::state_dir`]).
pub const BLACKLIST_FILE: &str = "persistent-model-blacklist.json";

// Fase RED: las firmas públicas existen para tipar los tests; la
// implementación llega en GREEN.

/// Blacklist persistente global de modelos, en disco.
pub struct PersistentBlacklist {
    /// Ruta del fichero de estado; `None` ⇒ solo memoria (sin persistencia).
    path: Option<PathBuf>,
    /// Entradas vivas, clave `(proveedor, modelo)`.
    entries: RwLock<HashMap<(String, String), Entry>>,
    #[allow(dead_code)]
    metrics: Arc<Metrics>,
}

/// Entrada de la blacklist persistente, tal y como vive en el fichero.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// Proveedor del modelo (`provider_name` del backend).
    pub provider: String,
    /// Identificador del modelo en el proveedor.
    pub model: String,
    /// Motivo de la marca (p. ej. `no_tool_call`).
    pub reason: String,
    /// Momento de la marca, en ms epoch.
    pub marked_at_ms: u64,
}

impl PersistentBlacklist {
    /// Abre (o crea) la blacklist persistente en `path`; `None` ⇒ memoria.
    ///
    /// Carga las entradas existentes del fichero; un fichero ilegible se
    /// registra y se arranca vacío (nunca es un error fatal).
    pub fn open(path: Option<PathBuf>, metrics: Arc<Metrics>) -> Arc<Self> {
        todo!("GREEN: carga desde disco")
    }

    /// Marca `(proveedor, modelo)` con un `reason` y persiste a disco.
    ///
    /// Marcar de nuevo un modelo ya presente actualiza el motivo y el
    /// instante, sin duplicar la entrada.
    pub fn mark(&self, provider: &str, model: &str, reason: &str) {
        todo!("GREEN: marca + persistencia")
    }

    /// `true` si `(proveedor, modelo)` está en la blacklist persistente.
    pub fn is_blocked(&self, provider: &str, model: &str) -> bool {
        todo!("GREEN: consulta")
    }

    /// Número de entradas vivas.
    pub fn len(&self) -> usize {
        todo!("GREEN: tamaño")
    }

    /// `true` si no hay entradas.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Devuelve los ids de `ids` que **no** están en la blacklist persistente
    /// para `proveedor`, conservando el orden.
    pub fn retain_eligible(&self, provider: &str, ids: &[String]) -> Vec<String> {
        todo!("GREEN: filtro")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use crate::config::{GatewayConfig, Limits};

    /// `Metrics` mínimo para los tests; toma el lock del gauge global como el
    /// resto de tests del repo.
    fn test_metrics() -> Arc<Metrics> {
        let _guard = crate::metrics::BlacklistGaugeGuard::lock();
        let config = GatewayConfig {
            route: vec![],
            observability: None,
            limits: Limits::default(),
            model_aliases: None,
            free_gate: crate::config::FreeGate::default(),
            budget: None,
            notificaciones: None,
        };
        Arc::new(Metrics::new(&config))
    }

    /// Abre la blacklist persistente sobre `dir`; `None` ⇒ solo memoria.
    fn open_in(dir: Option<&TempDir>) -> Arc<PersistentBlacklist> {
        PersistentBlacklist::open(
            dir.map(|dir| dir.path().join(BLACKLIST_FILE)),
            test_metrics(),
        )
    }

    /// Entradas del fichero de estado, tal y como quedaron escritas.
    fn file_entries(dir: &TempDir) -> Vec<Entry> {
        let bytes = std::fs::read(dir.path().join(BLACKLIST_FILE)).expect("leer la blacklist");
        serde_json::from_slice(&bytes).expect("blacklist JSON válida")
    }

    /// Scenario «modelo marcado por capacidad incumplida» + «exclusión
    /// persistente tras reinicio»: `mark` bloquea al modelo por clave
    /// proveedor+modelo y la marca se recupera del disco al reabrir.
    #[test]
    fn mark_blocks_model_and_survives_reopen() {
        let dir = TempDir::new().expect("tempdir");
        let first = open_in(Some(&dir));
        assert!(first.is_empty());

        first.mark("openrouter", "vendor/model-a:free", "no_tool_call");
        assert!(first.is_blocked("openrouter", "vendor/model-a:free"));
        assert_eq!(first.len(), 1);

        // Reinicio: una instancia nueva sobre el mismo directorio carga la
        // marca del disco y sigue excluyendo al modelo.
        let second = open_in(Some(&dir));
        assert!(
            second.is_blocked("openrouter", "vendor/model-a:free"),
            "la exclusión debe sobrevivir al reinicio"
        );
        assert_eq!(second.len(), 1);

        let entries = file_entries(&dir);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].provider, "openrouter");
        assert_eq!(entries[0].model, "vendor/model-a:free");
        assert_eq!(entries[0].reason, "no_tool_call");
        assert!(entries[0].marked_at_ms > 0, "{entries:?}");
    }

    /// Re-marcar un modelo ya presente actualiza motivo e instante sin
    /// duplicar la entrada (ni en memoria ni en disco).
    #[test]
    fn remarking_updates_entry_without_duplicating() {
        let dir = TempDir::new().expect("tempdir");
        let blacklist = open_in(Some(&dir));

        blacklist.mark("openrouter", "m/a", "no_tool_call");
        let first_marked_at = file_entries(&dir)[0].marked_at_ms;
        blacklist.mark("openrouter", "m/a", "no_tool_call");

        assert_eq!(blacklist.len(), 1, "re-marcar no duplica");
        let entries = file_entries(&dir);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].reason, "no_tool_call");
        assert!(
            entries[0].marked_at_ms >= first_marked_at,
            "el instante se actualiza: {entries:?}"
        );
    }

    /// La exclusión es por clave `proveedor + modelo`: el mismo id bloqueado
    /// para un proveedor sigue elegible para otro, y el orden se conserva.
    #[test]
    fn retain_eligible_filters_by_provider_and_keeps_order() {
        let dir = TempDir::new().expect("tempdir");
        let blacklist = open_in(Some(&dir));
        blacklist.mark("openrouter", "m/a", "no_tool_call");
        blacklist.mark("cheaperinference", "m/c", "no_tool_call");

        assert_eq!(
            blacklist.retain_eligible(
                "openrouter",
                &["m/a".to_owned(), "m/b".to_owned(), "m/c".to_owned()]
            ),
            vec!["m/b".to_owned(), "m/c".to_owned()],
            "solo la entrada del mismo proveedor excluye"
        );
        assert_eq!(
            blacklist.retain_eligible("cheaperinference", &["m/a".to_owned(), "m/c".to_owned()]),
            vec!["m/a".to_owned()],
        );
        assert_eq!(
            blacklist.retain_eligible("openrouter", &[]),
            Vec::<String>::new(),
        );
    }

    /// Sin ruta (`None`) la blacklist vive solo en memoria: bloquea y no deja
    /// fichero alguno, y una instancia nueva arranca vacía.
    #[test]
    fn open_without_path_blocks_in_memory_and_persists_nothing() {
        let blacklist = open_in(None);
        blacklist.mark("openrouter", "m/a", "no_tool_call");
        assert!(blacklist.is_blocked("openrouter", "m/a"));
        assert_eq!(blacklist.len(), 1);

        let fresh = open_in(None);
        assert!(fresh.is_empty(), "sin fichero no hay nada que cargar");
    }

    /// Un fichero ilegible no es un error fatal: se arranca vacío y la
    /// siguiente marca repara el fichero.
    #[test]
    fn corrupt_file_starts_empty_and_recovers_on_next_mark() {
        let dir = TempDir::new().expect("tempdir");
        let path = dir.path().join(BLACKLIST_FILE);
        std::fs::write(&path, b"{ esto no es json").expect("escribir basura");

        let blacklist = open_in(Some(&dir));
        assert!(blacklist.is_empty(), "fichero ilegible ⇒ arranque vacío");

        blacklist.mark("openrouter", "m/a", "no_tool_call");
        let entries = file_entries(&dir);
        assert_eq!(entries.len(), 1, "la marca repara el fichero: {entries:?}");
    }

    /// Sin fichero previo se arranca vacío y el fichero solo se crea al
    /// marcar (la apertura no escribe en disco).
    #[test]
    fn missing_file_starts_empty_without_creating_it() {
        let dir = TempDir::new().expect("tempdir");
        let blacklist = open_in(Some(&dir));
        assert!(blacklist.is_empty());
        assert!(
            !dir.path().join(BLACKLIST_FILE).exists(),
            "la apertura no debe crear el fichero"
        );
    }

    /// Scenario «cooldown transitorio no persiste»: la blacklist transitoria
    /// por cooldown (`discovery::Blacklist`) no escribe en la persistente ni
    /// en su fichero.
    #[test]
    fn transient_cooldown_never_reaches_the_persistent_blacklist() {
        let dir = TempDir::new().expect("tempdir");
        let persistent = open_in(Some(&dir));
        let transient = crate::discovery::Blacklist::new(test_metrics());

        transient.mark("m/a", Duration::from_secs(60));
        assert!(
            transient.is_blocked("m/a"),
            "cooldown activo en la transitoria"
        );
        assert!(
            !persistent.is_blocked("openrouter", "m/a"),
            "el cooldown transitorio no marca en la persistente"
        );
        assert!(persistent.is_empty());
        assert!(
            !dir.path().join(BLACKLIST_FILE).exists(),
            "el cooldown transitorio no debe escribir a disco"
        );
    }
}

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

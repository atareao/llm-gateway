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

use std::sync::{Arc, RwLock};

/// Notificador de escritorio.
///
/// [`DesktopNotifier::notify`] devuelve inmediatamente: el envío real ocurre
/// en background, sin añadir latencia a la petición que lo origina.
pub trait DesktopNotifier: Send + Sync {
    /// Envía la notificación en background. Nunca bloquea ni propaga error.
    fn notify(&self, title: &str, body: &str);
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
        let notifier = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(notifier) = notifier {
            notifier.notify(title, body);
        }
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
}

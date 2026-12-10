//! Détection de la fenêtre active (backends par compositeur).
//!
//! Un backend signale chaque fenêtre active au démon :
//! - soit depuis le compositeur, par l'appel D-Bus `WindowActivated` (KWin : script chargé
//!   par [`kwin::Kwin`]) ;
//! - soit par le canal [`WindowSender`] (backends futurs qui lisent eux-mêmes un socket :
//!   Hyprland, Sway, X11…).
//!
//! Ajouter un backend : un module qui implémente [`WindowWatcher`] + une entrée dans
//! [`backends`].

pub mod kwin;

use std::future::Future;
use std::pin::Pin;

use addr_core::WindowInfo;
use tokio::sync::mpsc;

/// Future renvoyée par les méthodes de [`WindowWatcher`] (trait utilisable en `dyn`).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Canal par lequel un backend peut signaler la fenêtre active.
pub type WindowSender = mpsc::UnboundedSender<WindowInfo>;

/// Source de la fenêtre active.
pub trait WindowWatcher: Send {
    /// Nom court (`kwin`), exposé par la propriété D-Bus `WindowBackend`.
    fn name(&self) -> &'static str;

    /// Vrai si ce backend convient à la session (compositeur présent ou annoncé).
    fn detect<'a>(&'a self, conn: &'a zbus::Connection) -> BoxFuture<'a, bool>;

    /// Démarre la surveillance sans bloquer (tâches de fond sur le runtime du démon).
    fn start<'a>(
        &'a mut self,
        conn: &'a zbus::Connection,
        events: WindowSender,
    ) -> BoxFuture<'a, anyhow::Result<()>>;

    /// Arrête la surveillance et nettoie (script retiré du compositeur…).
    fn stop(&mut self) -> BoxFuture<'_, ()>;
}

/// Registre des backends, par ordre de préférence.
pub fn backends() -> Vec<Box<dyn WindowWatcher>> {
    vec![Box::new(kwin::Kwin::default())]
}

/// Démarre le premier backend qui convient à la session ; `None` si aucun.
pub async fn start(
    conn: &zbus::Connection,
    events: &WindowSender,
) -> Option<Box<dyn WindowWatcher>> {
    for mut backend in backends() {
        if !backend.detect(conn).await {
            continue;
        }
        match backend.start(conn, events.clone()).await {
            Ok(()) => {
                log::info!("détection de fenêtre : {}", backend.name());
                return Some(backend);
            }
            Err(e) => log::warn!("détection de fenêtre {} : {e:#}", backend.name()),
        }
    }
    log::info!("détection de fenêtre indisponible (aucun backend pour cette session)");
    None
}

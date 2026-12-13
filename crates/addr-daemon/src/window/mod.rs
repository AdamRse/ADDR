//! Détection de la fenêtre active (backends par compositeur).
//!
//! Un backend signale chaque fenêtre active au démon :
//! - soit depuis le compositeur, par l'appel D-Bus `WindowActivated` (KWin : script chargé
//!   par [`kwin::Kwin`] ; GNOME : extension activée par [`gnome::Gnome`]) ;
//! - soit par le canal [`WindowSender`] (backends qui lisent eux-mêmes un socket :
//!   [`hyprland::Hyprland`], [`sway::Sway`]).
//!
//! Le démon démarre souvent avant le compositeur (ouverture de session) : sans backend au
//! démarrage, [`wait_and_start`] attend l'apparition d'un socket Wayland pour réessayer.
//!
//! Ajouter un backend : un module qui implémente [`WindowWatcher`] + une entrée dans
//! [`backends`].

pub mod gnome;
pub mod hyprland;
pub mod kwin;
pub mod sway;
mod wait;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use addr_core::WindowInfo;
use tokio::sync::mpsc;

pub use wait::wait_and_start;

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
    vec![
        Box::new(kwin::Kwin::default()),
        Box::new(gnome::Gnome),
        Box::new(hyprland::Hyprland::default()),
        Box::new(sway::Sway::default()),
    ]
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
    None
}

/// Vrai si `XDG_CURRENT_DESKTOP` contient `desktop` (liste séparée par `:`, casse ignorée).
fn desktop_is(desktop: &str) -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case(desktop)))
}

/// Dossier d'exécution de l'utilisateur (`$XDG_RUNTIME_DIR`), où les compositeurs créent
/// leurs sockets.
fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
}

/// Entrée la plus récente de `dir` qui satisfait `keep` (instance la plus récente d'un
/// compositeur ; les sockets d'une instance arrêtée restent parfois sur le disque).
fn newest(dir: &Path, keep: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| keep(p))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

/// Envoie la fenêtre active au démon en sautant les répétitions (changement de titre…).
struct Reporter {
    events: WindowSender,
    last: Option<WindowInfo>,
}

impl Reporter {
    fn new(events: WindowSender) -> Self {
        Self { events, last: None }
    }

    /// Signale `window` si elle diffère de la précédente ; faux si le démon s'arrête.
    fn report(&mut self, window: WindowInfo) -> bool {
        if self.last.as_ref() == Some(&window) {
            return true;
        }
        self.last = Some(window.clone());
        self.events.send(window).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reporter_skips_repeats() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut r = Reporter::new(tx);
        let a = WindowInfo {
            class: "a".into(),
            name: "a".into(),
        };
        assert!(r.report(a.clone()));
        assert!(r.report(a.clone()));
        assert!(r.report(WindowInfo::default()));
        assert_eq!(rx.try_recv().ok(), Some(a));
        assert_eq!(rx.try_recv().ok(), Some(WindowInfo::default()));
        assert!(rx.try_recv().is_err());
        drop(rx);
        assert!(!r.report(WindowInfo {
            class: "b".into(),
            name: "b".into(),
        }));
    }
}

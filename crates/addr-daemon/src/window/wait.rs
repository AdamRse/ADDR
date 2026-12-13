//! Attente du compositeur quand le démon démarre avant lui (ouverture de session).
//!
//! Surveille par inotify la création des sockets dans `$XDG_RUNTIME_DIR` (`wayland-N`,
//! `hypr`, `sway-ipc.*`) : c'est un événement, pas du polling. Après chaque création, la
//! détection est retentée quelques fois, le temps que le compositeur finisse de démarrer
//! (nom D-Bus, socket d'IPC).

use std::ffi::OsStr;
use std::pin::Pin;
use std::time::Duration;

use inotify::{Inotify, WatchMask};
use zbus::export::futures_core::Stream;

use super::{WindowSender, WindowWatcher};

/// Essais de détection après la création d'un socket.
const TRIES: u32 = 5;
/// Délai avant chaque essai.
const RETRY: Duration = Duration::from_secs(1);

/// Attend qu'un compositeur apparaisse puis démarre son backend ; `None` si l'attente est
/// impossible (`$XDG_RUNTIME_DIR` absent, erreur inotify).
pub async fn wait_and_start(
    conn: zbus::Connection,
    events: WindowSender,
) -> Option<Box<dyn WindowWatcher>> {
    let dir = super::runtime_dir()?;
    let mut stream = match Inotify::init().and_then(|i| {
        i.watches().add(&dir, WatchMask::CREATE)?;
        i.into_event_stream([0u8; 1024])
    }) {
        Ok(s) => s,
        Err(e) => {
            log::warn!(
                "détection de fenêtre : surveillance de {} : {e}",
                dir.display()
            );
            return None;
        }
    };
    log::info!("détection de fenêtre : en attente du compositeur");
    loop {
        let event = std::future::poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)).await?;
        let event = match event {
            Ok(e) => e,
            Err(e) => {
                log::warn!("détection de fenêtre : inotify : {e}");
                return None;
            }
        };
        if !event
            .name
            .as_deref()
            .and_then(OsStr::to_str)
            .is_some_and(is_compositor_socket)
        {
            continue;
        }
        for _ in 0..TRIES {
            tokio::time::sleep(RETRY).await;
            if let Some(w) = super::start(&conn, &events).await {
                return Some(w);
            }
        }
    }
}

/// Vrai pour un fichier créé par un compositeur au démarrage.
fn is_compositor_socket(name: &str) -> bool {
    (name.starts_with("wayland-") && !name.ends_with(".lock"))
        || name.starts_with("sway-ipc.")
        || name == "hypr"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositor_sockets() {
        assert!(is_compositor_socket("wayland-0"));
        assert!(is_compositor_socket("sway-ipc.1000.42.sock"));
        assert!(is_compositor_socket("hypr"));
        assert!(!is_compositor_socket("wayland-0.lock"));
        assert!(!is_compositor_socket("pulse"));
    }
}

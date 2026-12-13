//! Backend Hyprland : socket d'événements `.socket2.sock`.
//!
//! Hyprland écrit une ligne `EVENT>>DONNÉES` par événement ; `activewindow>>classe,titre`
//! signale chaque changement de focus (`activewindow>>,` : aucune fenêtre). La fenêtre active
//! au démarrage est demandée une fois sur `.socket.sock` (`j/activewindow`). Instance : celle
//! de `$HYPRLAND_INSTANCE_SIGNATURE`, sinon la plus récente de `$XDG_RUNTIME_DIR/hypr`
//! (démon lancé avant Hyprland, sans sa variable d'environnement).

use std::path::{Path, PathBuf};
use std::time::Duration;

use addr_core::WindowInfo;
use anyhow::Context;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::task::JoinHandle;

use super::{BoxFuture, Reporter, WindowSender, WindowWatcher};

/// Socket des événements.
const EVENTS: &str = ".socket2.sock";
/// Socket des requêtes.
const REQUESTS: &str = ".socket.sock";
/// Délai maximal de la requête initiale.
const QUERY_TIMEOUT: Duration = Duration::from_secs(1);

/// Backend Hyprland.
#[derive(Default)]
pub struct Hyprland {
    task: Option<JoinHandle<()>>,
}

impl WindowWatcher for Hyprland {
    fn name(&self) -> &'static str {
        "hyprland"
    }

    fn detect<'a>(&'a self, _conn: &'a zbus::Connection) -> BoxFuture<'a, bool> {
        Box::pin(async { instance_dir().is_some() })
    }

    fn start<'a>(
        &'a mut self,
        _conn: &'a zbus::Connection,
        events: WindowSender,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let dir = instance_dir().context("socket Hyprland introuvable")?;
            // Abonnement avant la requête : aucun changement de focus n'est manqué.
            let stream = UnixStream::connect(dir.join(EVENTS))
                .await
                .with_context(|| format!("{}", dir.join(EVENTS).display()))?;
            let mut reporter = Reporter::new(events);
            match tokio::time::timeout(QUERY_TIMEOUT, active_window(&dir)).await {
                Ok(Ok(w)) => {
                    reporter.report(w);
                }
                Ok(Err(e)) => log::warn!("Hyprland : fenêtre active : {e}"),
                Err(_) => log::warn!("Hyprland : fenêtre active : pas de réponse"),
            }
            self.task = Some(tokio::spawn(run(BufReader::new(stream), reporter)));
            Ok(())
        })
    }

    fn stop(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(task) = self.task.take() {
                task.abort();
            }
        })
    }
}

/// Dossier de l'instance Hyprland en cours (contient ses sockets).
fn instance_dir() -> Option<PathBuf> {
    let hypr = super::runtime_dir()?.join("hypr");
    let has_events = |d: &Path| d.join(EVENTS).exists();
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")
        .map(|sig| hypr.join(sig))
        .filter(|d| has_events(d))
        .or_else(|| super::newest(&hypr, has_events))
}

/// Lit les événements jusqu'à l'arrêt de Hyprland ou du démon.
async fn run(mut events: impl AsyncBufRead + Unpin, mut reporter: Reporter) {
    let mut line = String::new();
    loop {
        line.clear();
        match events.read_line(&mut line).await {
            Ok(0) => {
                log::info!("Hyprland : socket d'événements fermé");
                return;
            }
            Ok(_) => {
                if let Some(w) = parse_event(line.trim_end_matches('\n'))
                    && !reporter.report(w)
                {
                    return;
                }
            }
            Err(e) => {
                log::warn!("Hyprland : {e}");
                return;
            }
        }
    }
}

/// Fenêtre signalée par une ligne d'événement ; `None` pour les autres événements.
fn parse_event(line: &str) -> Option<WindowInfo> {
    let data = line.strip_prefix("activewindow>>")?;
    // Le titre peut contenir des virgules, pas la classe.
    let class = data.split_once(',').map_or(data, |(class, _)| class);
    Some(window(class))
}

/// Demande la fenêtre active (`j/activewindow` : JSON, `{}` si aucune).
async fn active_window(dir: &Path) -> anyhow::Result<WindowInfo> {
    let mut stream = UnixStream::connect(dir.join(REQUESTS)).await?;
    stream.write_all(b"j/activewindow").await?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).await?;
    let json: serde_json::Value = serde_json::from_slice(&reply)?;
    Ok(window(json["class"].as_str().unwrap_or_default()))
}

/// Hyprland ne donne que la classe (`app_id` sous Wayland) : elle sert aussi de nom.
fn window(class: &str) -> WindowInfo {
    WindowInfo {
        class: class.to_owned(),
        name: class.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[test]
    fn parses_active_window_events() {
        assert_eq!(parse_event("activewindow>>foot,a, b"), Some(window("foot")));
        assert_eq!(parse_event("activewindow>>,"), Some(WindowInfo::default()));
        assert_eq!(parse_event("activewindowv2>>55d0"), None);
        assert_eq!(parse_event("workspace>>2"), None);
    }

    #[tokio::test]
    async fn reads_events_until_closed() {
        let stream = b"workspace>>1\nactivewindow>>cs2,Counter,Strike\nactivewindow>>cs2,x\nactivewindow>>,\n";
        let (tx, mut rx) = mpsc::unbounded_channel();
        run(&stream[..], Reporter::new(tx)).await;
        assert_eq!(rx.recv().await, Some(window("cs2")));
        assert_eq!(rx.recv().await, Some(WindowInfo::default()));
        assert_eq!(rx.recv().await, None);
    }
}

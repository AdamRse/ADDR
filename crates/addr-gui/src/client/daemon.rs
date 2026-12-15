//! Démarrage, arrêt et redémarrage du service `addrd`, et version de l'interface.

use std::pin::Pin;
use std::time::Duration;

use super::{Bus, Client, ErrorKind, Notice, Session, Update};

/// Délai au-delà duquel un démarrage du démon sans réponse est considéré comme raté.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Unité systemd utilisateur du démon.
const DAEMON_UNIT: &str = "addrd.service";

/// Échéance d'une opération en cours sur le service.
pub(super) type Deadline = Option<Pin<Box<tokio::time::Sleep>>>;

/// Opérations en cours sur le service : échéances, et propriétaire du nom D-Bus avant la
/// demande de redémarrage.
#[derive(Default)]
pub(super) struct Pending {
    pub start: Deadline,
    pub restart: Deadline,
    pub restart_from: Option<String>,
    pub stop: Deadline,
}

/// Nouvelle échéance de démarrage, d'arrêt ou de redémarrage.
fn deadline() -> Deadline {
    Some(Box::pin(tokio::time::sleep(START_TIMEOUT)))
}

impl<F: Fn(Update)> Client<F> {
    pub(super) async fn start_daemon(&self, s: &mut Session) {
        let Some(b) = s.bus.as_ref().filter(|_| !s.snap.daemon_running) else {
            return;
        };
        (self.notify)(Update::Starting(true));
        match manage_daemon(&b.conn, "StartUnit").await {
            Ok(()) => s.daemon.start = deadline(),
            Err(e) => {
                (self.notify)(Update::Starting(false));
                self.error(ErrorKind::StartDaemon, addr_ipc::error_message(&e));
            }
        }
    }

    pub(super) async fn restart_daemon(&self, s: &mut Session) {
        let Some(b) = s.bus.as_ref().filter(|_| s.daemon.restart.is_none()) else {
            return;
        };
        s.daemon.restart_from = addr_ipc::daemon_owner(&b.conn).await.ok().flatten();
        (self.notify)(Update::Restarting(true));
        match manage_daemon(&b.conn, "RestartUnit").await {
            Ok(()) => s.daemon.restart = deadline(),
            Err(e) => {
                (self.notify)(Update::Restarting(false));
                self.error(ErrorKind::RestartDaemon, addr_ipc::error_message(&e));
            }
        }
    }

    pub(super) async fn stop_daemon(&self, s: &mut Session) {
        let Some(b) = s
            .bus
            .as_ref()
            .filter(|_| s.snap.daemon_running && s.daemon.stop.is_none())
        else {
            return;
        };
        (self.notify)(Update::Stopping(true));
        match manage_daemon(&b.conn, "StopUnit").await {
            Ok(()) => s.daemon.stop = deadline(),
            Err(e) => {
                (self.notify)(Update::Stopping(false));
                self.error(ErrorKind::StopDaemon, addr_ipc::error_message(&e));
            }
        }
    }

    /// Échéance atteinte sans réponse du service : l'opération a échoué.
    pub(super) fn timed_out(&self, deadline: &mut Deadline, done: Update, kind: ErrorKind) {
        *deadline = None;
        (self.notify)(done);
        self.error(kind, "délai dépassé".into());
    }

    /// Après un nouvel état : termine les opérations que le service a menées à bien.
    pub(super) async fn daemon_settled(&self, s: &mut Session) {
        if s.snap.daemon_running && s.daemon.start.take().is_some() {
            (self.notify)(Update::Starting(false));
        }
        if !s.snap.daemon_running && s.daemon.stop.take().is_some() {
            (self.notify)(Update::Stopping(false));
        }
        if s.daemon.restart.is_some()
            && let Some(b) = s.bus.as_ref()
            && let Ok(owner) = addr_ipc::daemon_owner(&b.conn).await
            && is_restarted(s.daemon.restart_from.as_deref(), owner.as_deref())
        {
            s.daemon.restart = None;
            (self.notify)(Update::Restarting(false));
            (self.notify)(Update::Notice(Notice::DaemonRestarted));
        }
    }
}

/// Interface à relancer : le démon a une autre version qu'elle (vide = démon absent,
/// inconnu), ou son propre programme a été remplacé sur le disque (réinstallation).
pub(super) fn is_outdated(daemon_version: &str, own_version: &str, exe_replaced: bool) -> bool {
    exe_replaced || (!daemon_version.is_empty() && daemon_version != own_version)
}

/// Programme en cours remplacé sur le disque : l'ancien fichier, encore exécuté, a été
/// supprimé (le noyau ajoute « (deleted) » au lien `/proc/self/exe`).
pub(super) fn exe_replaced() -> bool {
    std::fs::read_link("/proc/self/exe").is_ok_and(|p| p.to_string_lossy().ends_with(" (deleted)"))
}

/// Demande au démon de relire les fichiers (sans effet s'il est absent).
pub(super) async fn reload(bus: Option<&Bus>, running: bool) {
    let daemon = bus.filter(|_| running).map(|b| &b.proxy);
    if let Err(e) = addr_ipc::notify_reload(daemon).await {
        log::warn!("Reload : {}", addr_ipc::error_message(&e));
    }
}

/// Démarre (`StartUnit`), redémarre (`RestartUnit`) ou arrête (`StopUnit`) le service utilisateur par le
/// gestionnaire systemd de la session (sans sudo). Rend la main dès la tâche créée.
async fn manage_daemon(conn: &zbus::Connection, method: &str) -> zbus::Result<()> {
    conn.call_method(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        method,
        &(DAEMON_UNIT, "replace"),
    )
    .await?;
    Ok(())
}

/// Vrai si un démon tourne (`now`) et n'est plus celui d'avant le redémarrage (`before`,
/// noms uniques D-Bus, jamais réutilisés sur un bus).
fn is_restarted(before: Option<&str>, now: Option<&str>) -> bool {
    now.is_some() && now != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_needs_a_new_daemon() {
        assert!(!is_restarted(Some(":1.4"), Some(":1.4")));
        assert!(!is_restarted(Some(":1.4"), None));
        assert!(is_restarted(Some(":1.4"), Some(":1.9")));
        assert!(is_restarted(None, Some(":1.9")));
    }

    #[test]
    fn gui_is_outdated_after_an_update() {
        assert!(!is_outdated("0.1.0", "0.1.0", false));
        assert!(!is_outdated("", "0.1.0", false));
        assert!(is_outdated("0.2.0", "0.1.0", false));
        assert!(is_outdated("0.1.0", "0.1.0", true));
        assert!(is_outdated("", "0.1.0", true));
        assert!(!exe_replaced());
    }
}

/// Essai réel du contrôle du démon (service `addrd` installé et actif, bus de session).
#[cfg(test)]
mod daemon_control {
    use super::*;
    use std::sync::mpsc as std_mpsc;

    use addr_core::Store;

    use crate::client::{Command, spawn};

    /// Attend une mise à jour qui satisfait `pred` (10 s max) ; erreur si une `Error` arrive.
    fn wait_for(rx: &std_mpsc::Receiver<Update>, what: &str, pred: impl Fn(&Update) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(12);
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            let u = rx
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{what} : rien reçu"));
            if let Update::Error(kind, detail) = &u {
                panic!("{what} : erreur {kind:?} ({detail})");
            }
            if pred(&u) {
                return;
            }
        }
    }

    fn running(u: &Update, on: bool) -> bool {
        matches!(u, Update::State(s) if s.daemon_running == on)
    }

    #[test]
    #[ignore = "arrête et relance le vrai service addrd"]
    fn stop_start_restart() {
        let (utx, urx) = std_mpsc::channel();
        let store = Store::open_default().unwrap();
        let tx = spawn(store, move |u| drop(utx.send(u))).unwrap();
        wait_for(&urx, "état initial", |u| running(u, true));

        tx.send(Command::StopDaemon).unwrap();
        wait_for(&urx, "arrêt", |u| running(u, false));
        wait_for(&urx, "fin d'arrêt", |u| {
            matches!(u, Update::Stopping(false))
        });

        tx.send(Command::StartDaemon).unwrap();
        wait_for(&urx, "démarrage", |u| matches!(u, Update::Starting(false)));

        tx.send(Command::RestartDaemon).unwrap();
        wait_for(&urx, "redémarrage", |u| {
            matches!(u, Update::Notice(Notice::DaemonRestarted))
        });
    }
}

//! Lancement à l'ouverture de session : `addr-gui --autostart`, par l'entrée XDG autostart
//! installée pour tous. L'interface ne démarre que si le démon démarre aussi tout seul et que
//! `close_to_tray` est coché ; elle reste alors cachée dans la zone de notification (jamais de
//! fenêtre à l'ouverture de session). Sinon elle quitte aussitôt, sans rien afficher.

use std::time::Duration;

use zbus::fdo::DBusProxy;
use zbus::names::BusName;

use crate::{autostart, instance};

/// Argument posé par l'entrée de démarrage automatique.
pub const ARG: &str = "--autostart";

/// Hôte de la zone de notification (protocole StatusNotifierItem).
const TRAY_HOST: &str = "org.kde.StatusNotifierWatcher";

/// Attente maximale de la zone de notification : à l'ouverture de session, le panneau du
/// bureau peut apparaître après les applications lancées automatiquement.
const TRAY_WAIT: Duration = Duration::from_secs(90);

/// Vrai si l'interface a été lancée par l'entrée de démarrage automatique.
pub fn requested() -> bool {
    std::env::args().skip(1).any(|a| a == ARG)
}

/// État relevé sur le bus de session.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Checks {
    /// Démarrage automatique du démon (`None` : inconnu).
    pub daemon_autostart: Option<bool>,
    /// Une interface tourne déjà.
    pub running: bool,
    /// Zone de notification présente (éventuellement apparue pendant l'attente).
    pub tray_host: bool,
}

/// Décision pure : démarrer caché seulement si tout est réuni.
pub fn decide(close_to_tray: bool, c: &Checks) -> bool {
    close_to_tray && c.daemon_autostart == Some(true) && !c.running && c.tray_host
}

/// Vrai si l'interface doit démarrer cachée (bloquant : attend la zone de notification au plus
/// [`TRAY_WAIT`], sur un signal du bus, sans boucle active).
pub fn allowed(close_to_tray: bool) -> bool {
    if !close_to_tray {
        return false;
    }
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    let checks = rt.block_on(check());
    log::info!("démarrage automatique : {checks:?}");
    decide(close_to_tray, &checks)
}

async fn check() -> Checks {
    let Ok(conn) = zbus::Connection::session().await else {
        return Checks::default();
    };
    let Ok(dbus) = DBusProxy::new(&conn).await else {
        return Checks::default();
    };
    let has_owner = |name: &'static str| {
        let dbus = &dbus;
        async move {
            match BusName::try_from(name) {
                Ok(n) => dbus.name_has_owner(n).await.unwrap_or(false),
                Err(_) => false,
            }
        }
    };
    let mut c = Checks {
        daemon_autostart: autostart::state(&conn).await,
        running: has_owner(instance::NAME).await,
        tray_host: false,
    };
    if !decide(
        true,
        &Checks {
            tray_host: true,
            ..c
        },
    ) {
        return c;
    }
    // Abonnement avant la vérification : une apparition entre les deux n'est pas perdue.
    let Ok(mut appeared) = dbus
        .receive_name_owner_changed_with_args(&[(0, TRAY_HOST)])
        .await
    else {
        return c;
    };
    c.tray_host = has_owner(TRAY_HOST).await
        || tokio::time::timeout(TRAY_WAIT, async {
            while let Some(signal) = crate::client::next(&mut appeared).await {
                if signal.args().is_ok_and(|a| a.new_owner().is_some()) {
                    return true;
                }
            }
            false
        })
        .await
        .unwrap_or(false);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_only_when_everything_is_ready() {
        let ready = Checks {
            daemon_autostart: Some(true),
            running: false,
            tray_host: true,
        };
        assert!(decide(true, &ready));
        assert!(!decide(false, &ready));
        for c in [
            Checks {
                daemon_autostart: Some(false),
                ..ready
            },
            Checks {
                daemon_autostart: None,
                ..ready
            },
            Checks {
                running: true,
                ..ready
            },
            Checks {
                tray_host: false,
                ..ready
            },
        ] {
            assert!(!decide(true, &c), "{c:?}");
        }
    }
}

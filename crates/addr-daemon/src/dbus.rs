//! Interface D-Bus du démon (contrat décrit dans `addr_ipc`).

use zbus::fdo;
use zbus::object_server::SignalEmitter;

use crate::daemon::{Daemon, DaemonError};

/// Objet publié sur le bus de session ; il possède l'état du démon.
pub struct Service {
    /// État du démon, aussi utilisé par la boucle d'événements (udev, signaux).
    pub daemon: Daemon,
}

#[zbus::interface(name = "io.github.adamrse.Addr1")]
impl Service {
    /// Rend un Loadout actif, l'enregistre et l'applique.
    async fn set_active_loadout(
        &mut self,
        id: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.daemon.active().clone();
        let result = self.daemon.set_active(id);
        if *self.daemon.active() != before {
            self.active_loadout_changed(&emitter).await?;
        }
        result.map_err(to_fdo)
    }

    /// Relit les fichiers et réapplique le Loadout actif.
    async fn reload(
        &mut self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.daemon.active().clone();
        let result = self.daemon.reload();
        if *self.daemon.active() != before {
            self.active_loadout_changed(&emitter).await?;
        }
        result.map_err(to_fdo)
    }

    /// Identifiant du Loadout actif.
    #[zbus(property)]
    async fn active_loadout(&self) -> String {
        self.daemon.active().to_string()
    }

    /// Vrai quand la souris est branchée et prête.
    #[zbus(property)]
    async fn mouse_connected(&self) -> bool {
        self.daemon.connected()
    }

    /// Version du démon.
    #[zbus(property)]
    async fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }
}

fn to_fdo(e: DaemonError) -> fdo::Error {
    match e {
        DaemonError::InvalidLoadout(m) => fdo::Error::InvalidArgs(m),
        other => fdo::Error::Failed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn interface_name_matches_contract() {
        let src = include_str!("dbus.rs");
        assert!(src.contains(&format!("name = \"{}\"", addr_ipc::INTERFACE)));
    }
}

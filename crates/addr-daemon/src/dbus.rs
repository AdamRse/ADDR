//! Interface D-Bus du démon (contrat décrit dans `addr_ipc`).

use addr_core::{LoadoutId, RgbSettings, WindowInfo};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

use crate::daemon::{Daemon, DaemonError};
use crate::notify::Notifier;

/// Objet publié sur le bus de session ; il possède l'état du démon.
pub struct Service {
    /// État du démon, aussi utilisé par la boucle d'événements (udev, signaux).
    pub daemon: Daemon,
    /// Backend de détection de fenêtre actif (`kwin`), vide si aucun.
    pub window_backend: String,
    /// Bulles de notification (réglage `notifications`).
    pub notifier: Notifier,
}

/// État observable avant une opération, pour n'émettre que les signaux utiles.
pub struct Snapshot {
    active: LoadoutId,
    window: WindowInfo,
    mouse_lighting: Option<RgbSettings>,
}

impl Service {
    /// Nouvelle fenêtre active : choix du Loadout, puis bulle si le Loadout a changé et que
    /// les notifications sont activées. Les erreurs sont journalisées.
    pub fn on_window(&mut self, window: WindowInfo, conn: &zbus::Connection) {
        match self.daemon.on_window(window) {
            Ok(true) if self.daemon.notifies() => {
                let d = &self.daemon;
                self.notifier.show(conn, d.active_name(), &d.window().class);
            }
            Ok(_) => {}
            Err(e) => log::error!("{e}"),
        }
    }

    /// Relève l'état observable.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            active: self.daemon.active().clone(),
            window: self.daemon.window().clone(),
            mouse_lighting: self.daemon.mouse_lighting().cloned(),
        }
    }

    /// Émet `PropertiesChanged` pour ce qui a changé depuis `before`.
    pub async fn notify(&self, before: &Snapshot, emitter: &SignalEmitter<'_>) -> zbus::Result<()> {
        if *self.daemon.window() != before.window {
            self.active_window_changed(emitter).await?;
        }
        if *self.daemon.active() != before.active {
            self.active_loadout_changed(emitter).await?;
        }
        if self.daemon.mouse_lighting() != before.mouse_lighting.as_ref() {
            self.mouse_lighting_changed(emitter).await?;
        }
        Ok(())
    }
}

#[zbus::interface(name = "io.github.adamrse.Addr1")]
impl Service {
    /// Choix manuel du Loadout : enregistré et appliqué (temporaire si une règle de fenêtre
    /// s'applique).
    async fn set_active_loadout(
        &mut self,
        id: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.snapshot();
        let result = self.daemon.set_active(id);
        self.notify(&before, &emitter).await?;
        result.map_err(to_fdo)
    }

    /// Relit les fichiers et réapplique le Loadout actif.
    async fn reload(
        &mut self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.snapshot();
        let result = self.daemon.reload();
        self.notify(&before, &emitter).await?;
        result.map_err(to_fdo)
    }

    /// Fenêtre active signalée par le compositeur (script KWin) : classe et nom de ressource,
    /// vides si aucune fenêtre n'a le focus.
    async fn window_activated(
        &mut self,
        class: String,
        name: String,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.snapshot();
        // L'appelant (script KWin) ignore les erreurs : elles sont journalisées ici.
        self.on_window(WindowInfo { class, name }, conn);
        self.notify(&before, &emitter).await?;
        Ok(())
    }

    /// Enregistre dans la mémoire de la souris les couleurs du Loadout `id`.
    async fn save_lighting(
        &mut self,
        id: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        let before = self.snapshot();
        let result = self.daemon.save_lighting(id);
        self.notify(&before, &emitter).await?;
        result.map_err(to_fdo)
    }

    /// Identifiant du Loadout actif (celui de la fenêtre active ou celui choisi à la main).
    #[zbus(property)]
    async fn active_loadout(&self) -> String {
        self.daemon.active().to_string()
    }

    /// Fenêtre active : (classe, nom de ressource), vides si inconnue.
    #[zbus(property)]
    async fn active_window(&self) -> (String, String) {
        let w = self.daemon.window();
        (w.class.clone(), w.name.clone())
    }

    /// Backend de détection de fenêtre (`kwin`), vide si aucun n'est actif.
    #[zbus(property)]
    async fn window_backend(&self) -> &str {
        &self.window_backend
    }

    /// Vrai quand la souris est branchée et prête.
    #[zbus(property)]
    async fn mouse_connected(&self) -> bool {
        self.daemon.connected()
    }

    /// Boutons non remappables sur la souris branchée (identifiants), vide si aucune.
    #[zbus(property)]
    async fn fixed_buttons(&self) -> Vec<String> {
        self.daemon.fixed_buttons()
    }

    /// Couleurs enregistrées dans la souris : (zone, `#rrggbb`) ; vide si inconnues.
    #[zbus(property)]
    async fn mouse_lighting(&self) -> Vec<(String, String)> {
        addr_ipc::lighting_to_wire(self.daemon.mouse_lighting())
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
        DaemonError::NoMouse => fdo::Error::Failed(DaemonError::NoMouse.to_string()),
        DaemonError::Unsupported => fdo::Error::NotSupported(DaemonError::Unsupported.to_string()),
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

//! Backend GNOME Shell (Wayland et X11).
//!
//! GNOME Shell ne charge pas de script à la volée : l'extension
//! `packaging/gnome/addr-window@adamrse.github.io` est installée par le paquet, et le démon
//! l'active par D-Bus (`org.gnome.Shell.Extensions`). Elle appelle `WindowActivated` à chaque
//! changement de focus (événement, aucun polling) et à l'arrivée du démon. Elle reste
//! activée à l'arrêt du démon : sans lui, elle ne fait rien. GNOME Shell ne voit une
//! extension installée qu'à l'ouverture de session suivante.

use std::collections::HashMap;

use zbus::OwnedVariant;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

use super::{BoxFuture, WindowSender, WindowWatcher};

/// Identifiant de l'extension (nom de son dossier).
pub const UUID: &str = "addr-window@adamrse.github.io";
/// Nom D-Bus de GNOME Shell.
const SHELL: &str = "org.gnome.Shell";
/// État « activée » (`ExtensionState.ACTIVE`, `ENABLED` avant GNOME 46).
const ACTIVE: f64 = 1.0;

#[zbus::proxy(
    interface = "org.gnome.Shell.Extensions",
    default_service = "org.gnome.Shell",
    default_path = "/org/gnome/Shell"
)]
trait Extensions {
    /// Informations d'une extension ; vide si GNOME Shell ne la connaît pas.
    fn get_extension_info(&self, uuid: &str) -> zbus::Result<HashMap<String, OwnedVariant>>;

    /// Active une extension (enregistré dans `enabled-extensions`).
    fn enable_extension(&self, uuid: &str) -> zbus::Result<bool>;
}

/// Backend GNOME Shell.
pub struct Gnome;

impl WindowWatcher for Gnome {
    fn name(&self) -> &'static str {
        "gnome"
    }

    fn detect<'a>(&'a self, conn: &'a zbus::Connection) -> BoxFuture<'a, bool> {
        Box::pin(async move { super::desktop_is("GNOME") || shell_running(conn).await })
    }

    fn start<'a>(
        &'a mut self,
        conn: &'a zbus::Connection,
        _events: WindowSender,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let shell = ExtensionsProxy::new(conn).await?;
            let info = shell.get_extension_info(UUID).await?;
            anyhow::ensure!(
                !info.is_empty(),
                "extension {UUID} inconnue de GNOME Shell (installée après l'ouverture de \
                 session ? se reconnecter)"
            );
            let state = info.get("state").and_then(|v| f64::try_from(v).ok());
            if state != Some(ACTIVE) {
                anyhow::ensure!(
                    shell.enable_extension(UUID).await?,
                    "GNOME Shell refuse d'activer l'extension {UUID}"
                );
                log::info!("extension GNOME {UUID} activée");
            }
            Ok(())
        })
    }

    fn stop(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

async fn shell_running(conn: &zbus::Connection) -> bool {
    let Ok(name) = BusName::try_from(SHELL) else {
        return false;
    };
    match DBusProxy::new(conn).await {
        Ok(p) => p.name_has_owner(name).await.unwrap_or(false),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/gnome/");

    #[test]
    fn extension_calls_the_daemon_contract() {
        let dir = format!("{DIR}{UUID}");
        let script = std::fs::read_to_string(format!("{dir}/extension.js")).unwrap();
        for s in [
            addr_ipc::BUS_NAME,
            addr_ipc::OBJECT_PATH,
            addr_ipc::INTERFACE,
            "WindowActivated",
        ] {
            assert!(script.contains(&format!("\"{s}\"")), "{s}");
        }
        let metadata = std::fs::read_to_string(format!("{dir}/metadata.json")).unwrap();
        assert!(metadata.contains(&format!("\"uuid\": \"{UUID}\"")));
    }
}

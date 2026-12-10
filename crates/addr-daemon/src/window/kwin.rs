//! Backend KDE Plasma (KWin, Wayland et X11).
//!
//! Le démon charge lui-même le script `packaging/kwin/addr-window.js` (intégré au binaire)
//! dans KWin via D-Bus (`org.kde.kwin.Scripting`) : rien à installer ni à activer. Le script
//! appelle `WindowActivated` à chaque changement de focus (événement KWin, aucun polling) et
//! une fois au chargement. Si KWin redémarre, le script est rechargé ; à l'arrêt du démon,
//! il est retiré.

use std::path::PathBuf;
use std::pin::Pin;
use std::time::Duration;

use anyhow::Context;
use tokio::task::JoinHandle;
use zbus::export::futures_core::Stream;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

use super::{BoxFuture, WindowSender, WindowWatcher};

/// Nom du script dans KWin.
const PLUGIN: &str = "addr-window";
/// Nom D-Bus de KWin.
const KWIN: &str = "org.kde.KWin";
/// Source du script, intégrée au binaire.
const SCRIPT: &str = include_str!("../../../../packaging/kwin/addr-window.js");
/// Essais de chargement après l'apparition de KWin (ses objets D-Bus arrivent après son nom).
const LOAD_TRIES: u32 = 3;
/// Délai maximal pour retirer le script à l'arrêt (KWin peut être déjà parti).
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

#[zbus::proxy(
    interface = "org.kde.kwin.Scripting",
    default_service = "org.kde.KWin",
    default_path = "/Scripting"
)]
trait Scripting {
    /// Charge un script ; renvoie son numéro, ou -1 si le nom est déjà pris.
    #[zbus(name = "loadScript")]
    fn load_script(&self, file_path: &str, plugin_name: &str) -> zbus::Result<i32>;

    /// Retire un script ; faux s'il n'était pas chargé.
    #[zbus(name = "unloadScript")]
    fn unload_script(&self, plugin_name: &str) -> zbus::Result<bool>;
}

#[zbus::proxy(interface = "org.kde.kwin.Script", default_service = "org.kde.KWin")]
trait Script {
    /// Lance un script chargé.
    #[zbus(name = "run")]
    fn run(&self) -> zbus::Result<()>;
}

/// Backend KWin.
#[derive(Default)]
pub struct Kwin {
    conn: Option<zbus::Connection>,
    path: Option<PathBuf>,
    /// Surveille les redémarrages de KWin.
    task: Option<JoinHandle<()>>,
}

impl WindowWatcher for Kwin {
    fn name(&self) -> &'static str {
        "kwin"
    }

    fn detect<'a>(&'a self, conn: &'a zbus::Connection) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let kde = std::env::var("XDG_CURRENT_DESKTOP")
                .is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("KDE")));
            kde || kwin_running(conn).await
        })
    }

    fn start<'a>(
        &'a mut self,
        conn: &'a zbus::Connection,
        _events: WindowSender,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let path = script_path();
            std::fs::write(&path, SCRIPT).with_context(|| format!("{}", path.display()))?;
            // Abonnement avant le premier chargement : un redémarrage de KWin n'est jamais manqué.
            let mut owners = DBusProxy::new(conn)
                .await?
                .receive_name_owner_changed_with_args(&[(0, KWIN)])
                .await?;
            if kwin_running(conn).await {
                load(conn, &path).await?;
            } else {
                log::info!("KWin absent : script chargé à son arrivée");
            }
            let (task_conn, task_path) = (conn.clone(), path.clone());
            self.task = Some(tokio::spawn(async move {
                while let Some(signal) =
                    std::future::poll_fn(|cx| Pin::new(&mut owners).poll_next(cx)).await
                {
                    let appeared = signal.args().is_ok_and(|a| a.new_owner().is_some());
                    if appeared {
                        log::info!("KWin (re)démarré : chargement du script");
                        load_with_retries(&task_conn, &task_path).await;
                    }
                }
            }));
            self.conn = Some(conn.clone());
            self.path = Some(path);
            Ok(())
        })
    }

    fn stop(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(task) = self.task.take() {
                task.abort();
            }
            if let Some(conn) = self.conn.take() {
                match tokio::time::timeout(STOP_TIMEOUT, unload(&conn)).await {
                    Ok(Ok(_)) => log::info!("script KWin retiré"),
                    Ok(Err(e)) => log::warn!("retrait du script KWin : {e}"),
                    Err(_) => log::warn!("retrait du script KWin : pas de réponse"),
                }
            }
            if let Some(path) = self.path.take() {
                let _ = std::fs::remove_file(path);
            }
        })
    }
}

/// Emplacement du script le temps de son chargement (`$XDG_RUNTIME_DIR`, privé à l'utilisateur).
fn script_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("addr-kwin-window.js")
}

async fn kwin_running(conn: &zbus::Connection) -> bool {
    let Ok(name) = BusName::try_from(KWIN) else {
        return false;
    };
    match DBusProxy::new(conn).await {
        Ok(p) => p.name_has_owner(name).await.unwrap_or(false),
        Err(_) => false,
    }
}

async fn unload(conn: &zbus::Connection) -> zbus::Result<bool> {
    ScriptingProxy::new(conn).await?.unload_script(PLUGIN).await
}

/// Charge et lance le script (en retirant d'abord celui d'un démon arrêté brutalement).
async fn load(conn: &zbus::Connection, path: &std::path::Path) -> anyhow::Result<()> {
    let scripting = ScriptingProxy::new(conn).await?;
    scripting.unload_script(PLUGIN).await?;
    let file = path.to_str().context("chemin du script non UTF-8")?;
    let id = scripting.load_script(file, PLUGIN).await?;
    anyhow::ensure!(id >= 0, "KWin a refusé le script ({id})");
    let object = zbus::OwnedObjectPath::try_from(format!("/Scripting/Script{id}"))?;
    ScriptProxy::builder(conn)
        .path(object)
        .build()
        .await?
        .run()
        .await?;
    log::debug!("script KWin chargé (n° {id})");
    Ok(())
}

async fn load_with_retries(conn: &zbus::Connection, path: &std::path::Path) {
    for attempt in 1..=LOAD_TRIES {
        match load(conn, path).await {
            Ok(()) => return,
            Err(e) if attempt == LOAD_TRIES => log::warn!("script KWin : {e:#}"),
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_calls_the_daemon_contract() {
        assert!(SCRIPT.contains(&format!("\"{}\"", addr_ipc::BUS_NAME)));
        assert!(SCRIPT.contains(&format!("\"{}\"", addr_ipc::OBJECT_PATH)));
        assert!(SCRIPT.contains(&format!("\"{}\"", addr_ipc::INTERFACE)));
        assert!(SCRIPT.contains("\"WindowActivated\""));
    }
}

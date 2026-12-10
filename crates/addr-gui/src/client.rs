//! Client du démon `addrd`, avec repli direct sur les fichiers.
//!
//! Un thread dédié fait tourner un runtime tokio (un seul thread) : il écoute le bus de
//! session (apparition/disparition du démon, `PropertiesChanged`) et exécute les
//! [`Command`] de l'interface. Il renvoie un [`Snapshot`] à chaque changement. Tout est piloté
//! par événements : aucun polling, 0 % CPU au repos.
//!
//! - Démon présent : les commandes passent par D-Bus (`SetActiveLoadout`…).
//! - Démon absent ou bus introuvable : elles modifient directement les fichiers
//!   (`addr_core::Store`), comme la CLI.

use std::pin::Pin;
use std::time::Duration;

use addr_core::{LoadoutId, Store};
use addr_ipc::{AddrProxy, BUS_NAME, OBJECT_PATH};
use tokio::sync::mpsc;
use zbus::export::futures_core::Stream;

/// Délai au-delà duquel un démarrage du démon sans réponse est considéré comme raté.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Unité systemd utilisateur du démon.
const DAEMON_UNIT: &str = "addrd.service";

/// Demande de l'interface au client.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Démarre le service utilisateur `addrd`.
    StartDaemon,
    /// Rend un Loadout actif (identifiant).
    SelectLoadout(String),
}

/// Erreur à afficher (le texte est rédigé et traduit côté Slint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Démarrage du démon raté.
    StartDaemon,
    /// Choix du Loadout raté.
    SelectLoadout,
    /// Lecture des Loadouts ratée.
    ReadLoadouts,
}

/// Entrée de la liste des Loadouts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadoutItem {
    /// Identifiant (nom du fichier).
    pub id: String,
    /// Nom affiché.
    pub name: String,
}

/// État complet à afficher.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Bus de session joignable.
    pub bus_available: bool,
    /// Démon présent sur le bus.
    pub daemon_running: bool,
    /// Souris branchée (connu seulement avec le démon).
    pub mouse_connected: bool,
    /// Loadout actif.
    pub active: LoadoutItem,
    /// Loadouts lisibles, triés par identifiant.
    pub loadouts: Vec<LoadoutItem>,
    /// Classe de la fenêtre active (vide = inconnue ou bureau).
    pub window_class: String,
    /// Backend de détection de fenêtre (vide = aucun).
    pub window_backend: String,
    /// Version du démon (vide si absent).
    pub version: String,
}

impl Default for LoadoutItem {
    fn default() -> Self {
        let id = LoadoutId::default_id().to_string();
        Self {
            name: id.clone(),
            id,
        }
    }
}

/// Message du client vers l'interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// Nouvel état.
    State(Snapshot),
    /// Démarrage du démon en cours (vrai) ou terminé (faux).
    Starting(bool),
    /// Erreur et son détail technique.
    Error(ErrorKind, String),
}

/// Lance le client dans son thread. `notify` reçoit chaque [`Update`] (depuis ce thread).
/// Le client s'arrête quand l'émetteur de commandes est détruit.
pub fn spawn(
    store: Store,
    notify: impl Fn(Update) + Send + 'static,
) -> std::io::Result<mpsc::UnboundedSender<Command>> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("addr-gui-client".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    log::error!("runtime du client : {e}");
                    return;
                }
            };
            rt.block_on(Client { store, notify }.run(rx));
        })?;
    Ok(tx)
}

struct Client<F> {
    store: Store,
    notify: F,
}

impl<F: Fn(Update)> Client<F> {
    async fn run(self, mut rx: mpsc::UnboundedReceiver<Command>) {
        match zbus::Connection::session().await {
            Ok(conn) => {
                if let Err(e) = self.run_bus(&conn, &mut rx).await {
                    log::warn!("D-Bus : {e} ; repli sur les fichiers");
                    self.run_direct(&mut rx).await;
                }
            }
            Err(e) => {
                log::warn!("bus de session introuvable : {e}");
                self.run_direct(&mut rx).await;
            }
        }
    }

    /// Sans bus : uniquement les fichiers.
    async fn run_direct(&self, rx: &mut mpsc::UnboundedReceiver<Command>) {
        self.publish(None).await;
        while let Some(cmd) = rx.recv().await {
            match cmd {
                Command::SelectLoadout(id) => self.select_direct(&id),
                // Inaccessible sans bus (le bouton n'est pas affiché).
                Command::StartDaemon => {}
            }
            self.publish(None).await;
        }
    }

    async fn run_bus(
        &self,
        conn: &zbus::Connection,
        rx: &mut mpsc::UnboundedReceiver<Command>,
    ) -> zbus::Result<()> {
        let dbus = zbus::fdo::DBusProxy::new(conn).await?;
        let mut owners = dbus
            .receive_name_owner_changed_with_args(&[(0, BUS_NAME)])
            .await?;
        // Sans cache : chaque lecture interroge le démon (pas de valeur périmée après un
        // redémarrage). Les changements arrivent par `PropertiesChanged`.
        let proxy = AddrProxy::builder(conn)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let props = zbus::fdo::PropertiesProxy::builder(conn)
            .destination(BUS_NAME)
            .path(OBJECT_PATH)
            .build()
            .await?;
        let mut changes = props.receive_properties_changed().await?;
        let mut start_deadline: Option<Pin<Box<tokio::time::Sleep>>> = None;

        let mut running = self.publish(Some((conn, &proxy))).await;
        loop {
            tokio::select! {
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else { return Ok(()) };
                    match cmd {
                        Command::StartDaemon if !running => {
                            (self.notify)(Update::Starting(true));
                            match start_daemon(conn).await {
                                Ok(()) => {
                                    start_deadline = Some(Box::pin(tokio::time::sleep(START_TIMEOUT)));
                                }
                                Err(e) => {
                                    (self.notify)(Update::Starting(false));
                                    (self.notify)(Update::Error(
                                        ErrorKind::StartDaemon,
                                        addr_ipc::error_message(&e),
                                    ));
                                }
                            }
                            continue;
                        }
                        Command::StartDaemon => continue,
                        Command::SelectLoadout(id) if running => {
                            if let Err(e) = proxy.set_active_loadout(&id).await {
                                (self.notify)(Update::Error(
                                    ErrorKind::SelectLoadout,
                                    addr_ipc::error_message(&e),
                                ));
                            }
                        }
                        Command::SelectLoadout(id) => self.select_direct(&id),
                    }
                }
                Some(_) = next(&mut owners) => {}
                Some(_) = next(&mut changes) => {}
                () = wait(&mut start_deadline) => {
                    start_deadline = None;
                    (self.notify)(Update::Starting(false));
                    (self.notify)(Update::Error(ErrorKind::StartDaemon, "délai dépassé".into()));
                    continue;
                }
            }
            running = self.publish(Some((conn, &proxy))).await;
            if running && start_deadline.take().is_some() {
                (self.notify)(Update::Starting(false));
            }
        }
    }

    fn select_direct(&self, id: &str) {
        let result = id
            .parse::<LoadoutId>()
            .map_err(|e| e.to_string())
            .and_then(|id| self.store.set_active(&id).map_err(|e| e.to_string()));
        if let Err(e) = result {
            (self.notify)(Update::Error(ErrorKind::SelectLoadout, e));
        }
    }

    /// Relit l'état (démon s'il est présent, sinon fichiers) et le publie. Renvoie vrai si
    /// le démon tourne.
    async fn publish(&self, bus: Option<(&zbus::Connection, &AddrProxy<'_>)>) -> bool {
        let mut snap = Snapshot {
            bus_available: bus.is_some(),
            ..Snapshot::default()
        };
        let mut active_id = None;
        if let Some((conn, proxy)) = bus {
            snap.daemon_running = matches!(addr_ipc::daemon_running(conn).await, Ok(true));
            if snap.daemon_running {
                match read_daemon(proxy, &mut snap).await {
                    Ok(id) => active_id = Some(id),
                    // Démon en train de s'arrêter : on le traite comme absent.
                    Err(e) => {
                        log::debug!("lecture du démon : {e}");
                        snap.daemon_running = false;
                    }
                }
            }
        }
        match self.store.list() {
            Ok(entries) => {
                snap.loadouts = entries
                    .into_iter()
                    .filter_map(|e| {
                        e.loadout.ok().map(|l| LoadoutItem {
                            id: e.id,
                            name: l.name,
                        })
                    })
                    .collect();
            }
            Err(e) => (self.notify)(Update::Error(ErrorKind::ReadLoadouts, e.to_string())),
        }
        let active_id = match active_id {
            Some(id) => id,
            None => self
                .store
                .active()
                .unwrap_or_else(|_| LoadoutId::default_id())
                .to_string(),
        };
        snap.active = resolve_active(&snap.loadouts, active_id);
        let running = snap.daemon_running;
        (self.notify)(Update::State(snap));
        running
    }
}

/// Lit les propriétés du démon ; renvoie l'identifiant du Loadout actif.
async fn read_daemon(proxy: &AddrProxy<'_>, snap: &mut Snapshot) -> zbus::Result<String> {
    let active = proxy.active_loadout().await?;
    snap.mouse_connected = proxy.mouse_connected().await?;
    snap.window_class = proxy.active_window().await?.0;
    snap.window_backend = proxy.window_backend().await?;
    snap.version = proxy.version().await?;
    Ok(active)
}

/// Démarre le service utilisateur par le gestionnaire systemd de la session (sans sudo).
async fn start_daemon(conn: &zbus::Connection) -> zbus::Result<()> {
    conn.call_method(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        "StartUnit",
        &(DAEMON_UNIT, "replace"),
    )
    .await?;
    Ok(())
}

/// Entrée du Loadout actif : son nom s'il est dans la liste, sinon l'identifiant brut.
pub fn resolve_active(loadouts: &[LoadoutItem], id: String) -> LoadoutItem {
    match loadouts.iter().find(|l| l.id == id) {
        Some(l) => l.clone(),
        None => LoadoutItem {
            name: id.clone(),
            id,
        },
    }
}

/// Prochain élément d'un flux D-Bus.
async fn next<S: Stream + Unpin>(stream: &mut S) -> Option<S::Item> {
    std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await
}

/// Attend l'échéance si elle existe, sinon jamais.
async fn wait(deadline: &mut Option<Pin<Box<tokio::time::Sleep>>>) {
    match deadline {
        Some(sleep) => sleep.as_mut().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str) -> LoadoutItem {
        LoadoutItem {
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn active_is_resolved_by_id() {
        let list = [item("default", "Défaut"), item("cs2", "Counter-Strike 2")];
        assert_eq!(resolve_active(&list, "cs2".into()), list[1]);
        // Loadout inconnu (fichier illisible) : l'identifiant sert de nom.
        assert_eq!(resolve_active(&list, "gone".into()), item("gone", "gone"));
    }
}

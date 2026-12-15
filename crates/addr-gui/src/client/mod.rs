//! Client du démon `addrd`, avec repli direct sur les fichiers.
//!
//! Un thread dédié fait tourner un runtime tokio (un seul thread) : il écoute le bus de
//! session (apparition/disparition du démon, `PropertiesChanged`), les fichiers de
//! configuration (inotify) et le layout clavier de KDE, et exécute les [`Command`] de
//! l'interface. Il renvoie un [`Snapshot`] à chaque changement. Tout est piloté par
//! événements : aucun polling, 0 % CPU au repos.
//!
//! - Démon présent : le choix du Loadout passe par D-Bus (`SetActiveLoadout`) ; les
//!   modifications de fichiers sont suivies d'un `Reload`.
//! - Démon absent ou bus introuvable : tout passe par les fichiers (`addr_core::Store`),
//!   comme la CLI.

use std::collections::VecDeque;
use std::pin::Pin;

use addr_core::Store;
use addr_input::layout::LayoutWatcher;
use addr_ipc::{AddrProxy, BUS_NAME, OBJECT_PATH};
use tokio::sync::mpsc;
use zbus::export::futures_core::Stream;

use crate::appearance::{self, SchemeWatcher};
use crate::tray::{Tray, TrayEvent};
use crate::{autostart, instance, watch};

mod capture;
mod daemon;
mod files;
mod loadouts;
mod settings;
mod types;

pub use types::{
    Command, ErrorKind, LayoutInfo, LoadoutEntry, Notice, Snapshot, Update, display_order,
};

use capture::Capture;
use daemon::{Deadline, Pending};
use files::{DialogFuture, wait_dialog};

/// Regroupe les rafales d'événements de fichiers (écriture + renommage…) en une relecture.
const FILES_SETTLE: std::time::Duration = std::time::Duration::from_millis(80);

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

/// Connexion au bus et abonnements.
struct Bus {
    conn: zbus::Connection,
    proxy: AddrProxy<'static>,
    owners: zbus::fdo::NameOwnerChangedStream,
    changes: zbus::fdo::PropertiesChangedStream,
}

impl Bus {
    async fn connect() -> zbus::Result<Self> {
        let conn = zbus::Connection::session().await?;
        let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
        let owners = dbus
            .receive_name_owner_changed_with_args(&[(0, BUS_NAME)])
            .await?;
        // Sans cache : chaque lecture interroge le démon (pas de valeur périmée après un
        // redémarrage). Les changements arrivent par `PropertiesChanged`.
        let proxy = AddrProxy::builder(&conn)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?;
        let props = zbus::fdo::PropertiesProxy::builder(&conn)
            .destination(BUS_NAME)
            .path(OBJECT_PATH)
            .build()
            .await?;
        let changes = props.receive_properties_changed().await?;
        Ok(Self {
            conn,
            proxy,
            owners,
            changes,
        })
    }
}

/// État de la boucle du client, partagé par les traitements des commandes.
struct Session {
    bus: Option<Bus>,
    /// Dernier état publié.
    snap: Snapshot,
    /// Événements de fenêtre (instance unique, zone de notification) vers l'interface.
    window_tx: mpsc::UnboundedSender<TrayEvent>,
    tray: Option<Tray>,
    daemon: Pending,
    dialog: Option<DialogFuture>,
    capture: Option<Capture>,
    /// Commandes déjà sorties du canal, à traiter avant les suivantes (regroupement).
    queued: VecDeque<Command>,
}

struct Client<F> {
    store: Store,
    notify: F,
}

/// Prochaine commande : d'abord celles mises de côté, puis le canal.
async fn next_command(
    queued: &mut VecDeque<Command>,
    rx: &mut mpsc::UnboundedReceiver<Command>,
) -> Option<Command> {
    match queued.pop_front() {
        Some(cmd) => Some(cmd),
        None => rx.recv().await,
    }
}

impl<F: Fn(Update)> Client<F> {
    async fn run(self, mut rx: mpsc::UnboundedReceiver<Command>) {
        let bus = match Bus::connect().await {
            Ok(bus) => Some(bus),
            Err(e) => {
                log::warn!("bus de session : {e} ; repli sur les fichiers");
                None
            }
        };
        let mut files = watch::watch(self.store.root(), &self.store.loadouts_dir())
            .map_err(|e| log::warn!("surveillance des fichiers indisponible : {e}"))
            .ok();
        let mut layouts = match &bus {
            // Hors KDE : pas de suivi, le layout est détecté au démarrage et à chaque
            // modification de config.toml.
            Some(b) => LayoutWatcher::new(&b.conn)
                .await
                .map_err(|e| log::debug!("suivi du layout : {e}"))
                .ok(),
            None => None,
        };
        self.send_layout().await;
        let (window_tx, mut window_rx) = mpsc::unbounded_channel();
        let mut schemes = match &bus {
            Some(b) => {
                instance::serve(&b.conn, window_tx.clone()).await;
                (self.notify)(Update::Autostart(autostart::state(&b.conn).await));
                if let Some(dark) = appearance::read(&b.conn).await {
                    (self.notify)(Update::ColorScheme(dark));
                }
                SchemeWatcher::new(&b.conn)
                    .await
                    .map_err(|e| log::debug!("préférence clair/sombre : {e}"))
                    .ok()
            }
            None => None,
        };
        let mut files_deadline: Deadline = None;
        let mut config_changed = false;

        let snap = self.publish(bus.as_ref()).await;
        let mut s = Session {
            bus,
            snap,
            window_tx,
            tray: None,
            daemon: Pending::default(),
            dialog: None,
            capture: None,
            queued: VecDeque::new(),
        };
        loop {
            tokio::select! {
                cmd = next_command(&mut s.queued, &mut rx) => {
                    let Some(cmd) = cmd else { return };
                    if !self.command(&mut s, cmd, &mut rx).await {
                        continue;
                    }
                }
                () = bus_event(&mut s.bus) => {}
                event = next_opt(files.as_mut()) => match event {
                    Some(Ok(event)) => {
                        if watch::is_relevant(event.name.as_deref()) {
                            config_changed |= event.name.as_deref().is_some_and(|n| n == "config.toml");
                            if files_deadline.is_none() {
                                files_deadline = Some(Box::pin(tokio::time::sleep(FILES_SETTLE)));
                            }
                        }
                        continue;
                    }
                    other => {
                        log::warn!("surveillance des fichiers arrêtée : {other:?}");
                        files = None;
                        continue;
                    }
                },
                () = wait(&mut files_deadline) => {
                    files_deadline = None;
                    if std::mem::take(&mut config_changed) {
                        // Réglage manuel du layout peut-être modifié (`addr layout set`).
                        self.send_layout().await;
                        self.send_config();
                    }
                }
                Some(event) = window_rx.recv() => {
                    (self.notify)(Update::Window(event));
                    continue;
                }
                dark = next_scheme(&mut schemes) => {
                    match dark {
                        Some(dark) => (self.notify)(Update::ColorScheme(dark)),
                        None => schemes = None,
                    }
                    continue;
                }
                changed = next_layout(&mut layouts) => {
                    if changed {
                        self.send_layout().await;
                    } else {
                        layouts = None;
                    }
                    continue;
                }
                () = wait(&mut s.daemon.start) => {
                    self.timed_out(&mut s.daemon.start, Update::Starting(false), ErrorKind::StartDaemon);
                    continue;
                }
                () = wait(&mut s.daemon.restart) => {
                    self.timed_out(&mut s.daemon.restart, Update::Restarting(false), ErrorKind::RestartDaemon);
                    continue;
                }
                () = wait(&mut s.daemon.stop) => {
                    self.timed_out(&mut s.daemon.stop, Update::Stopping(false), ErrorKind::StopDaemon);
                    continue;
                }
                (purpose, chosen) = wait_dialog(&mut s.dialog) => {
                    s.dialog = None;
                    self.file_chosen(purpose, chosen, s.bus.as_ref(), s.snap.daemon_running).await;
                }
            }
            s.snap = self.publish(s.bus.as_ref()).await;
            self.daemon_settled(&mut s).await;
            self.capture_settled(&mut s).await;
        }
    }

    /// Aiguille une commande vers son traitement. Renvoie vrai si l'état a pu changer
    /// (il est alors relu et publié).
    async fn command(
        &self,
        s: &mut Session,
        cmd: Command,
        rx: &mut mpsc::UnboundedReceiver<Command>,
    ) -> bool {
        match cmd {
            Command::StartDaemon => self.start_daemon(s).await,
            Command::RestartDaemon => self.restart_daemon(s).await,
            Command::StopDaemon => self.stop_daemon(s).await,
            Command::SelectLoadout(id) => {
                self.select_loadout(s, &id).await;
                return true;
            }
            Command::SaveLighting(id) => return self.save_lighting(s, &id).await,
            Command::Edit(e) => {
                self.on_edit(s, e, rx).await;
                return true;
            }
            Command::Import { title }
            | Command::Export { title, .. }
            | Command::ChooseImage { title, .. }
            | Command::Backup { title }
            | Command::Restore { title }
                if s.dialog.is_some() =>
            {
                log::debug!("dialogue déjà ouvert ({title})");
            }
            cmd @ (Command::Import { .. }
            | Command::Export { .. }
            | Command::ChooseImage { .. }
            | Command::Backup { .. }
            | Command::Restore { .. }) => self.choose_file(s, cmd),
            Command::ImportWithCommands(path) => {
                self.import(&path, true, s.bus.as_ref(), s.snap.daemon_running)
                    .await;
            }
            Command::CaptureWindow(loadout) => self.start_capture(s, loadout),
            Command::CancelCapture => self.cancel_capture(s),
            Command::SetTray(labels) => self.set_tray(s, labels).await,
            Command::SetAutostart(on) => self.set_autostart(s, on).await,
            Command::SetSetting(setting) => self.set_setting(s, setting).await,
        }
        false
    }

    fn error(&self, kind: ErrorKind, detail: String) {
        (self.notify)(Update::Error(kind, detail));
    }
}

/// Prochain élément d'un flux.
pub async fn next<S: Stream + Unpin>(stream: &mut S) -> Option<S::Item> {
    std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await
}

/// Prochain élément d'un flux facultatif ; jamais s'il est absent.
async fn next_opt<S: Stream + Unpin>(stream: Option<&mut S>) -> Option<S::Item> {
    match stream {
        Some(s) => next(s).await,
        None => std::future::pending().await,
    }
}

/// Attend un événement du démon (apparition, disparition, propriété) ; jamais sans bus.
async fn bus_event(bus: &mut Option<Bus>) {
    let Some(b) = bus else {
        return std::future::pending().await;
    };
    std::future::poll_fn(|cx| {
        use std::task::Poll;
        let owners = Pin::new(&mut b.owners).poll_next(cx);
        let changes = Pin::new(&mut b.changes).poll_next(cx);
        match (owners, changes) {
            (Poll::Pending, Poll::Pending) => Poll::Pending,
            _ => Poll::Ready(()),
        }
    })
    .await;
}

/// Attend un changement de layout KDE (vrai) ou la disparition de KDE (faux).
async fn next_layout(watcher: &mut Option<LayoutWatcher>) -> bool {
    match watcher {
        Some(w) => w.next().await.is_some(),
        None => std::future::pending().await,
    }
}

/// Attend une nouvelle préférence clair/sombre (`None` : portail disparu), jamais sans suivi.
async fn next_scheme(watcher: &mut Option<SchemeWatcher>) -> Option<bool> {
    match watcher {
        Some(w) => w.next().await,
        None => std::future::pending().await,
    }
}

/// Attend l'échéance si elle existe, sinon jamais.
async fn wait(deadline: &mut Option<Pin<Box<tokio::time::Sleep>>>) {
    match deadline {
        Some(sleep) => sleep.as_mut().await,
        None => std::future::pending().await,
    }
}

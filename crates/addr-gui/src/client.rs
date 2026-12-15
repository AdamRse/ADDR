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
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use addr_core::config::Config;
use addr_core::{Loadout, LoadoutId, Store, StoreError, WindowRule};
use addr_input::layout::{Keymap, LayoutWatcher};
use addr_ipc::{AddrProxy, BUS_NAME, OBJECT_PATH};
use tokio::sync::mpsc;
use zbus::export::futures_core::Stream;

use crate::appearance::{self, SchemeWatcher};
use crate::autostart;
use crate::edit::{self, Done, Edit};
use crate::instance;
use crate::portal::{self, Dialog, FileKind, PortalError};
use crate::settings::Setting;
use crate::tray::{Tray, TrayEvent, TrayLabels};
use crate::watch;

/// Délai au-delà duquel un démarrage du démon sans réponse est considéré comme raté.
const START_TIMEOUT: Duration = Duration::from_secs(10);

/// Regroupe les rafales d'événements de fichiers (écriture + renommage…) en une relecture.
const FILES_SETTLE: Duration = Duration::from_millis(80);

/// Unité systemd utilisateur du démon.
const DAEMON_UNIT: &str = "addrd.service";

/// Classe de fenêtre de l'interface elle-même (Wayland `app_id`), ignorée par la capture.
const SELF_CLASS: &str = crate::APP_ID;

/// Demande de l'interface au client.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Démarre le service utilisateur `addrd`.
    StartDaemon,
    /// Redémarre le service utilisateur `addrd` (le démarre s'il est arrêté).
    RestartDaemon,
    /// Arrête le service utilisateur `addrd`.
    StopDaemon,
    /// Rend un Loadout actif (identifiant).
    SelectLoadout(String),
    /// Modifie les fichiers des Loadouts.
    Edit(Edit),
    /// Importe un fichier choisi dans le dialogue natif.
    Import {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Importe un fichier dont l'humain a accepté les commandes (action `Exec`).
    ImportWithCommands(PathBuf),
    /// Choisit l'image de profil d'un Loadout dans le dialogue natif.
    ChooseImage {
        /// Loadout modifié.
        id: String,
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Exporte des Loadouts dans une archive `.addr` choisie dans le dialogue natif.
    Export {
        /// Loadouts exportés.
        ids: Vec<String>,
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Sauvegarde tous les Loadouts et réglages dans un fichier choisi dans le dialogue.
    Backup {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Remplace tous les Loadouts et réglages par une sauvegarde choisie dans le dialogue.
    Restore {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Ajoute à ce Loadout une règle pour la prochaine fenêtre activée (hors ADDR).
    CaptureWindow(String),
    /// Abandonne la capture en cours.
    CancelCapture,
    /// Modifie un réglage global (`config.toml`).
    SetSetting(Setting),
    /// Enregistre dans la mémoire de la souris les couleurs de ce Loadout (par le démon).
    SaveLighting(String),
    /// Active ou coupe le démarrage du démon à l'ouverture de session.
    SetAutostart(bool),
    /// Publie l'icône de la zone de notification avec ces textes, ou la retire (`None`).
    SetTray(Option<TrayLabels>),
}

/// Erreur à afficher (le texte est rédigé et traduit côté Slint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Démarrage du démon raté.
    StartDaemon,
    /// Choix du Loadout raté.
    SelectLoadout,
    /// Lecture des Loadouts ratée.
    ReadLoadouts,
    /// Modification refusée ou ratée.
    Edit,
    /// Import raté.
    Import,
    /// Export raté.
    Export,
    /// Dialogue de fichier indisponible.
    FileDialog,
    /// Réglage non enregistré.
    Settings,
    /// Sauvegarde ratée.
    Backup,
    /// Restauration refusée ou ratée.
    Restore,
    /// Couleurs non enregistrées dans la souris.
    SaveLighting,
    /// Redémarrage du démon raté.
    RestartDaemon,
    /// Arrêt du démon raté.
    StopDaemon,
}

/// Information à afficher (succès).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// Loadout importé (nom final, renommé pour éviter un doublon).
    Imported {
        /// Nom final.
        name: String,
        /// Vrai si le nom a été changé (« Nom (2) »).
        renamed: bool,
    },
    /// Export ckb-next ou iCue importé.
    ImportedForeign {
        /// Logiciel d'origine (« ckb-next »).
        source: String,
        /// Noms finaux des Loadouts créés.
        names: Vec<String>,
        /// Éléments ignorés ou à vérifier.
        warnings: Vec<String>,
    },
    /// Export écrit (chemin).
    Exported(String),
    /// Règle ajoutée par la capture (classe).
    Captured(String),
    /// Sauvegarde écrite.
    BackedUp {
        /// Fichier écrit.
        path: String,
        /// Loadouts illisibles, non sauvegardés.
        skipped: Vec<String>,
    },
    /// Sauvegarde restaurée ; l'état d'avant est copié dans ce fichier.
    Restored(String),
    /// Couleurs enregistrées dans la souris.
    LightingSaved,
    /// Démon redémarré : un nouveau processus a pris le nom D-Bus.
    DaemonRestarted,
}

/// Un Loadout du dossier, lisible ou non.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadoutEntry {
    /// Identifiant (nom du fichier).
    pub id: String,
    /// Contenu, ou le message d'erreur qui empêche de le lire.
    pub loadout: Result<Loadout, String>,
    /// Image de profil décodée (`None` : image par défaut).
    pub image: Option<crate::picture::Pixels>,
}

impl LoadoutEntry {
    /// Nom affiché (l'identifiant si le fichier est illisible).
    pub fn name(&self) -> &str {
        match &self.loadout {
            Ok(l) => &l.name,
            Err(_) => &self.id,
        }
    }
}

/// Ordre des listes de l'interface : `default` en tête, favoris, puis les autres (fichiers illisibles
/// compris) ; dans chaque groupe, par nom sans tenir compte de la casse.
pub fn display_order(loadouts: &mut [LoadoutEntry]) {
    loadouts.sort_by_cached_key(|e| {
        let group = match &e.loadout {
            _ if e.id == "default" => 0,
            Ok(l) if l.favorite => 1,
            _ => 2,
        };
        (group, e.name().to_lowercase(), e.id.clone())
    });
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
    /// Boutons non remappables sur la souris branchée (identifiants).
    pub fixed_buttons: Vec<String>,
    /// Couleurs enregistrées dans la souris branchée (`None` : inconnues ou illisibles).
    pub mouse_lighting: Option<addr_core::RgbSettings>,
    /// Identifiant du Loadout actif.
    pub active: String,
    /// Tous les Loadouts du dossier, dans l'ordre d'affichage ([`display_order`]).
    pub loadouts: Vec<LoadoutEntry>,
    /// Classe de la fenêtre active (vide = inconnue ou bureau).
    pub window_class: String,
    /// Backend de détection de fenêtre (vide = aucun).
    pub window_backend: String,
    /// Version du démon (vide si absent).
    pub version: String,
    /// Interface périmée : ADDR a été mis à jour depuis son lancement (à relancer).
    pub gui_outdated: bool,
}

/// Layout clavier actif, compilé.
#[derive(Debug, Clone)]
pub struct LayoutInfo {
    /// Traductions keycode ↔ libellé ↔ caractère.
    pub keymap: Arc<Keymap>,
    /// Origine (« KDE Plasma », « réglage manuel »…).
    pub source: String,
}

/// Message du client vers l'interface.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Update {
    /// Nouvel état.
    State(Snapshot),
    /// Démarrage du démon en cours (vrai) ou terminé (faux).
    Starting(bool),
    /// Redémarrage du démon en cours (vrai) ou terminé (faux).
    Restarting(bool),
    /// Arrêt du démon en cours (vrai) ou terminé (faux).
    Stopping(bool),
    /// Erreur et son détail technique.
    Error(ErrorKind, String),
    /// Succès à signaler.
    Notice(Notice),
    /// Nouveau Loadout créé (à sélectionner dans la page).
    Created(String),
    /// Le fichier à importer lance des commandes : à confirmer, sans rien écrire avant.
    ConfirmCommands {
        /// Fichier choisi (réimporté par [`Command::ImportWithCommands`]).
        path: PathBuf,
        /// Commandes, une par ligne (« side_3 : obs --startreplaybuffer »).
        commands: Vec<String>,
    },
    /// Capture de fenêtre en cours (vrai) ou terminée (faux).
    Capturing(bool),
    /// Layout clavier (au démarrage et à chaque changement).
    Layout(LayoutInfo),
    /// Réglages globaux (à chaque modification de `config.toml`).
    Config(Box<Config>),
    /// Préférence clair/sombre du bureau (vrai = sombre), au démarrage et à chaque changement.
    ColorScheme(bool),
    /// Démarrage du démon à l'ouverture de session (`None` : inconnu).
    Autostart(Option<bool>),
    /// Icône de la zone de notification publiée (vrai) ou absente.
    TrayActive(bool),
    /// Action demandée depuis l'icône ou par une seconde instance.
    Window(TrayEvent),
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

/// Fichier choisi dans le dialogue : pour quoi faire.
enum Purpose {
    Import,
    Image(String),
    Export(Vec<String>),
    Backup,
    Restore,
}

type DialogFuture = Pin<Box<dyn Future<Output = (Purpose, Result<Option<PathBuf>, PortalError>)>>>;

/// Capture de fenêtre en cours.
struct Capture {
    /// Loadout qui recevra la règle.
    loadout: String,
    /// Fenêtre active au moment de la demande (ignorée).
    initial: String,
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

/// Saute les modifications déjà en attente que la suivante rend inutiles (glissé d'un
/// curseur d'intensité) ; la première commande d'un autre type est mise de côté.
fn coalesce(
    mut edit: Edit,
    rx: &mut mpsc::UnboundedReceiver<Command>,
    queued: &mut VecDeque<Command>,
) -> Edit {
    if !queued.is_empty() {
        return edit;
    }
    while let Ok(next) = rx.try_recv() {
        match next {
            Command::Edit(newer) if edit.superseded_by(&newer) => edit = newer,
            other => {
                queued.push_back(other);
                break;
            }
        }
    }
    edit
}

struct Client<F> {
    store: Store,
    notify: F,
}

impl<F: Fn(Update)> Client<F> {
    async fn run(self, mut rx: mpsc::UnboundedReceiver<Command>) {
        let mut bus = match Bus::connect().await {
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
        let mut tray: Option<Tray> = None;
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

        let mut start_deadline: Option<Pin<Box<tokio::time::Sleep>>> = None;
        // Redémarrage en attente : délai, et propriétaire du nom D-Bus avant la demande.
        let mut restart_deadline: Option<Pin<Box<tokio::time::Sleep>>> = None;
        let mut restart_from: Option<String> = None;
        let mut stop_deadline: Option<Pin<Box<tokio::time::Sleep>>> = None;
        let mut files_deadline: Option<Pin<Box<tokio::time::Sleep>>> = None;
        let mut dialog: Option<DialogFuture> = None;
        let mut capture: Option<Capture> = None;
        let mut config_changed = false;
        // Commandes déjà sorties du canal, à traiter avant les suivantes (regroupement).
        let mut queued: VecDeque<Command> = VecDeque::new();

        let mut snap = self.publish(bus.as_ref()).await;
        loop {
            tokio::select! {
                cmd = next_command(&mut queued, &mut rx) => {
                    let Some(cmd) = cmd else { return };
                    match cmd {
                        Command::StartDaemon => {
                            let Some(b) = bus.as_ref().filter(|_| !snap.daemon_running) else { continue };
                            (self.notify)(Update::Starting(true));
                            match manage_daemon(&b.conn, "StartUnit").await {
                                Ok(()) => start_deadline = Some(Box::pin(tokio::time::sleep(START_TIMEOUT))),
                                Err(e) => {
                                    (self.notify)(Update::Starting(false));
                                    self.error(ErrorKind::StartDaemon, addr_ipc::error_message(&e));
                                }
                            }
                            continue;
                        }
                        Command::RestartDaemon => {
                            let Some(b) = bus.as_ref().filter(|_| restart_deadline.is_none()) else { continue };
                            restart_from = addr_ipc::daemon_owner(&b.conn).await.ok().flatten();
                            (self.notify)(Update::Restarting(true));
                            match manage_daemon(&b.conn, "RestartUnit").await {
                                Ok(()) => restart_deadline = Some(Box::pin(tokio::time::sleep(START_TIMEOUT))),
                                Err(e) => {
                                    (self.notify)(Update::Restarting(false));
                                    self.error(ErrorKind::RestartDaemon, addr_ipc::error_message(&e));
                                }
                            }
                            continue;
                        }
                        Command::StopDaemon => {
                            let Some(b) = bus.as_ref().filter(|_| snap.daemon_running && stop_deadline.is_none()) else { continue };
                            (self.notify)(Update::Stopping(true));
                            match manage_daemon(&b.conn, "StopUnit").await {
                                Ok(()) => stop_deadline = Some(Box::pin(tokio::time::sleep(START_TIMEOUT))),
                                Err(e) => {
                                    (self.notify)(Update::Stopping(false));
                                    self.error(ErrorKind::StopDaemon, addr_ipc::error_message(&e));
                                }
                            }
                            continue;
                        }
                        Command::SelectLoadout(id) => match bus.as_ref().filter(|_| snap.daemon_running) {
                            Some(b) => {
                                if let Err(e) = b.proxy.set_active_loadout(&id).await {
                                    self.error(ErrorKind::SelectLoadout, addr_ipc::error_message(&e));
                                }
                            }
                            None => self.select_direct(&id),
                        },
                        Command::SaveLighting(id) => {
                            let Some(b) = bus.as_ref().filter(|_| snap.daemon_running) else { continue };
                            match b.proxy.save_lighting(&id).await {
                                Ok(()) => (self.notify)(Update::Notice(Notice::LightingSaved)),
                                Err(e) => self.error(ErrorKind::SaveLighting, addr_ipc::error_message(&e)),
                            }
                        }
                        Command::Edit(e) => {
                            let e = coalesce(e, &mut rx, &mut queued);
                            self.edit(e, bus.as_ref(), snap.daemon_running).await;
                        }
                        Command::Import { title }
                        | Command::Export { title, .. }
                        | Command::ChooseImage { title, .. }
                        | Command::Backup { title }
                        | Command::Restore { title } if dialog.is_some() => {
                            log::debug!("dialogue déjà ouvert ({title})");
                            continue;
                        }
                        Command::Import { title } => {
                            let d = Dialog::Open { title, kind: FileKind::Loadout };
                            dialog = self.open_dialog(bus.as_ref(), Purpose::Import, d);
                            continue;
                        }
                        Command::ChooseImage { id, title } => {
                            let d = Dialog::Open { title, kind: FileKind::Image };
                            dialog = self.open_dialog(bus.as_ref(), Purpose::Image(id), d);
                            continue;
                        }
                        Command::Export { ids, title } => {
                            let stem = match ids.as_slice() {
                                [one] => one.as_str(),
                                _ => "loadouts",
                            };
                            let name = format!("{stem}.{}", addr_core::archive::EXTENSION);
                            let d = Dialog::Save { title, name, kind: FileKind::Loadout };
                            dialog = self.open_dialog(bus.as_ref(), Purpose::Export(ids), d);
                            continue;
                        }
                        Command::Backup { title } => {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |d| d.as_secs());
                            let name = addr_core::backup::dated_name("addr-backup", now);
                            let d = Dialog::Save { title, name, kind: FileKind::Backup };
                            dialog = self.open_dialog(bus.as_ref(), Purpose::Backup, d);
                            continue;
                        }
                        Command::Restore { title } => {
                            let d = Dialog::Open { title, kind: FileKind::Backup };
                            dialog = self.open_dialog(bus.as_ref(), Purpose::Restore, d);
                            continue;
                        }
                        Command::ImportWithCommands(path) => {
                            self.import(&path, true, bus.as_ref(), snap.daemon_running).await;
                            continue;
                        }
                        Command::CaptureWindow(loadout) => {
                            capture = Some(Capture { loadout, initial: snap.window_class.clone() });
                            (self.notify)(Update::Capturing(true));
                            continue;
                        }
                        Command::CancelCapture => {
                            if capture.take().is_some() {
                                (self.notify)(Update::Capturing(false));
                            }
                            continue;
                        }
                        Command::SetTray(labels) => {
                            if let Some(t) = tray.take() {
                                t.stop().await;
                            }
                            if let (Some(labels), Some(b)) = (labels, &bus) {
                                match Tray::start(&b.conn, labels, window_tx.clone()).await {
                                    Ok(t) => tray = Some(t),
                                    Err(e) => log::warn!("{e}"),
                                }
                            }
                            (self.notify)(Update::TrayActive(tray.is_some()));
                            continue;
                        }
                        Command::SetAutostart(on) => {
                            if let Some(b) = &bus {
                                if let Err(e) = autostart::set(&b.conn, on).await {
                                    self.error(ErrorKind::Settings, addr_ipc::error_message(&e));
                                }
                                (self.notify)(Update::Autostart(autostart::state(&b.conn).await));
                            }
                            continue;
                        }
                        Command::SetSetting(setting) => {
                            let daemon = setting.concerns_daemon();
                            match self.store.update_config(|c| setting.apply(c)) {
                                Ok(config) => {
                                    (self.notify)(Update::Config(Box::new(config)));
                                    if daemon {
                                        reload(bus.as_ref(), snap.daemon_running).await;
                                    }
                                }
                                Err(e) => self.error(ErrorKind::Settings, e.to_string()),
                            }
                            continue;
                        }
                    }
                }
                () = bus_event(&mut bus) => {}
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
                () = wait(&mut start_deadline) => {
                    start_deadline = None;
                    (self.notify)(Update::Starting(false));
                    self.error(ErrorKind::StartDaemon, "délai dépassé".into());
                    continue;
                }
                () = wait(&mut restart_deadline) => {
                    restart_deadline = None;
                    (self.notify)(Update::Restarting(false));
                    self.error(ErrorKind::RestartDaemon, "délai dépassé".into());
                    continue;
                }
                () = wait(&mut stop_deadline) => {
                    stop_deadline = None;
                    (self.notify)(Update::Stopping(false));
                    self.error(ErrorKind::StopDaemon, "délai dépassé".into());
                    continue;
                }
                (purpose, chosen) = wait_dialog(&mut dialog) => {
                    dialog = None;
                    self.file_chosen(purpose, chosen, bus.as_ref(), snap.daemon_running).await;
                }
            }
            snap = self.publish(bus.as_ref()).await;
            if snap.daemon_running && start_deadline.take().is_some() {
                (self.notify)(Update::Starting(false));
            }
            if !snap.daemon_running && stop_deadline.take().is_some() {
                (self.notify)(Update::Stopping(false));
            }
            if restart_deadline.is_some()
                && let Some(b) = bus.as_ref()
                && let Ok(owner) = addr_ipc::daemon_owner(&b.conn).await
                && is_restarted(restart_from.as_deref(), owner.as_deref())
            {
                restart_deadline = None;
                (self.notify)(Update::Restarting(false));
                (self.notify)(Update::Notice(Notice::DaemonRestarted));
            }
            if let Some(c) = &capture
                && is_capturable(&snap.window_class, &c.initial)
            {
                let loadout = c.loadout.clone();
                capture = None;
                (self.notify)(Update::Capturing(false));
                let class = snap.window_class.clone();
                let rule = WindowRule::exact(class.clone());
                if self
                    .edit(
                        Edit::AddRule { id: loadout, rule },
                        bus.as_ref(),
                        snap.daemon_running,
                    )
                    .await
                {
                    (self.notify)(Update::Notice(Notice::Captured(class)));
                }
                snap = self.publish(bus.as_ref()).await;
            }
        }
    }

    fn error(&self, kind: ErrorKind, detail: String) {
        (self.notify)(Update::Error(kind, detail));
    }

    /// Applique une modification puis prévient le démon. Renvoie vrai si elle a réussi.
    async fn edit(&self, edit: Edit, bus: Option<&Bus>, running: bool) -> bool {
        match edit::apply(&self.store, edit) {
            Ok(done) => {
                if let Done::Created(id) = done {
                    (self.notify)(Update::Created(id.to_string()));
                }
                reload(bus, running).await;
                true
            }
            Err(e) => {
                self.error(ErrorKind::Edit, e.to_string());
                false
            }
        }
    }

    /// Importe `path` ; un Loadout qui lance des commandes est d'abord soumis à l'humain.
    async fn import(&self, path: &Path, allow_commands: bool, bus: Option<&Bus>, running: bool) {
        let report = match edit::import(&self.store, path, allow_commands) {
            Ok(report) => report,
            Err(StoreError::CommandsNeedConfirmation(commands)) => {
                return (self.notify)(Update::ConfirmCommands {
                    path: path.to_owned(),
                    commands,
                });
            }
            Err(e) => return self.error(ErrorKind::Import, e.to_string()),
        };
        if let Some(first) = report.imported.first() {
            (self.notify)(Update::Created(first.id.to_string()));
        }
        let notice = match (report.source, report.imported.as_slice()) {
            (None, [one]) => Notice::Imported {
                name: one.name.clone(),
                renamed: one.renamed,
            },
            (source, all) => Notice::ImportedForeign {
                source: source.unwrap_or("ADDR").to_owned(),
                names: all.iter().map(|i| i.name.clone()).collect(),
                warnings: report.warnings,
            },
        };
        (self.notify)(Update::Notice(notice));
        reload(bus, running).await;
    }

    fn open_dialog(&self, bus: Option<&Bus>, purpose: Purpose, d: Dialog) -> Option<DialogFuture> {
        let Some(b) = bus else {
            self.error(ErrorKind::FileDialog, "bus de session introuvable".into());
            return None;
        };
        let conn = b.conn.clone();
        Some(Box::pin(async move {
            (purpose, portal::choose(&conn, d).await)
        }))
    }

    async fn file_chosen(
        &self,
        purpose: Purpose,
        chosen: Result<Option<PathBuf>, PortalError>,
        bus: Option<&Bus>,
        running: bool,
    ) {
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => return self.error(ErrorKind::FileDialog, e.to_string()),
        };
        match purpose {
            Purpose::Import => self.import(&path, false, bus, running).await,
            Purpose::Image(id) => {
                let e = Edit::SetImage {
                    id,
                    path: Some(path),
                };
                self.edit(e, bus, running).await;
            }
            Purpose::Export(ids) => match edit::export(&self.store, &ids, &path) {
                Ok(path) => {
                    (self.notify)(Update::Notice(Notice::Exported(path.display().to_string())))
                }
                Err(e) => self.error(ErrorKind::Export, e.to_string()),
            },
            Purpose::Backup => {
                let written = self.store.backup().and_then(|(text, skipped)| {
                    std::fs::write(&path, text)
                        .map(|()| skipped)
                        .map_err(|error| addr_core::StoreError::Io {
                            path: path.clone(),
                            error,
                        })
                });
                match written {
                    Ok(skipped) => (self.notify)(Update::Notice(Notice::BackedUp {
                        path: path.display().to_string(),
                        skipped,
                    })),
                    Err(e) => self.error(ErrorKind::Backup, e.to_string()),
                }
            }
            Purpose::Restore => match self.store.restore_file(&path) {
                Ok(restored) => {
                    let previous = restored.previous.display().to_string();
                    (self.notify)(Update::Notice(Notice::Restored(previous)));
                    reload(bus, running).await;
                }
                Err(e) => self.error(ErrorKind::Restore, e.to_string()),
            },
        }
    }

    /// Image de profil décodée ; illisible : journalisée, image par défaut.
    fn image(&self, id: &str) -> Option<crate::picture::Pixels> {
        let png = self.store.image(&id.parse().ok()?).ok()??;
        crate::picture::decode(&png)
            .inspect_err(|e| log::warn!("image de « {id} » : {e}"))
            .ok()
    }

    fn select_direct(&self, id: &str) {
        let result = id
            .parse::<LoadoutId>()
            .map_err(|e| e.to_string())
            .and_then(|id| self.store.set_active(&id).map_err(|e| e.to_string()));
        if let Err(e) = result {
            self.error(ErrorKind::SelectLoadout, e);
        }
    }

    /// Relit `config.toml` et l'envoie (fichier illisible : rien, l'erreur est journalisée).
    fn send_config(&self) {
        match self.store.read_config() {
            Ok(config) => (self.notify)(Update::Config(Box::new(config))),
            Err(e) => log::warn!("{e}"),
        }
    }

    /// Détecte le layout (réglage manuel, KDE, puis repli), le compile et l'envoie.
    async fn send_layout(&self) {
        let manual = self
            .store
            .read_config()
            .ok()
            .and_then(|c| c.keyboard_layout);
        let detected = addr_input::layout::detect(manual.as_ref()).await;
        let keymap = match Keymap::compile(&detected.layout) {
            Ok(k) => k,
            Err(e) => {
                log::warn!("{e} ; layout us utilisé");
                match Keymap::compile(&addr_core::KeyboardLayout::us()) {
                    Ok(k) => k,
                    Err(e) => return log::error!("layout us : {e}"),
                }
            }
        };
        (self.notify)(Update::Layout(LayoutInfo {
            keymap: Arc::new(keymap),
            source: detected.source.to_string(),
        }));
    }

    /// Relit l'état (démon s'il est présent, sinon fichiers) et le publie.
    async fn publish(&self, bus: Option<&Bus>) -> Snapshot {
        let mut snap = Snapshot {
            bus_available: bus.is_some(),
            ..Snapshot::default()
        };
        let mut active = None;
        if let Some(b) = bus {
            snap.daemon_running = matches!(addr_ipc::daemon_running(&b.conn).await, Ok(true));
            if snap.daemon_running {
                match read_daemon(&b.proxy, &mut snap).await {
                    Ok(id) => active = Some(id),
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
                    .map(|e| LoadoutEntry {
                        image: e.loadout.as_ref().ok().and_then(|_| self.image(&e.id)),
                        id: e.id,
                        loadout: e.loadout.map_err(|e| e.to_string()),
                    })
                    .collect();
                display_order(&mut snap.loadouts);
            }
            Err(e) => self.error(ErrorKind::ReadLoadouts, e.to_string()),
        }
        // Vérifié à chaque nouvel état (redémarrage du démon après une mise à jour…).
        snap.gui_outdated = is_outdated(&snap.version, env!("CARGO_PKG_VERSION"), exe_replaced());
        snap.active = active.unwrap_or_else(|| {
            self.store
                .active()
                .unwrap_or_else(|_| LoadoutId::default_id())
                .to_string()
        });
        (self.notify)(Update::State(snap.clone()));
        snap
    }
}

/// Fenêtre bonne à capturer : une vraie fenêtre, autre qu'ADDR et que celle du départ.
fn is_capturable(class: &str, initial: &str) -> bool {
    !class.is_empty() && class != initial && !class.eq_ignore_ascii_case(SELF_CLASS)
}

/// Interface à relancer : le démon a une autre version qu'elle (vide = démon absent,
/// inconnu), ou son propre programme a été remplacé sur le disque (réinstallation).
fn is_outdated(daemon_version: &str, own_version: &str, exe_replaced: bool) -> bool {
    exe_replaced || (!daemon_version.is_empty() && daemon_version != own_version)
}

/// Programme en cours remplacé sur le disque : l'ancien fichier, encore exécuté, a été
/// supprimé (le noyau ajoute « (deleted) » au lien `/proc/self/exe`).
fn exe_replaced() -> bool {
    std::fs::read_link("/proc/self/exe").is_ok_and(|p| p.to_string_lossy().ends_with(" (deleted)"))
}

/// Demande au démon de relire les fichiers (sans effet s'il est absent).
async fn reload(bus: Option<&Bus>, running: bool) {
    if let Some(b) = bus.filter(|_| running)
        && let Err(e) = b.proxy.reload().await
    {
        log::warn!("Reload : {}", addr_ipc::error_message(&e));
    }
}

/// Lit les propriétés du démon ; renvoie l'identifiant du Loadout actif.
async fn read_daemon(proxy: &AddrProxy<'_>, snap: &mut Snapshot) -> zbus::Result<String> {
    let active = proxy.active_loadout().await?;
    snap.mouse_connected = proxy.mouse_connected().await?;
    // Démon plus ancien sans cette propriété : aucun bouton bloqué en plus.
    snap.fixed_buttons = proxy.fixed_buttons().await.unwrap_or_default();
    // Démon plus ancien : couleurs inconnues.
    snap.mouse_lighting =
        addr_ipc::lighting_from_wire(&proxy.mouse_lighting().await.unwrap_or_default());
    snap.window_class = proxy.active_window().await?.0;
    snap.window_backend = proxy.window_backend().await?;
    snap.version = proxy.version().await?;
    Ok(active)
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

/// Attend la fermeture du dialogue ouvert, sinon jamais.
async fn wait_dialog(
    dialog: &mut Option<DialogFuture>,
) -> (Purpose, Result<Option<PathBuf>, PortalError>) {
    match dialog {
        Some(d) => d.as_mut().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_then_others_by_name() {
        let entry = |id: &str, name: &str, favorite: bool| {
            let mut l = Loadout::new(name);
            l.favorite = favorite;
            LoadoutEntry {
                id: id.into(),
                loadout: Ok(l),
                image: None,
            }
        };
        let mut list = vec![
            entry("default", "Défaut", false),
            LoadoutEntry {
                id: "broken".into(),
                loadout: Err("x".into()),
                image: None,
            },
            entry("zz", "zz", true),
            entry("b", "B", true),
            entry("a", "a", false),
            entry("c", "C", false),
            entry("aa", "AA", true),
        ];
        display_order(&mut list);
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["default", "aa", "b", "zz", "a", "broken", "c"]);
    }

    #[test]
    fn restart_needs_a_new_daemon() {
        assert!(!is_restarted(Some(":1.4"), Some(":1.4")));
        assert!(!is_restarted(Some(":1.4"), None));
        assert!(is_restarted(Some(":1.4"), Some(":1.9")));
        assert!(is_restarted(None, Some(":1.9")));
    }

    #[test]
    fn capture_skips_addr_and_the_starting_window() {
        assert!(is_capturable("cs2", "io.github.adamrse.Addr"));
        assert!(!is_capturable("io.github.adamrse.Addr", "org.kde.konsole"));
        assert!(!is_capturable("", "io.github.adamrse.Addr"));
        assert!(!is_capturable("org.kde.konsole", "org.kde.konsole"));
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

    #[test]
    fn unreadable_entry_is_named_by_its_id() {
        let ok = LoadoutEntry {
            id: "cs2".into(),
            loadout: Ok(Loadout::new("Counter-Strike 2")),
            image: None,
        };
        let broken = LoadoutEntry {
            id: "broken".into(),
            loadout: Err("illisible".into()),
            image: None,
        };
        assert_eq!(ok.name(), "Counter-Strike 2");
        assert_eq!(broken.name(), "broken");
    }
}

/// Essai réel du contrôle du démon (service `addrd` installé et actif, bus de session).
#[cfg(test)]
mod daemon_control {
    use super::*;
    use std::sync::mpsc as std_mpsc;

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

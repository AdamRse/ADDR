//! Démon ADDR (`addrd`) : applique le Loadout actif à la souris dès qu'elle est branchée,
//! et expose une API D-Bus (bus de session) aux clients (CLI, GUI, script KWin).
//!
//! Tout est piloté par événements sur un seul thread : socket udev, D-Bus (dont la fenêtre
//! active signalée par le script KWin), signaux Unix.
//! Au repos, le processus dort (0 % CPU).

mod apply;
mod apply_bragi;
mod corsair;
mod daemon;
mod dbus;
mod dpi;
mod dpi_bragi;
mod exec;
mod hotplug;
mod link;
mod notify;
mod presence;
mod remap;
mod rgb;
mod sleep;
mod window;

use std::process::ExitCode;

use addr_core::Store;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use zbus::object_server::InterfaceRef;

use crate::apply::ModelApplier;
use crate::daemon::Daemon;
use crate::dbus::Service;
use crate::hotplug::Hotplug;
use crate::sleep::SleepWatcher;

fn main() -> ExitCode {
    // Niveau `info` par défaut ; `RUST_LOG=debug addrd` pour le détail. Sortie : journal systemd.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp(None)
        .init();
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            log::error!("démarrage impossible : {e}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> anyhow::Result<()> {
    log::info!("addrd {} démarre", env!("CARGO_PKG_VERSION"));
    // Abonnement udev avant la première lecture : aucun branchement ne peut être manqué.
    let mut hotplug = Hotplug::new()?;
    // Actions DPI et Loadout déclenchées par les boutons : traitées par cette boucle.
    let (request_tx, mut requests) = mpsc::unbounded_channel();
    let daemon = Daemon::new(
        Store::open_default()?,
        Box::new(ModelApplier::new(request_tx)),
    )?;

    // Un seul démon à la fois : zbus remplace le propriétaire du nom par défaut, on l'interdit
    // (sinon deux démons piloteraient la souris). Le nom est pris **avant** de toucher à la
    // souris : une seconde instance s'arrête ici sans rien modifier.
    let conn = zbus::connection::Builder::session()
        .serve_at(
            addr_ipc::OBJECT_PATH,
            Service {
                daemon,
                window_backend: String::new(),
                notifier: notify::Notifier,
            },
        )
        .name(addr_ipc::BUS_NAME)
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .build()
        .await
        .map_err(|e| match e {
            zbus::Error::NameTaken => anyhow::anyhow!("un autre addrd tourne déjà"),
            e => anyhow::anyhow!("D-Bus ({}) : {e}", addr_ipc::BUS_NAME),
        })?;
    let service = conn
        .object_server()
        .interface::<_, Service>(addr_ipc::OBJECT_PATH)
        .await?;
    // Abonnement avant toute application : une sortie de veille n'est jamais manquée.
    let mut sleep = SleepWatcher::new().await;
    // Souris déjà branchée au démarrage.
    on_hotplug(&service).await;
    // Détection de fenêtre : le backend signale la fenêtre active (aussitôt, puis à chaque
    // changement) par D-Bus ou par ce canal.
    let (window_tx, mut windows) = mpsc::unbounded_channel();
    let mut watcher = window::start(&conn, &window_tx).await;
    // Aucun compositeur reconnu (démon lancé avant lui) : attente de son socket Wayland.
    let mut waiting = match &watcher {
        Some(w) => {
            set_window_backend(&service, w.name()).await;
            None
        }
        None => Some(Box::pin(window::wait_and_start(
            conn.clone(),
            window_tx.clone(),
        ))),
    };

    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;
    let mut sighup = signal(SignalKind::hangup())?;
    log::info!("prêt ({})", addr_ipc::BUS_NAME);

    let result = loop {
        tokio::select! {
            r = hotplug.next() => {
                if let Err(e) = r {
                    break Err(e.into());
                }
                on_hotplug(&service).await;
            }
            () = sleep.resumed() => on_resume(&service).await,
            Some(request) = requests.recv() => on_request(&service, &request).await,
            Some(window) = windows.recv() => on_window(&service, window, &conn).await,
            found = async { waiting.as_mut()?.await }, if waiting.is_some() => {
                waiting = None;
                match found {
                    Some(w) => {
                        set_window_backend(&service, w.name()).await;
                        watcher = Some(w);
                    }
                    None => log::info!("détection de fenêtre indisponible"),
                }
            }
            _ = sighup.recv() => on_reload(&service).await,
            _ = sigterm.recv() => break Ok(()),
            _ = sigint.recv() => break Ok(()),
        }
    };
    if let Some(w) = &mut watcher {
        w.stop().await;
    }
    // Libère toujours la souris, même après une erreur.
    service.get_mut().await.daemon.shutdown();
    log::info!("arrêt");
    result
}

async fn on_hotplug(service: &InterfaceRef<Service>) {
    let mut s = service.get_mut().await;
    let fixed = s.daemon.fixed_buttons();
    let lighting = s.daemon.mouse_lighting().cloned();
    if s.daemon.on_scan(hotplug::scan())
        && let Err(e) = s.mouse_connected_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
    if s.daemon.mouse_lighting() != lighting.as_ref()
        && let Err(e) = s.mouse_lighting_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
    // Change aussi quand une souris en remplace une autre d'un autre modèle.
    if s.daemon.fixed_buttons() != fixed
        && let Err(e) = s.fixed_buttons_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
}

async fn on_resume(service: &InterfaceRef<Service>) {
    let mut s = service.get_mut().await;
    let lighting = s.daemon.mouse_lighting().cloned();
    s.daemon.on_resume();
    // Couleurs enregistrées relues au rattachement.
    if s.daemon.mouse_lighting() != lighting.as_ref()
        && let Err(e) = s.mouse_lighting_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
}

async fn on_request(service: &InterfaceRef<Service>, request: &remap::Request) {
    let mut s = service.get_mut().await;
    let before = s.snapshot();
    if let Err(e) = s.daemon.handle_request(request) {
        log::warn!("{request:?} : {e}");
    }
    notify(service, &s, &before).await;
}

async fn on_window(
    service: &InterfaceRef<Service>,
    window: addr_core::WindowInfo,
    conn: &zbus::Connection,
) {
    let mut s = service.get_mut().await;
    let before = s.snapshot();
    s.on_window(window, conn);
    notify(service, &s, &before).await;
}

/// Publie le backend de détection de fenêtre démarré (propriété `WindowBackend`).
async fn set_window_backend(service: &InterfaceRef<Service>, name: &str) {
    let mut s = service.get_mut().await;
    s.window_backend = name.to_owned();
    if let Err(e) = s.window_backend_changed(service.signal_emitter()).await {
        log::warn!("signal D-Bus : {e}");
    }
}

async fn on_reload(service: &InterfaceRef<Service>) {
    log::info!("SIGHUP : rechargement");
    let mut s = service.get_mut().await;
    let before = s.snapshot();
    if let Err(e) = s.daemon.reload() {
        log::error!("{e}");
    }
    notify(service, &s, &before).await;
}

async fn notify(service: &InterfaceRef<Service>, s: &Service, before: &dbus::Snapshot) {
    if let Err(e) = s.notify(before, service.signal_emitter()).await {
        log::warn!("signal D-Bus : {e}");
    }
}

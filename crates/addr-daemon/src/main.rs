//! Démon ADDR (`addrd`) : applique le Loadout actif à la souris dès qu'elle est branchée,
//! et expose une API D-Bus (bus de session) aux clients (CLI, GUI, script KWin).
//!
//! Tout est piloté par événements sur un seul thread : socket udev, D-Bus, signaux Unix.
//! Au repos, le processus dort (0 % CPU).

mod apply;
mod corsair;
mod daemon;
mod dbus;
mod dpi;
mod hotplug;
mod presence;
mod remap;

use std::process::ExitCode;

use addr_core::Store;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use zbus::object_server::InterfaceRef;

use crate::apply::RemapApplier;
use crate::daemon::Daemon;
use crate::dbus::Service;
use crate::hotplug::Hotplug;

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
        Box::new(RemapApplier::new(request_tx)),
    )?;

    // Un seul démon à la fois : zbus remplace le propriétaire du nom par défaut, on l'interdit
    // (sinon deux démons piloteraient la souris). Le nom est pris **avant** de toucher à la
    // souris : une seconde instance s'arrête ici sans rien modifier.
    let conn = zbus::connection::Builder::session()
        .serve_at(addr_ipc::OBJECT_PATH, Service { daemon })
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
    // Souris déjà branchée au démarrage.
    on_hotplug(&service).await;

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
            Some(request) = requests.recv() => on_request(&service, &request).await,
            _ = sighup.recv() => on_reload(&service).await,
            _ = sigterm.recv() => break Ok(()),
            _ = sigint.recv() => break Ok(()),
        }
    };
    // Libère toujours la souris, même après une erreur.
    service.get_mut().await.daemon.shutdown();
    log::info!("arrêt");
    result
}

async fn on_hotplug(service: &InterfaceRef<Service>) {
    let mut s = service.get_mut().await;
    if s.daemon.on_scan(hotplug::scan())
        && let Err(e) = s.mouse_connected_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
}

async fn on_request(service: &InterfaceRef<Service>, request: &remap::Request) {
    let mut s = service.get_mut().await;
    let before = s.daemon.active().clone();
    if let Err(e) = s.daemon.handle_request(request) {
        log::warn!("{request:?} : {e}");
    }
    if *s.daemon.active() != before
        && let Err(e) = s.active_loadout_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
}

async fn on_reload(service: &InterfaceRef<Service>) {
    log::info!("SIGHUP : rechargement");
    let mut s = service.get_mut().await;
    let before = s.daemon.active().clone();
    if let Err(e) = s.daemon.reload() {
        log::error!("{e}");
    }
    if *s.daemon.active() != before
        && let Err(e) = s.active_loadout_changed(service.signal_emitter()).await
    {
        log::warn!("signal D-Bus : {e}");
    }
}

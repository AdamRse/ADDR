//! Relie le client du démon ([`crate::client`]) au `global Status` Slint : les mises à jour
//! arrivent du thread du client et sont appliquées dans la boucle d'événements de Slint ; les
//! callbacks de l'interface deviennent des [`Command`].

use std::rc::Rc;

use addr_core::Store;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::client::{self, Command, ErrorKind, Snapshot, Update};
use crate::ui;

/// Démarre le client et branche l'état et les actions sur la fenêtre.
pub fn connect(window: &ui::AppWindow, store: Store) -> std::io::Result<()> {
    let weak = window.as_weak();
    let tx = client::spawn(store, move |update| {
        // Fenêtre fermée : la mise à jour est simplement perdue.
        let _ = weak.upgrade_in_event_loop(move |w| apply(&w, update));
    })?;

    let status = window.global::<ui::Status>();
    let send = Rc::new(move |cmd: Command| {
        if tx.send(cmd).is_err() {
            log::error!("client du démon arrêté");
        }
    });
    let s = Rc::clone(&send);
    status.on_start_daemon(move || s(Command::StartDaemon));
    status.on_select_loadout(move |id| send(Command::SelectLoadout(id.into())));
    Ok(())
}

fn apply(window: &ui::AppWindow, update: Update) {
    let status = window.global::<ui::Status>();
    match update {
        Update::State(snap) => apply_snapshot(&status, snap),
        Update::Starting(on) => status.set_daemon_starting(on),
        Update::Error(kind, detail) => {
            status.set_error_detail(detail.into());
            status.set_error(match kind {
                ErrorKind::StartDaemon => ui::ErrorKind::StartDaemon,
                ErrorKind::SelectLoadout => ui::ErrorKind::SelectLoadout,
                ErrorKind::ReadLoadouts => ui::ErrorKind::ReadLoadouts,
            });
        }
    }
}

fn apply_snapshot(status: &ui::Status<'_>, snap: Snapshot) {
    status.set_bus_available(snap.bus_available);
    status.set_daemon_running(snap.daemon_running);
    status.set_mouse_connected(snap.mouse_connected);
    status.set_active_loadout_id(snap.active.id.into());
    status.set_active_loadout_name(snap.active.name.into());
    status.set_window_class(snap.window_class.into());
    status.set_window_backend(snap.window_backend.into());
    status.set_version(snap.version.into());
    let items: Vec<ui::SelectItem> = snap
        .loadouts
        .into_iter()
        .map(|l| ui::SelectItem {
            id: SharedString::from(l.id),
            text: SharedString::from(l.name),
        })
        .collect();
    status.set_loadouts(ModelRc::new(VecModel::from(items)));
}

//! Relie le client du démon ([`crate::client`]) à l'interface : les mises à jour arrivent du
//! thread du client et sont appliquées dans la boucle d'événements de Slint (`global Status`,
//! puis les pages via [`crate::pages`]) ; les callbacks deviennent des [`Command`].

use std::cell::RefCell;
use std::rc::Rc;

use addr_core::Store;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::client::{self, Command, ErrorKind, Notice, Snapshot, Update};
use crate::pages::{self, Pages, Shared};
use crate::settings;
use crate::ui;

/// Démarre le client et branche l'état et les actions sur la fenêtre.
pub fn connect(window: &ui::AppWindow, store: Store) -> std::io::Result<()> {
    let weak = window.as_weak();
    let tx = client::spawn(store, move |update| {
        // Fenêtre fermée : la mise à jour est simplement perdue.
        let _ = weak.upgrade_in_event_loop(move |w| {
            if let Some(pages) = STATE.with(|s| s.borrow().clone()) {
                apply(&w, &pages, update);
            }
        });
    })?;

    let send = move |cmd: Command| {
        if tx.send(cmd).is_err() {
            log::error!("client du démon arrêté");
        }
    };
    let pages: Shared = Rc::new(RefCell::new(Pages::new(send)));
    STATE.with(|s| s.replace(Some(Rc::clone(&pages))));
    pages::connect(window, &pages);
    settings::connect(window, &pages);

    let status = window.global::<ui::Status>();
    let p = Rc::clone(&pages);
    status.on_start_daemon(move || p.borrow().send(Command::StartDaemon));
    let p = Rc::clone(&pages);
    status.on_restart_daemon(move || p.borrow().send(Command::RestartDaemon));
    let p = Rc::clone(&pages);
    status.on_stop_daemon(move || p.borrow().send(Command::StopDaemon));
    let p = Rc::clone(&pages);
    status.on_select_loadout(move |id| p.borrow().send(Command::SelectLoadout(id.into())));
    Ok(())
}

thread_local! {
    /// État des pages, retrouvé par les mises à jour du client (thread de Slint : l'état
    /// n'est pas `Send`, il ne peut pas voyager avec la mise à jour).
    static STATE: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

fn apply(window: &ui::AppWindow, pages: &Shared, update: Update) {
    let status = window.global::<ui::Status>();
    match update {
        Update::State(snap) => {
            apply_snapshot(&status, &snap);
            let names = snap
                .loadouts
                .iter()
                .map(|l| (l.id.clone(), l.name().to_owned()));
            settings::on_loadouts(window, names.collect());
            pages::on_snapshot(window, pages, snap);
        }
        Update::Starting(on) => status.set_daemon_starting(on),
        Update::Restarting(on) => status.set_daemon_restarting(on),
        Update::Stopping(on) => status.set_daemon_stopping(on),
        Update::Error(kind, detail) => {
            status.set_error_detail(detail.into());
            status.set_error(match kind {
                ErrorKind::StartDaemon => ui::ErrorKind::StartDaemon,
                ErrorKind::SelectLoadout => ui::ErrorKind::SelectLoadout,
                ErrorKind::ReadLoadouts => ui::ErrorKind::ReadLoadouts,
                ErrorKind::Edit => ui::ErrorKind::Edit,
                ErrorKind::Import => ui::ErrorKind::Import,
                ErrorKind::Export => ui::ErrorKind::Export,
                ErrorKind::FileDialog => ui::ErrorKind::FileDialog,
                ErrorKind::Settings => ui::ErrorKind::Settings,
                ErrorKind::Backup => ui::ErrorKind::Backup,
                ErrorKind::Restore => ui::ErrorKind::Restore,
                ErrorKind::SaveLighting => ui::ErrorKind::SaveLighting,
                ErrorKind::RestartDaemon => ui::ErrorKind::RestartDaemon,
                ErrorKind::StopDaemon => ui::ErrorKind::StopDaemon,
            });
        }
        Update::Notice(notice) => {
            let mut warnings = String::new();
            let (kind, detail) = match notice {
                Notice::ImportedForeign {
                    source,
                    names,
                    warnings: list,
                } => {
                    warnings = list.join("\n");
                    let detail = format!("{source} → {}", names.join(", "));
                    (ui::NoticeKind::ImportedForeign, detail)
                }
                Notice::Imported {
                    name,
                    renamed: false,
                } => (ui::NoticeKind::Imported, name),
                Notice::Imported {
                    name,
                    renamed: true,
                } => (ui::NoticeKind::ImportedRenamed, name),
                Notice::Exported(path) => (ui::NoticeKind::Exported, path),
                Notice::Captured(class) => (ui::NoticeKind::Captured, class),
                Notice::BackedUp { path, skipped } => {
                    warnings = skipped.join(", ");
                    (ui::NoticeKind::BackedUp, path)
                }
                Notice::Restored(previous) => (ui::NoticeKind::Restored, previous),
                Notice::LightingSaved => (ui::NoticeKind::LightingSaved, String::new()),
                Notice::DaemonRestarted => (ui::NoticeKind::DaemonRestarted, String::new()),
            };
            status.set_notice_detail(detail.into());
            status.set_notice_warnings(warnings.into());
            status.set_notice(kind);
        }
        Update::Created(id) => pages::on_created(window, pages, id),
        Update::ConfirmCommands { path, commands } => {
            pages::on_confirm_commands(window, pages, path, &commands);
        }
        Update::Capturing(on) => window.global::<ui::Loadouts>().set_capturing(on),
        Update::Layout(layout) => pages::on_layout(window, pages, layout),
        Update::Config(config) => settings::on_config(window, &config),
        Update::ColorScheme(dark) => settings::on_color_scheme(window, dark),
        Update::TrayActive(on) => settings::on_tray_active(window, on),
        Update::Window(event) => settings::on_window_event(window, event),
        Update::Autostart(state) => {
            let g = window.global::<ui::Settings>();
            g.set_autostart_known(state.is_some());
            g.set_autostart(state.unwrap_or(false));
        }
    }
}

fn apply_snapshot(status: &ui::Status<'_>, snap: &Snapshot) {
    status.set_bus_available(snap.bus_available);
    status.set_daemon_running(snap.daemon_running);
    status.set_mouse_connected(snap.mouse_connected);
    let active_name = snap
        .loadouts
        .iter()
        .find(|l| l.id == snap.active)
        .map_or(snap.active.as_str(), |l| l.name());
    status.set_active_loadout_name(active_name.into());
    status.set_active_loadout_id(snap.active.as_str().into());
    status.set_window_class(snap.window_class.as_str().into());
    status.set_window_backend(snap.window_backend.as_str().into());
    status.set_version(snap.version.as_str().into());
    status.set_gui_outdated(snap.gui_outdated);
    let items: Vec<ui::SelectItem> = snap
        .loadouts
        .iter()
        .filter(|l| l.loadout.is_ok())
        .map(|l| ui::SelectItem {
            id: SharedString::from(l.id.as_str()),
            text: SharedString::from(l.name()),
        })
        .collect();
    status.set_loadouts(ModelRc::new(VecModel::from(items)));
}

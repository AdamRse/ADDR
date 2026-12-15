//! Page DPI : paliers du Loadout ouvert.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Shared, slint_color};
use crate::client::Command;
use crate::edit::Edit;
use crate::ui;

use crate::dpi;

/// Remplit la page DPI pour le Loadout ouvert.
pub(super) fn refresh_dpi(window: &ui::AppWindow, settings: Option<&addr_core::DpiSettings>) {
    let g = window.global::<ui::Dpi>();
    g.set_custom(settings.is_some());
    let empty = addr_core::DpiSettings::default();
    let d = settings.unwrap_or(&empty);
    let stages: Vec<ui::StageRow> = d
        .stages
        .iter()
        .map(|s| ui::StageRow {
            dpi: s.dpi.to_string().into(),
            hex: s.color.map(|c| c.to_string()).unwrap_or_default().into(),
            color: s.color.map(slint_color).unwrap_or_default(),
        })
        .collect();
    g.set_stages(ModelRc::new(VecModel::from(stages)));
    g.set_start(
        dpi::start_index(d)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(-1),
    );
    let text = |v: Option<String>| slint::SharedString::from(v.unwrap_or_default());
    g.set_sniper(text(d.sniper.map(|v| v.to_string())));
    g.set_lift(text(d.lift.map(|v| v.to_string())));
    g.set_snap(text(
        d.angle_snap
            .map(|on| (if on { "on" } else { "off" }).to_owned()),
    ));
}

pub(super) fn connect_dpi(window: &ui::AppWindow, pages: &Shared) {
    let g = window.global::<ui::Dpi>();
    let edit = |pages: &Shared| {
        let p = Rc::clone(pages);
        move |e: Edit| p.borrow().send(Command::Edit(e))
    };
    let send = edit(pages);
    g.on_customize(move |id| send(Edit::CustomizeDpi { id: id.into() }));
    let send = edit(pages);
    g.on_reset(move |id| send(Edit::ClearDpi { id: id.into() }));
    let send = edit(pages);
    g.on_change(move |id, field, index, value| {
        let Some(change) = dpi::parse(&field, index, &value) else {
            return false;
        };
        send(Edit::ChangeDpi {
            id: id.into(),
            change,
        });
        true
    });
}

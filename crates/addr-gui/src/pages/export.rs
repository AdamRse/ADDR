//! Fenêtre d'export des Loadouts.

use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::{Shared, count};
use crate::client::Command;
use crate::ui;

/// Fenêtre d'export : cases à cocher, puis dialogue d'enregistrement de l'archive.
pub(super) fn connect_export(window: &ui::AppWindow, pages: &Shared) {
    let lo = window.global::<ui::Loadouts>();
    let w = window.as_weak();
    lo.on_open_export(move || {
        let Some(w) = w.upgrade() else { return };
        let lo = w.global::<ui::Loadouts>();
        let selected = lo.get_selected_id();
        let rows: Vec<ui::ExportRow> = lo
            .get_rows()
            .iter()
            .filter(|r| r.error.is_empty())
            .map(|r| ui::ExportRow {
                checked: r.id == selected,
                id: r.id,
                name: r.name,
            })
            .collect();
        lo.set_export_count(count(rows.iter().filter(|r| r.checked).count()));
        lo.set_export_rows(ModelRc::new(VecModel::from(rows)));
    });
    let w = window.as_weak();
    lo.on_toggle_export(move |index, checked| {
        let Some(w) = w.upgrade() else { return };
        let lo = w.global::<ui::Loadouts>();
        let rows = lo.get_export_rows();
        let set = |i: usize| {
            if let Some(mut row) = rows.row_data(i) {
                row.checked = checked;
                rows.set_row_data(i, row);
            }
        };
        match usize::try_from(index) {
            Ok(i) => set(i),
            Err(_) => (0..rows.row_count()).for_each(set),
        }
        lo.set_export_count(count(rows.iter().filter(|r| r.checked).count()));
    });
    let w = window.as_weak();
    lo.on_close_export(move || {
        if let Some(w) = w.upgrade() {
            w.global::<ui::Loadouts>()
                .set_export_rows(ModelRc::new(VecModel::default()));
        }
    });
    let w = window.as_weak();
    let p = Rc::clone(pages);
    lo.on_export(move |title| {
        let Some(w) = w.upgrade() else { return };
        let lo = w.global::<ui::Loadouts>();
        let ids: Vec<String> = lo
            .get_export_rows()
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.id.into())
            .collect();
        lo.set_export_rows(ModelRc::new(VecModel::default()));
        if !ids.is_empty() {
            p.borrow().send(Command::Export {
                ids,
                title: title.into(),
            });
        }
    });
}

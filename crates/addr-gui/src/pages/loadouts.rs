//! Page Loadouts : liste, création, copie, suppression, import et règles de fenêtre.

use std::rc::Rc;

use slint::{ComponentHandle, Model};

use super::export::connect_export;
use super::{Shared, rule_of, select};
use crate::client::Command;
use crate::edit::Edit;
use crate::{search, ui};

pub(super) fn connect_loadouts(window: &ui::AppWindow, pages: &Shared) {
    let lo = window.global::<ui::Loadouts>();
    let weak = window.as_weak();
    let p = Rc::clone(pages);
    lo.on_select(move |id| {
        if let Some(w) = weak.upgrade() {
            select(&w, &p.borrow(), &id);
        }
    });
    lo.on_matches(|name, query| search::matches(&name, &query));
    lo.on_count_matches(|rows, query| {
        let n = rows
            .iter()
            .filter(|r| search::matches(&r.name, &query))
            .count();
        i32::try_from(n).unwrap_or(i32::MAX)
    });
    let edit = |pages: &Shared| {
        let p = Rc::clone(pages);
        move |e: Edit| p.borrow().send(Command::Edit(e))
    };
    let send = edit(pages);
    lo.on_create(move |name| send(Edit::Create { name: name.into() }));
    let send = edit(pages);
    lo.on_duplicate(move |id, name| {
        send(Edit::Duplicate {
            id: id.into(),
            name: name.into(),
        })
    });
    let send = edit(pages);
    lo.on_rename(move |id, name| {
        send(Edit::Rename {
            id: id.into(),
            name: name.into(),
        })
    });
    let send = edit(pages);
    lo.on_remove(move |id| send(Edit::Remove { id: id.into() }));
    let send = edit(pages);
    lo.on_set_favorite(move |id, on| send(Edit::SetFavorite { id: id.into(), on }));
    let send = edit(pages);
    lo.on_add_rule(move |id, rule| {
        send(Edit::AddRule {
            id: id.into(),
            rule: rule_of(&rule),
        })
    });
    let send = edit(pages);
    lo.on_set_rule(move |id, index, rule| {
        if let Ok(index) = usize::try_from(index) {
            send(Edit::SetRule {
                id: id.into(),
                index,
                rule: rule_of(&rule),
            });
        }
    });
    let send = edit(pages);
    lo.on_remove_rule(move |id, index| {
        if let Ok(index) = usize::try_from(index) {
            send(Edit::RemoveRule {
                id: id.into(),
                index,
            });
        }
    });
    let cmd = |pages: &Shared| {
        let p = Rc::clone(pages);
        move |c: Command| p.borrow().send(c)
    };
    let send = cmd(pages);
    lo.on_capture(move |id| send(Command::CaptureWindow(id.into())));
    let send = cmd(pages);
    lo.on_cancel_capture(move || send(Command::CancelCapture));
    let send = cmd(pages);
    lo.on_choose_image(move |id, title| {
        send(Command::ChooseImage {
            id: id.into(),
            title: title.into(),
        })
    });
    let send = edit(pages);
    lo.on_remove_image(move |id| {
        send(Edit::SetImage {
            id: id.into(),
            path: None,
        })
    });
    let send = cmd(pages);
    lo.on_import(move |title| {
        send(Command::Import {
            title: title.into(),
        })
    });
    let p = Rc::clone(pages);
    let w = window.as_weak();
    lo.on_confirm_import(move |accepted| {
        let path = p.borrow_mut().pending_import.take();
        if let Some(w) = w.upgrade() {
            w.global::<ui::Loadouts>().set_import_commands("".into());
        }
        if let (true, Some(path)) = (accepted, path) {
            p.borrow().send(Command::ImportWithCommands(path));
        }
    });
    connect_export(window, pages);
}

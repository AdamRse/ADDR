//! Éditeur de binding : ouverture, formulaire, étapes de séquence et enregistrement.

use std::rc::Rc;

use addr_core::{ActionKind, Button, KeyCode, Modifier, StepInput, StepKind};
use slint::{ComponentHandle, Model, SharedString};

use super::recorder::bind_recorder;
use super::{Pages, Shared, count};
use crate::capture::{KeyCapture, KeyInput};
use crate::client::Command;
use crate::edit::Edit;
use crate::editor::{Draft, DraftError, Mode, StepDraft};
use crate::ui;

use crate::editor;

pub(super) fn connect_editor(window: &ui::AppWindow, pages: &Shared) {
    let ed = window.global::<ui::Editor>();
    bind_recorder(window, pages);

    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_open(move |button| {
        if let Some(w) = weak.upgrade() {
            open_editor(&w, &mut p.borrow_mut(), &button);
        }
    });
    let weak = window.as_weak();
    ed.on_cancel(move || {
        if let Some(w) = weak.upgrade() {
            close_editor(&w);
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_save(move || {
        if let Some(w) = weak.upgrade() {
            save(&w, &p.borrow());
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_key_event(move |text, ctrl, shift, alt, meta, pressed| {
        let Some(w) = weak.upgrade() else {
            return false;
        };
        let mut p = p.borrow_mut();
        let p = &mut *p;
        let Some(layout) = &p.layout else {
            return false;
        };
        let input = KeyInput {
            text: &text,
            ctrl,
            shift,
            alt,
            meta,
            pressed,
        };
        match p.capture.on_event(input, &layout.keymap) {
            Some(chord) => {
                set_key(&w, p, chord.key, Some(&chord.modifiers));
                true
            }
            None => false,
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_pick_key(move |code| {
        let key = u16::try_from(code).ok().and_then(KeyCode::from_code);
        if let (Some(w), Some(key)) = (weak.upgrade(), key) {
            w.global::<ui::Editor>().set_capturing(false);
            set_key(&w, &p.borrow(), key, None);
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_add_step(move || {
        let p = p.borrow();
        p.steps.push(step_row(&p, &StepDraft::default()));
        if let Some(w) = weak.upgrade() {
            // Le nouveau pas reçoit la prochaine touche cliquée ou capturée.
            w.global::<ui::Editor>()
                .set_key_target(count(p.steps.row_count() - 1));
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_remove_step(move |index| {
        let p = p.borrow();
        let Ok(i) = usize::try_from(index) else {
            return;
        };
        if i < p.steps.row_count() {
            p.steps.remove(i);
        }
        if let Some(w) = weak.upgrade() {
            let ed = w.global::<ui::Editor>();
            let target = ed.get_key_target();
            if target == index {
                ed.set_key_target(-1);
                ed.set_capturing(false);
            } else if target > index {
                ed.set_key_target(target - 1);
            }
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_move_step(move |index, delta| {
        let p = p.borrow();
        let n = p.steps.row_count();
        let (Ok(a), Ok(b)) = (usize::try_from(index), usize::try_from(index + delta)) else {
            return;
        };
        if a >= n || b >= n {
            return;
        }
        let (ra, rb) = (p.steps.row_data(a), p.steps.row_data(b));
        if let (Some(ra), Some(rb)) = (ra, rb) {
            p.steps.set_row_data(a, rb);
            p.steps.set_row_data(b, ra);
        }
        if let Some(w) = weak.upgrade() {
            let ed = w.global::<ui::Editor>();
            if ed.get_key_target() == index {
                ed.set_key_target(index + delta);
            }
        }
    });
    let p = Rc::clone(pages);
    ed.on_set_step(move |index, row| {
        let p = p.borrow();
        if let Ok(i) = usize::try_from(index)
            && i < p.steps.row_count()
        {
            p.steps.set_row_data(i, row);
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_add_text(move |text, delay| {
        let Some(w) = weak.upgrade() else { return };
        let p = p.borrow();
        let ed = w.global::<ui::Editor>();
        let Some(layout) = &p.layout else { return };
        let delay = delay.trim().parse().unwrap_or(0);
        match editor::text_steps(&layout.keymap, &text, delay) {
            Ok(steps) => {
                for s in &steps {
                    p.steps.push(step_row(&p, s));
                }
                ed.set_error(ui::EditorError::None);
            }
            Err(e) => {
                ed.set_error_detail(e.to_string().into());
                ed.set_error(ui::EditorError::Untypable);
            }
        }
    });
}

/// Remplit le formulaire avec le binding actuel du bouton.
fn open_editor(window: &ui::AppWindow, p: &mut Pages, button: &str) {
    let Ok(button) = button.parse::<Button>() else {
        return;
    };
    let Some((_, Ok(loadout))) = p.selected(window) else {
        return;
    };
    let draft = Draft::from_binding(loadout.bindings.get(&button));
    let ed = window.global::<ui::Editor>();
    let index = Button::ALL.iter().position(|b| *b == button).unwrap_or(0);
    ed.set_row_index(count(index));
    ed.set_button(button.id().into());
    ed.set_label(draft.label.as_str().into());
    ed.set_kind(draft.kind.unwrap_or_default().id().into());
    ed.set_key_code(draft.key.map_or(0, |k| i32::from(k.code())));
    ed.set_key_label(
        draft
            .key
            .map(|k| p.key_label(k, &[]))
            .unwrap_or_default()
            .into(),
    );
    let has = |m| draft.modifiers.contains(&m);
    ed.set_mod_ctrl(has(Modifier::Ctrl));
    ed.set_mod_shift(has(Modifier::Shift));
    ed.set_mod_alt(has(Modifier::Alt));
    ed.set_mod_altgr(has(Modifier::AltGr));
    ed.set_mod_super(has(Modifier::Super));
    ed.set_mouse_button(editor::mouse_id(draft.mouse).into());
    ed.set_dpi_custom(draft.dpi_custom);
    ed.set_dpi(draft.dpi.as_str().into());
    ed.set_target_loadout(draft.loadout.as_str().into());
    ed.set_command(draft.command.as_str().into());
    ed.set_mode(draft.mode.id().into());
    ed.set_times(draft.times.as_str().into());
    let rows: Vec<ui::StepRow> = draft.steps.iter().map(|s| step_row(p, s)).collect();
    p.steps.set_vec(rows);
    ed.set_key_target(-1);
    ed.set_capturing(false);
    ed.set_recording(false);
    ed.set_error(ui::EditorError::None);
    p.capture = KeyCapture::default();
    p.recorder = None;
}

pub(super) fn close_editor(window: &ui::AppWindow) {
    let ed = window.global::<ui::Editor>();
    ed.set_button(SharedString::new());
    ed.set_capturing(false);
    ed.set_recording(false);
    ed.set_error(ui::EditorError::None);
}

/// Pose une touche sur la cible (touche de l'action, ou pas de séquence).
/// `modifiers` : ceux de la capture (remplacent les cases cochées) ; `None` = inchangés.
fn set_key(window: &ui::AppWindow, p: &Pages, key: KeyCode, modifiers: Option<&[Modifier]>) {
    let ed = window.global::<ui::Editor>();
    let target = ed.get_key_target();
    let code = i32::from(key.code());
    if let Ok(i) = usize::try_from(target) {
        if let Some(mut row) = p.steps.row_data(i) {
            row.input = "key".into();
            row.key_code = code;
            row.key_label = p.key_label(key, &[]).into();
            p.steps.set_row_data(i, row);
        }
        return;
    }
    ed.set_key_code(code);
    ed.set_key_label(p.key_label(key, &[]).into());
    if let Some(mods) = modifiers {
        let has = |m| mods.contains(&m);
        ed.set_mod_ctrl(has(Modifier::Ctrl));
        ed.set_mod_shift(has(Modifier::Shift));
        ed.set_mod_alt(has(Modifier::Alt));
        ed.set_mod_altgr(has(Modifier::AltGr));
        ed.set_mod_super(has(Modifier::Super));
    }
}

/// Libellés du formulaire après un changement de layout.
pub(super) fn relabel_editor(window: &ui::AppWindow, p: &Pages) {
    let ed = window.global::<ui::Editor>();
    if let Some(key) = u16::try_from(ed.get_key_code())
        .ok()
        .and_then(KeyCode::from_code)
    {
        ed.set_key_label(p.key_label(key, &[]).into());
    }
    for i in 0..p.steps.row_count() {
        if let Some(mut row) = p.steps.row_data(i)
            && let Some(key) = u16::try_from(row.key_code)
                .ok()
                .and_then(KeyCode::from_code)
        {
            row.key_label = p.key_label(key, &[]).into();
            p.steps.set_row_data(i, row);
        }
    }
}

pub(super) fn step_row(p: &Pages, s: &StepDraft) -> ui::StepRow {
    let (input, key_code, key_label) = match s.input {
        Some(StepInput::Key(k)) => ("key", i32::from(k.code()), p.key_label(k, &[])),
        Some(StepInput::Button(b)) => (editor::mouse_id(b), 0, String::new()),
        None => ("key", 0, String::new()),
    };
    ui::StepRow {
        kind: match s.kind {
            StepKind::Press => 0,
            StepKind::Release => 1,
            StepKind::Tap => 2,
        },
        input: input.into(),
        key_code,
        key_label: key_label.into(),
        delay: s.delay.as_str().into(),
    }
}

fn step_draft(row: &ui::StepRow) -> StepDraft {
    let input = if row.input == "key" {
        u16::try_from(row.key_code)
            .ok()
            .and_then(KeyCode::from_code)
            .map(StepInput::Key)
    } else {
        editor::mouse_from_id(&row.input).map(StepInput::Button)
    };
    StepDraft {
        kind: match row.kind {
            0 => StepKind::Press,
            1 => StepKind::Release,
            _ => StepKind::Tap,
        },
        input,
        delay: row.delay.to_string(),
    }
}

/// Lit le formulaire.
fn read_draft(window: &ui::AppWindow, p: &Pages) -> Draft {
    let ed = window.global::<ui::Editor>();
    let modifiers = [
        (ed.get_mod_ctrl(), Modifier::Ctrl),
        (ed.get_mod_shift(), Modifier::Shift),
        (ed.get_mod_alt(), Modifier::Alt),
        (ed.get_mod_altgr(), Modifier::AltGr),
        (ed.get_mod_super(), Modifier::Super),
    ]
    .into_iter()
    .filter_map(|(on, m)| on.then_some(m))
    .collect();
    Draft {
        label: ed.get_label().to_string(),
        kind: ActionKind::from_id(&ed.get_kind()),
        key: u16::try_from(ed.get_key_code())
            .ok()
            .and_then(KeyCode::from_code),
        modifiers,
        mouse: editor::mouse_from_id(&ed.get_mouse_button())
            .unwrap_or(addr_core::MouseButton::Middle),
        dpi_custom: ed.get_dpi_custom(),
        dpi: ed.get_dpi().to_string(),
        loadout: ed.get_target_loadout().to_string(),
        command: ed.get_command().to_string(),
        mode: Mode::from_id(&ed.get_mode()),
        times: ed.get_times().to_string(),
        steps: p.steps.iter().map(|r| step_draft(&r)).collect(),
    }
}

/// Vérifie le formulaire, puis envoie le binding au client et ferme l'éditeur.
fn save(window: &ui::AppWindow, p: &Pages) {
    let ed = window.global::<ui::Editor>();
    let Ok(button) = ed.get_button().parse::<Button>() else {
        return;
    };
    let Some((id, Ok(loadout))) = p.selected(window) else {
        return;
    };
    let result = read_draft(window, p).to_binding().and_then(|binding| {
        // Validation complète (séquences équilibrées, DPI…) avant d'écrire.
        let mut check = loadout.clone();
        match &binding {
            Some(b) => check.bindings.insert(button, b.clone()),
            None => check.bindings.remove(&button),
        };
        check.validate().map_err(|errors| {
            let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
            DraftError::Invalid(text.join(" ; "))
        })?;
        Ok(binding)
    });
    match result {
        Ok(binding) => {
            p.send(Command::Edit(Edit::SetBinding {
                id: id.to_owned(),
                button,
                binding,
            }));
            close_editor(window);
        }
        Err(e) => {
            let (kind, detail) = match e {
                DraftError::MissingVariant => (ui::EditorError::MissingVariant, String::new()),
                DraftError::MissingKey => (ui::EditorError::MissingKey, String::new()),
                DraftError::MissingStepInput(n) => {
                    (ui::EditorError::MissingStepInput, n.to_string())
                }
                DraftError::BadNumber(t) => (ui::EditorError::BadNumber, t),
                DraftError::MissingLoadout => (ui::EditorError::MissingLoadout, String::new()),
                DraftError::MissingCommand => (ui::EditorError::MissingCommand, String::new()),
                DraftError::BadCommand => (ui::EditorError::BadCommand, String::new()),
                DraftError::Invalid(t) => (ui::EditorError::Invalid, t),
            };
            ed.set_error_detail(detail.into());
            ed.set_error(kind);
        }
    }
}

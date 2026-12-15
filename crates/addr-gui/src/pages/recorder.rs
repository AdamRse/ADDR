//! Enregistreur de séquence (capture des touches dans la fenêtre).

use std::rc::Rc;
use std::time::Instant;

use addr_core::StepInput;
use slint::ComponentHandle;

use super::Shared;
use super::editor::step_row;
use crate::recorder::Recorder;
use crate::ui;

use crate::capture;
use crate::editor;

/// Branche l'enregistreur de séquence.
pub(super) fn bind_recorder(window: &ui::AppWindow, pages: &Shared) {
    let ed = window.global::<ui::Editor>();
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_record_start(move || {
        let Some(w) = weak.upgrade() else { return };
        p.borrow_mut().recorder = Some(Recorder::new());
        let ed = w.global::<ui::Editor>();
        ed.set_capturing(false);
        ed.set_key_target(-1);
        ed.set_recorded(0);
        ed.set_error(ui::EditorError::None);
        ed.set_recording(true);
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_record_stop(move || {
        let Some(w) = weak.upgrade() else { return };
        let ed = w.global::<ui::Editor>();
        let fixed = if ed.get_fixed_delays() {
            let text = ed.get_fixed_delay();
            match text.trim().parse::<u32>() {
                Ok(ms) => Some(ms),
                Err(_) => {
                    ed.set_error_detail(text.trim().into());
                    ed.set_error(ui::EditorError::BadNumber);
                    return;
                }
            }
        } else {
            None
        };
        ed.set_recording(false);
        // Emprunt mutable bref : `set_vec` peut rappeler d'autres callbacks.
        let Some(recorder) = p.borrow_mut().recorder.take() else {
            return;
        };
        let steps = recorder.finish(fixed, Instant::now());
        let p = p.borrow();
        let rows: Vec<ui::StepRow> = steps.iter().map(|s| step_row(&p, s)).collect();
        p.steps.set_vec(rows);
        ed.set_error(ui::EditorError::None);
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_record_key(move |text, pressed| {
        let mut p = p.borrow_mut();
        let p = &mut *p;
        let key = p
            .layout
            .as_ref()
            .and_then(|l| capture::key_of(&text, &l.keymap));
        if let (Some(key), Some(rec)) = (key, p.recorder.as_mut()) {
            record(rec, StepInput::Key(key), Some(pressed));
            show_count(&weak, rec);
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_record_button(move |id, pressed| {
        let mut p = p.borrow_mut();
        if let (Some(b), Some(rec)) = (editor::mouse_from_id(&id), p.recorder.as_mut()) {
            record(rec, StepInput::Button(b), Some(pressed));
            show_count(&weak, rec);
        }
    });
    let (weak, p) = (window.as_weak(), Rc::clone(pages));
    ed.on_record_wheel(move |id| {
        let mut p = p.borrow_mut();
        if let (Some(b), Some(rec)) = (editor::mouse_from_id(&id), p.recorder.as_mut()) {
            record(rec, StepInput::Button(b), None);
            show_count(&weak, rec);
        }
    });
}

/// Ajoute un événement : appui, relâchement, ou entrée tapée (`None`).
fn record(rec: &mut Recorder, input: StepInput, pressed: Option<bool>) {
    let now = Instant::now();
    match pressed {
        Some(true) => rec.press(input, now),
        Some(false) => rec.release(input, now),
        None => rec.tap(input, now),
    }
}

fn show_count(weak: &slint::Weak<ui::AppWindow>, rec: &Recorder) {
    if let Some(w) = weak.upgrade() {
        w.global::<ui::Editor>()
            .set_recorded(i32::try_from(rec.len()).unwrap_or(i32::MAX));
    }
}

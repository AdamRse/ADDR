//! Pages Loadouts, Boutons et RGB côté Rust : remplit les globals `Loadouts`, `Buttons`,
//! `Editor`, `Keyboard` et `Rgb` à partir du dernier [`Snapshot`], et traduit leurs callbacks
//! en [`Command`] pour le client. Tout s'exécute dans la boucle d'événements de Slint.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use addr_core::{
    Action, Binding, Button, KeyCode, Loadout, MatchKind, Modifier, StepInput, StepKind, WindowRule,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::capture::{self, KeyCapture, KeyInput};
use crate::client::{Command, LayoutInfo, Snapshot};
use crate::edit::Edit;
use crate::editor::{self, Draft, DraftError, Kind, Mode, StepDraft};
use crate::recorder::Recorder;
use crate::{dpi, keyboard, lighting, search, ui};

/// État de l'interface partagé par les callbacks (thread de Slint uniquement).
pub struct Pages {
    sender: Box<dyn Fn(Command)>,
    snap: Snapshot,
    layout: Option<LayoutInfo>,
    capture: KeyCapture,
    /// Enregistrement de séquence en cours.
    recorder: Option<Recorder>,
    steps: Rc<VecModel<ui::StepRow>>,
    /// Fichier à importer dont les commandes attendent la confirmation de l'humain.
    pending_import: Option<PathBuf>,
}

/// Référence partagée.
pub type Shared = Rc<RefCell<Pages>>;

impl Pages {
    /// État vide ; `send` transmet les commandes au client.
    pub fn new(send: impl Fn(Command) + 'static) -> Self {
        Self {
            sender: Box::new(send),
            snap: Snapshot::default(),
            layout: None,
            capture: KeyCapture::default(),
            recorder: None,
            steps: Rc::new(VecModel::default()),
            pending_import: None,
        }
    }

    /// Transmet une commande au client.
    pub fn send(&self, cmd: Command) {
        (self.sender)(cmd);
    }

    /// Loadout ouvert dans les pages (l'actif tant que l'utilisateur n'en a pas choisi).
    fn selected<'a>(
        &'a self,
        window: &ui::AppWindow,
    ) -> Option<(&'a str, Result<&'a Loadout, &'a str>)> {
        let wanted = window.global::<ui::Loadouts>().get_selected_id();
        let find = |id: &str| self.snap.loadouts.iter().find(|e| e.id == id);
        let entry = find(&wanted).or_else(|| find(&self.snap.active))?;
        Some((
            entry.id.as_str(),
            entry.loadout.as_ref().map_err(String::as_str),
        ))
    }

    /// Libellé d'une touche dans le layout actif (nom evdev sans layout).
    fn key_label(&self, key: KeyCode, modifiers: &[Modifier]) -> String {
        match &self.layout {
            Some(l) => editor::chord_label(&l.keymap, key, modifiers),
            None => {
                let mut text: String = modifiers.iter().map(|m| format!("{m}+")).collect();
                text.push_str(key.name().trim_start_matches("KEY_"));
                text
            }
        }
    }
}

/// Branche les callbacks des pages.
pub fn connect(window: &ui::AppWindow, pages: &Shared) {
    window
        .global::<ui::Editor>()
        .set_steps(ModelRc::from(Rc::clone(&pages.borrow().steps)));
    connect_loadouts(window, pages);
    connect_editor(window, pages);
    connect_lighting(window, pages);
    connect_dpi(window, pages);
}

/// Nouvel état du client.
pub fn on_snapshot(window: &ui::AppWindow, pages: &Shared, snap: Snapshot) {
    pages.borrow_mut().snap = snap;
    refresh(window, &pages.borrow());
}

/// Nouveau layout clavier : libellés des touches, clavier visuel.
pub fn on_layout(window: &ui::AppWindow, pages: &Shared, layout: LayoutInfo) {
    let buttons = window.global::<ui::Buttons>();
    buttons.set_layout(layout.keymap.layout().to_string().into());
    buttons.set_layout_source(layout.source.as_str().into());
    let keys: Vec<ui::KeyCap> = keyboard::caps(&layout.keymap)
        .into_iter()
        .map(|c| ui::KeyCap {
            code: i32::from(c.key.code()),
            label: c.label.into(),
            x: c.x,
            y: c.y,
            w: c.w,
            h: c.h,
        })
        .collect();
    let kb = window.global::<ui::Keyboard>();
    kb.set_keys(ModelRc::new(VecModel::from(keys)));
    kb.set_width_units(keyboard::WIDTH);
    kb.set_height_units(keyboard::HEIGHT);
    pages.borrow_mut().layout = Some(layout);
    let p = pages.borrow();
    refresh(window, &p);
    relabel_editor(window, &p);
}

/// Le fichier choisi lance des commandes : on les montre et on attend la réponse.
pub fn on_confirm_commands(
    window: &ui::AppWindow,
    pages: &Shared,
    path: PathBuf,
    commands: &[String],
) {
    pages.borrow_mut().pending_import = Some(path);
    window
        .global::<ui::Loadouts>()
        .set_import_commands(commands.join("\n").into());
}

/// Nouveau Loadout créé (création, copie, import) : on l'ouvre.
pub fn on_created(window: &ui::AppWindow, pages: &Shared, id: String) {
    select(window, &pages.borrow(), &id);
}

/// Recalcule les listes des pages.
fn refresh(window: &ui::AppWindow, p: &Pages) {
    let lo = window.global::<ui::Loadouts>();
    let rows: Vec<ui::LoadoutRow> = p
        .snap
        .loadouts
        .iter()
        .map(|e| {
            let (bindings, rules, error, favorite) = match &e.loadout {
                Ok(l) => (
                    l.bindings.len(),
                    l.window_classes.len(),
                    String::new(),
                    l.favorite,
                ),
                Err(err) => (0, 0, err.clone(), false),
            };
            ui::LoadoutRow {
                image: e.image.as_ref().map(slint_image).unwrap_or_default(),
                has_image: e.image.is_some(),
                id: e.id.as_str().into(),
                name: e.name().into(),
                error: error.into(),
                bindings: count(bindings),
                rules: count(rules),
                favorite,
            }
        })
        .collect();
    lo.set_rows(ModelRc::new(VecModel::from(rows)));

    let Some((id, loadout)) = p.selected(window) else {
        return;
    };
    refresh_lighting(
        window,
        loadout.ok().and_then(|l| l.rgb.as_ref()),
        p.snap.mouse_lighting.as_ref(),
    );
    refresh_dpi(window, loadout.ok().and_then(|l| l.dpi.as_ref()));
    lo.set_selected_id(id.into());
    let image = p
        .snap
        .loadouts
        .iter()
        .find(|e| e.id == id)
        .and_then(|e| e.image.as_ref());
    lo.set_selected_image(image.map(slint_image).unwrap_or_default());
    lo.set_selected_has_image(image.is_some());
    let (name, error, rules, bindings) = match loadout {
        Ok(l) => (l.name.as_str(), "", rule_rows(&l.window_classes), Some(l)),
        Err(e) => (id, e, Vec::new(), None),
    };
    lo.set_selected_name(name.into());
    lo.set_selected_error(error.into());
    lo.set_rules(ModelRc::new(VecModel::from(rules)));
    let buttons: Vec<ui::ButtonRow> = Button::ALL
        .iter()
        .map(|&b| button_row(p, b, bindings.and_then(|l| l.bindings.get(&b))))
        .collect();
    window
        .global::<ui::Buttons>()
        .set_rows(ModelRc::new(VecModel::from(buttons)));
}

/// Image de profil décodée → image Slint.
fn slint_image(p: &crate::picture::Pixels) -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
        &p.rgba, p.width, p.height,
    ))
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

fn rule_rows(rules: &[WindowRule]) -> Vec<ui::RuleRow> {
    rules
        .iter()
        .map(|r| ui::RuleRow {
            class: r.class.as_str().into(),
            contains: r.match_kind == MatchKind::Contains,
            case_sensitive: r.case_sensitive,
        })
        .collect()
}

fn rule_of(row: &ui::RuleRow) -> WindowRule {
    WindowRule {
        class: row.class.to_string(),
        match_kind: if row.contains {
            MatchKind::Contains
        } else {
            MatchKind::Exact
        },
        case_sensitive: row.case_sensitive,
    }
}

/// Ligne d'un bouton : type d'action et détail à afficher.
fn button_row(p: &Pages, button: Button, binding: Option<&Binding>) -> ui::ButtonRow {
    let number = button
        .id()
        .strip_prefix("side_")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let draft = Draft::from_binding(binding);
    let detail = match binding.map(|b| &b.action) {
        Some(Action::Key { key, modifiers }) => p.key_label(*key, modifiers),
        Some(Action::MouseButton { button }) => editor::mouse_id(*button).to_owned(),
        Some(Action::Sequence { steps, .. }) => steps.len().to_string(),
        Some(Action::DpiShift { dpi: Some(d) }) => d.to_string(),
        Some(Action::LoadoutSet { id }) => p
            .snap
            .loadouts
            .iter()
            .find(|e| e.id == id.as_str())
            .map_or_else(|| id.to_string(), |e| e.name().to_owned()),
        Some(Action::Exec { .. }) => draft.command.clone(),
        _ => String::new(),
    };
    ui::ButtonRow {
        id: button.id().into(),
        number,
        label: draft.label.into(),
        kind: draft.kind.id().into(),
        detail: detail.into(),
        editable: button.is_remappable()
            && !matches!(button, Button::WheelUp | Button::WheelDown)
            && !p.snap.fixed_buttons.iter().any(|b| b == button.id()),
    }
}

/// Ouvre un Loadout dans les pages (ferme l'éditeur s'il change).
fn select(window: &ui::AppWindow, p: &Pages, id: &str) {
    let lo = window.global::<ui::Loadouts>();
    if lo.get_selected_id() != id {
        close_editor(window);
    }
    lo.set_selected_id(id.into());
    refresh(window, p);
}

fn connect_loadouts(window: &ui::AppWindow, pages: &Shared) {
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

/// Fenêtre d'export : cases à cocher, puis dialogue d'enregistrement de l'archive.
fn connect_export(window: &ui::AppWindow, pages: &Shared) {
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

// ---------------------------------------------------------------------------------------
// Éditeur de binding.

fn connect_editor(window: &ui::AppWindow, pages: &Shared) {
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

/// Branche l'enregistreur de séquence.
fn bind_recorder(window: &ui::AppWindow, pages: &Shared) {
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
    ed.set_kind(draft.kind.id().into());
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

fn close_editor(window: &ui::AppWindow) {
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
fn relabel_editor(window: &ui::AppWindow, p: &Pages) {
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

fn step_row(p: &Pages, s: &StepDraft) -> ui::StepRow {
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
        kind: Kind::from_id(&ed.get_kind()),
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

/// Couleur Slint d'une couleur du modèle.
fn slint_color(c: addr_core::Color) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

/// Remplit la page RGB pour le Loadout ouvert (`mouse` : couleurs enregistrées dans la
/// souris, affichées si le Loadout n'a pas les siennes).
fn refresh_lighting(
    window: &ui::AppWindow,
    own: Option<&addr_core::RgbSettings>,
    mouse: Option<&addr_core::RgbSettings>,
) {
    let g = window.global::<ui::Rgb>();
    g.set_own(own.is_some_and(|r| !r.is_empty()));
    g.set_mouse_readable(mouse.is_some());
    let views = lighting::zones(&addr_core::RgbSettings::resolve(own, mouse));
    g.set_common_brightness(lighting::common_brightness(&views).map_or(-1, i32::from));
    let rows: Vec<ui::ZoneRow> = views
        .into_iter()
        .map(|z| ui::ZoneRow {
            id: z.zone.key().into(),
            effect: z.effect.into(),
            color: slint_color(z.color),
            shown: slint_color(
                addr_core::Brightness::new(z.brightness)
                    .unwrap_or_default()
                    .scale(z.color),
            ),
            hex: z.color.to_string().into(),
            brightness: i32::from(z.brightness),
        })
        .collect();
    sync_rows(&g.get_zones(), rows, |m| g.set_zones(m));
}

/// Met à jour en place un modèle affiché par un `for` (seules les lignes changées), ou le
/// remplace par `set` si sa taille change. Un nouveau modèle recrée toutes les lignes, ce
/// qui interrompt un glissé ou une saisie en cours (curseur d'intensité d'une zone).
fn sync_rows<T: Clone + PartialEq + 'static>(
    current: &ModelRc<T>,
    rows: Vec<T>,
    set: impl FnOnce(ModelRc<T>),
) {
    match current.as_any().downcast_ref::<VecModel<T>>() {
        Some(model) if model.row_count() == rows.len() => {
            for (i, row) in rows.into_iter().enumerate() {
                if model.row_data(i).as_ref() != Some(&row) {
                    model.set_row_data(i, row);
                }
            }
        }
        _ => set(ModelRc::new(VecModel::from(rows))),
    }
}

/// Couleurs de départ d'un Loadout sans couleurs : celles de la souris (blanc si inconnues).
fn lighting_base(pages: &Shared) -> addr_core::RgbSettings {
    addr_core::RgbSettings::resolve(None, pages.borrow().snap.mouse_lighting.as_ref())
}

fn connect_lighting(window: &ui::AppWindow, pages: &Shared) {
    let g = window.global::<ui::Rgb>();
    let presets: Vec<ui::Swatch> = lighting::PRESETS
        .iter()
        .map(|&c| ui::Swatch {
            color: slint_color(c),
            hex: c.to_string().into(),
        })
        .collect();
    g.set_presets(ModelRc::new(VecModel::from(presets)));
    // Envoie des modifications d'éclairage (zone → effet) pour le Loadout `id` ; une saisie
    // garde l'intensité des zones (`keep`), un import non.
    let edit_with = |pages: &Shared, keep: bool| {
        let p = Rc::clone(pages);
        move |id: slint::SharedString,
              changes: Vec<(addr_core::Zone, Option<addr_core::Lighting>)>| {
            let base = lighting_base(&p);
            p.borrow().send(Command::Edit(Edit::SetLighting {
                id: id.into(),
                changes,
                base,
                keep_brightness: keep,
            }));
        }
    };
    let edit = |pages: &Shared| edit_with(pages, true);
    // Intensité des zones `zones` (curseur d'une zone ou intensité générale).
    let dim = |pages: &Shared| {
        let p = Rc::clone(pages);
        move |id: slint::SharedString, zones: Vec<addr_core::Zone>, percent: i32| {
            let Some(brightness) = lighting::brightness_of(percent) else {
                return;
            };
            let base = lighting_base(&p);
            p.borrow().send(Command::Edit(Edit::SetBrightness {
                id: id.into(),
                zones,
                brightness,
                base,
            }));
        }
    };
    let send = dim(pages);
    g.on_set_brightness(move |id, zone, percent| {
        if let Ok(zone) = zone.parse::<addr_core::Zone>() {
            send(id, vec![zone], percent);
        }
    });
    let send = dim(pages);
    g.on_set_brightness_all(move |id, percent| send(id, lighting::all_zones(), percent));
    let send = edit(pages);
    g.on_set_zone(move |id, zone, effect, hex| {
        let (Ok(zone), Ok(lighting)) = (
            zone.parse::<addr_core::Zone>(),
            lighting::lighting_of(&effect, &hex),
        ) else {
            return false;
        };
        send(id, vec![(zone, lighting)]);
        true
    });
    let send = edit(pages);
    g.on_set_all(move |id, hex| {
        let Ok(lighting) = lighting::lighting_of(lighting::effect::STATIC, &hex) else {
            return false;
        };
        send(
            id,
            lighting::all_zones()
                .into_iter()
                .map(|z| (z, lighting))
                .collect(),
        );
        true
    });
    let send = edit_with(pages, false);
    let p = Rc::clone(pages);
    g.on_import(move |id| {
        let mouse = p.borrow().snap.mouse_lighting.clone();
        if let Some(mouse) = mouse {
            send(id, lighting::import_changes(&mouse));
        }
    });
    let p = Rc::clone(pages);
    g.on_save(move |id| p.borrow().send(Command::SaveLighting(id.into())));
}

/// Remplit la page DPI pour le Loadout ouvert.
fn refresh_dpi(window: &ui::AppWindow, settings: Option<&addr_core::DpiSettings>) {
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

fn connect_dpi(window: &ui::AppWindow, pages: &Shared) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_updated_in_place_when_the_count_is_unchanged() {
        let model = ModelRc::new(VecModel::from(vec![1, 2, 3]));
        sync_rows(&model, vec![1, 5, 3], |_| panic!("modèle remplacé"));
        assert_eq!(model.iter().collect::<Vec<_>>(), [1, 5, 3]);

        let mut replaced = None;
        sync_rows(&model, vec![1, 2], |m| replaced = Some(m));
        assert_eq!(replaced.map(|m| m.row_count()), Some(2));
        // Modèle vide par défaut (avant le premier état) : remplacé.
        let mut replaced = false;
        sync_rows(&ModelRc::default(), vec![1], |_| replaced = true);
        assert!(replaced);
    }
}

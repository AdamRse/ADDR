//! Pages Loadouts, Boutons et RGB côté Rust : remplit les globals `Loadouts`, `Buttons`,
//! `Editor`, `Keyboard` et `Rgb` à partir du dernier [`Snapshot`], et traduit leurs callbacks
//! en [`Command`] pour le client. Tout s'exécute dans la boucle d'événements de Slint.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use addr_core::{Action, Binding, Button, KeyCode, Loadout, MatchKind, Modifier, WindowRule};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::capture::KeyCapture;
use crate::client::{Command, LayoutInfo, Snapshot};
use crate::editor::Draft;
use crate::recorder::Recorder;
use crate::{keyboard, ui};

mod dpi;
mod editor;
mod export;
mod lighting;
mod loadouts;
mod recorder;

use dpi::{connect_dpi, refresh_dpi};
use editor::{close_editor, connect_editor, relabel_editor};
use lighting::{connect_lighting, refresh_lighting};
use loadouts::connect_loadouts;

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
            Some(l) => crate::editor::chord_label(&l.keymap, key, modifiers),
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
    let editable: Vec<ui::ButtonRow> = buttons.iter().filter(|r| r.editable).cloned().collect();
    let global = window.global::<ui::Buttons>();
    global.set_rows(ModelRc::new(VecModel::from(buttons)));
    global.set_editable_rows(ModelRc::new(VecModel::from(editable)));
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
        Some(Action::MouseButton { button }) => crate::editor::mouse_id(*button).to_owned(),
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
        kind: draft.kind.unwrap_or_default().id().into(),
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

/// Couleur Slint d'une couleur du modèle.
fn slint_color(c: addr_core::Color) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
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

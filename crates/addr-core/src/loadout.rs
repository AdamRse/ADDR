//! Loadout (configuration complète pour un jeu) et ses bindings.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use crate::action::{Action, SequenceMode, StepInput, StepKind};
use crate::button::Button;
use crate::dpi::{DpiSettings, dpi_in_range, dpi_range_error};
use crate::rgb::RgbSettings;
use crate::validate::{Limits, ValidationError};
use crate::window::WindowRule;

/// Configuration complète pour un jeu (1 jeu = 1 Loadout).
///
/// L'identifiant n'est pas stocké dedans : c'est le nom du fichier (cf. [`crate::LoadoutId`]).
/// Nouveaux réglages (DPI, RGB…) : champ `#[serde(default)]` pour garder les vieux fichiers lisibles.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loadout {
    /// Nom affiché (« Counter-Strike 2 »).
    pub name: String,
    /// Épinglé : affiché en tête des listes de l'interface.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Favori : affiché après les épinglés.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    /// Règles de fenêtre qui activent ce Loadout (`steam_app_730`, `cs2`…).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub window_classes: Vec<WindowRule>,
    /// Bouton physique → binding. Un bouton absent garde son comportement d'origine.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<Button, Binding>,
    /// Réglages DPI et capteur ; absent = ceux de la souris.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<DpiSettings>,
    /// Éclairage ; absent ou vide = celui de la souris.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rgb: Option<RgbSettings>,
}

/// Bouton physique → Action, avec un label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    /// Texte libre affiché dans l'UI (« Grenade »).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// Action déclenchée.
    pub action: Action,
}

impl Loadout {
    /// Commandes lancées par ce Loadout (action `Exec`), en ligne lisible, par bouton.
    pub fn commands(&self) -> impl Iterator<Item = (Button, String)> + '_ {
        self.bindings.iter().filter_map(|(b, x)| match &x.action {
            Action::Exec { program, args } => Some((*b, crate::command::join(program, args))),
            _ => None,
        })
    }

    /// Loadout vide nommé `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Vérifie toutes les règles et renvoie **toutes** les erreurs trouvées.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();
        check_text(&self.name, Limits::NAME_MAX, false, &mut errors, |reason| {
            ValidationError::Name { reason }
        });

        if self.window_classes.len() > Limits::WINDOW_CLASSES_MAX {
            errors.push(ValidationError::TooManyWindowClasses);
        }
        let mut seen = HashSet::new();
        for rule in &self.window_classes {
            let class = &rule.class;
            if class.trim().is_empty()
                || class.len() > Limits::WINDOW_CLASS_MAX
                || class.chars().any(char::is_control)
            {
                errors.push(ValidationError::WindowClass(class.clone()));
            } else if !seen.insert(rule) {
                errors.push(ValidationError::DuplicateWindowClass(rule.to_string()));
            }
        }

        for (&button, binding) in &self.bindings {
            if !button.is_remappable() {
                errors.push(ValidationError::ProtectedButton(button));
                continue;
            }
            check_text(
                &binding.label,
                Limits::LABEL_MAX,
                true,
                &mut errors,
                |reason| ValidationError::Label { button, reason },
            );
            check_action(button, &binding.action, &mut errors);
        }

        if let Some(dpi) = &self.dpi {
            errors.extend(dpi.problems().into_iter().map(ValidationError::Dpi));
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Texte affiché : longueur bornée, sans caractère de contrôle ni espace en bordure.
fn check_text(
    text: &str,
    max: usize,
    allow_empty: bool,
    errors: &mut Vec<ValidationError>,
    make: impl Fn(&'static str) -> ValidationError,
) {
    if !allow_empty && text.trim().is_empty() {
        errors.push(make("vide"));
    } else if text.chars().count() > max {
        errors.push(make("trop long"));
    } else if text.chars().any(char::is_control) {
        errors.push(make("caractère de contrôle"));
    } else if text != text.trim() {
        errors.push(make("espaces en début ou en fin"));
    }
}

fn check_action(button: Button, action: &Action, errors: &mut Vec<ValidationError>) {
    let invalid = |reason: String| ValidationError::Action { button, reason };
    match action {
        Action::Key { modifiers, .. } => {
            let unique: BTreeSet<_> = modifiers.iter().collect();
            if unique.len() != modifiers.len() {
                errors.push(invalid("modificateur en double".into()));
            }
        }
        Action::Sequence { mode, steps } => {
            if steps.is_empty() {
                errors.push(invalid("séquence vide".into()));
            }
            if steps.len() > Limits::STEPS_MAX {
                errors.push(invalid(format!("plus de {} pas", Limits::STEPS_MAX)));
            }
            if let SequenceMode::Times(n) = mode
                && (*n == 0 || *n > Limits::TIMES_MAX)
            {
                errors.push(invalid(format!(
                    "répétitions hors de 1..={}",
                    Limits::TIMES_MAX
                )));
            }
            if steps.iter().any(|s| s.delay_ms > Limits::DELAY_MAX_MS) {
                errors.push(invalid(format!("délai > {} ms", Limits::DELAY_MAX_MS)));
            }
            check_balanced(steps.iter().map(|s| (s.kind, s.input)), |r| {
                errors.push(invalid(r))
            });
        }
        Action::DpiShift { dpi: Some(d) } if !dpi_in_range(*d) => {
            errors.push(invalid(dpi_range_error(*d)));
        }
        Action::Exec { program, args } => check_exec(program, args, |r| errors.push(invalid(r))),
        _ => {}
    }
}

/// Commande lançable : programme non vide, sans caractère de contrôle (NUL compris), bornée.
fn check_exec(program: &str, args: &[String], mut report: impl FnMut(String)) {
    if program.trim().is_empty() {
        report("programme vide".into());
    } else if program != program.trim() {
        report("espaces en début ou en fin du programme".into());
    }
    if args.len() > Limits::ARGS_MAX {
        report(format!("plus de {} arguments", Limits::ARGS_MAX));
    }
    let words = || std::iter::once(program).chain(args.iter().map(String::as_str));
    if words().any(|w| w.chars().any(char::is_control)) {
        report("caractère de contrôle dans la commande".into());
    }
    if words().map(str::len).sum::<usize>() > Limits::COMMAND_MAX {
        report(format!(
            "commande de plus de {} octets",
            Limits::COMMAND_MAX
        ));
    }
}

/// Chaque `press` doit être suivi d'un `release` de la même entrée, sinon elle resterait enfoncée.
fn check_balanced(
    steps: impl Iterator<Item = (StepKind, StepInput)>,
    mut report: impl FnMut(String),
) {
    let mut held: Vec<StepInput> = Vec::new();
    for (kind, input) in steps {
        let pos = held.iter().position(|h| *h == input);
        match (kind, pos) {
            (StepKind::Press, Some(_)) => report(format!("{input} enfoncée deux fois")),
            (StepKind::Press, None) => held.push(input),
            (StepKind::Release, Some(i)) => {
                held.remove(i);
            }
            (StepKind::Release, None) => report(format!("{input} relâchée sans être enfoncée")),
            (StepKind::Tap, _) => {}
        }
    }
    for input in held {
        report(format!("{input} reste enfoncée à la fin"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Modifier, MouseButton, Step};
    use crate::keycode::KeyCode;

    fn key(name: &str) -> KeyCode {
        name.parse().unwrap()
    }

    fn bind(action: Action) -> Binding {
        Binding {
            label: String::new(),
            action,
        }
    }

    fn with(button: Button, action: Action) -> Loadout {
        let mut l = Loadout::new("Test");
        l.bindings.insert(button, bind(action));
        l
    }

    fn step(kind: StepKind, k: &str) -> Step {
        Step {
            kind,
            input: StepInput::Key(key(k)),
            delay_ms: 0,
        }
    }

    #[test]
    fn empty_loadout_is_valid() {
        assert_eq!(Loadout::new("Défaut").validate(), Ok(()));
    }

    #[test]
    fn left_and_right_clicks_cannot_be_remapped() {
        for b in [Button::Left, Button::Right] {
            let errs = with(b, Action::Disabled).validate().unwrap_err();
            assert_eq!(errs, [ValidationError::ProtectedButton(b)]);
        }
    }

    #[test]
    fn left_click_can_be_placed_on_another_button() {
        let l = with(
            Button::Side1,
            Action::MouseButton {
                button: MouseButton::Left,
            },
        );
        assert_eq!(l.validate(), Ok(()));
    }

    #[test]
    fn name_rules() {
        for bad in ["", "   ", " x", "a\nb", &"n".repeat(65)] {
            assert!(Loadout::new(bad).validate().is_err(), "{bad:?}");
        }
        assert!(Loadout::new("n".repeat(64)).validate().is_ok());
    }

    #[test]
    fn label_rules() {
        let mut l = with(Button::Side2, Action::Disabled);
        l.bindings.get_mut(&Button::Side2).unwrap().label = "x".repeat(65);
        assert!(matches!(
            l.validate().unwrap_err()[..],
            [ValidationError::Label { .. }]
        ));
    }

    #[test]
    fn window_class_rules() {
        let mut l = Loadout::new("x");
        l.window_classes = vec![
            WindowRule::exact("cs2"),
            WindowRule::exact("cs2"),
            WindowRule::exact(" "),
        ];
        assert_eq!(l.validate().unwrap_err().len(), 2);
        // Même texte, autre option : règle différente.
        l.window_classes = vec![
            WindowRule::exact("cs2"),
            WindowRule {
                case_sensitive: true,
                ..WindowRule::exact("cs2")
            },
        ];
        assert_eq!(l.validate(), Ok(()));
    }

    #[test]
    fn duplicate_modifiers_are_rejected() {
        let l = with(
            Button::Side3,
            Action::Key {
                key: key("KEY_A"),
                modifiers: vec![Modifier::Ctrl, Modifier::Ctrl],
            },
        );
        assert!(l.validate().is_err());
    }

    #[test]
    fn sequence_rules() {
        let seq = |mode, steps| with(Button::Side4, Action::Sequence { mode, steps });
        assert!(seq(SequenceMode::Once, vec![]).validate().is_err());
        assert!(
            seq(SequenceMode::Times(0), vec![step(StepKind::Tap, "a")])
                .validate()
                .is_err()
        );
        let mut long = step(StepKind::Tap, "a");
        long.delay_ms = 60_001;
        assert!(seq(SequenceMode::Once, vec![long]).validate().is_err());
        assert!(
            seq(
                SequenceMode::Once,
                vec![step(StepKind::Tap, "a"); Limits::STEPS_MAX + 1]
            )
            .validate()
            .is_err()
        );
        let ok = vec![
            step(StepKind::Press, "leftshift"),
            step(StepKind::Tap, "a"),
            step(StepKind::Release, "leftshift"),
        ];
        assert_eq!(seq(SequenceMode::WhileHeld, ok).validate(), Ok(()));
    }

    #[test]
    fn sequence_must_release_what_it_presses() {
        let cases = [
            vec![step(StepKind::Press, "a")],
            vec![step(StepKind::Release, "a")],
            vec![step(StepKind::Press, "a"), step(StepKind::Press, "a")],
        ];
        for steps in cases {
            let l = with(
                Button::Side5,
                Action::Sequence {
                    mode: SequenceMode::Once,
                    steps,
                },
            );
            assert!(l.validate().is_err());
        }
    }

    #[test]
    fn exec_rules() {
        let exec = |program: &str, args: &[&str]| {
            with(
                Button::Side3,
                Action::Exec {
                    program: program.into(),
                    args: args.iter().map(|a| (*a).to_owned()).collect(),
                },
            )
            .validate()
            .is_ok()
        };
        assert!(exec("obs", &["--startreplaybuffer", ""]));
        assert!(exec("~/bin/clip.sh", &[]));
        assert!(!exec("", &[]));
        assert!(!exec(" obs", &[]));
        assert!(!exec("obs", &["a\0b"]));
        assert!(!exec("obs", &["a\nb"]));
        assert!(!exec("obs", &["x"; Limits::ARGS_MAX + 1]));
        assert!(!exec("obs", &["x".repeat(Limits::COMMAND_MAX).as_str()]));
        let l = with(
            Button::Side3,
            Action::Exec {
                program: "my app".into(),
                args: vec!["a b".into()],
            },
        );
        assert_eq!(
            l.commands().collect::<Vec<_>>(),
            [(Button::Side3, r#""my app" "a b""#.to_owned())]
        );
    }

    #[test]
    fn dpi_shift_range() {
        for (dpi, ok) in [
            (400, true),
            (18_000, true),
            (50, false),
            (18_050, false),
            (425, false),
        ] {
            let l = with(Button::Side6, Action::DpiShift { dpi: Some(dpi) });
            assert_eq!(l.validate().is_ok(), ok, "{dpi}");
        }
        assert!(
            with(Button::Side6, Action::DpiShift { dpi: None })
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn dpi_section_round_trips_and_is_validated() {
        let text = r##"
name = "CS2"
[dpi]
stages = [{ dpi = 800, color = "#ff0000" }, { dpi = 1600, dpi_y = 3200 }]
start_stage = 2
sniper = 400
lift = 2
angle_snap = false
"##;
        let l: Loadout = toml::from_str(text).unwrap();
        let dpi = l.dpi.as_ref().unwrap();
        assert_eq!(dpi.stages[1].y(), 3200);
        assert_eq!(l.validate(), Ok(()));
        let back: Loadout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        // Sans section : rien n'est écrit.
        assert!(!toml::to_string(&Loadout::new("x")).unwrap().contains("dpi"));
        let mut bad = l;
        bad.dpi.as_mut().unwrap().lift = Some(9);
        assert!(matches!(
            bad.validate().unwrap_err()[..],
            [ValidationError::Dpi(_)]
        ));
        assert!(toml::from_str::<Loadout>("name = \"x\"\n[dpi]\nfoo = 1\n").is_err());
    }

    #[test]
    fn rgb_section_round_trips() {
        let text = r##"
name = "CS2"
[rgb]
front = { effect = "static", color = "#ff0000" }
logo = { effect = "off" }
"##;
        let l: Loadout = toml::from_str(text).unwrap();
        assert_eq!(l.rgb.as_ref().unwrap().zones.len(), 2);
        assert_eq!(l.validate(), Ok(()));
        let back: Loadout = toml::from_str(&toml::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        assert!(!toml::to_string(&Loadout::new("x")).unwrap().contains("rgb"));
    }

    #[test]
    fn reports_all_errors_at_once() {
        let mut l = with(Button::Left, Action::Disabled);
        l.name = String::new();
        assert_eq!(l.validate().unwrap_err().len(), 2);
    }
}

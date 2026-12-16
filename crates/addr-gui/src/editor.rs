//! Brouillon de l'éditeur de binding : ce que montre le formulaire, converti en
//! [`Binding`] à l'enregistrement (et inversement à l'ouverture). Logique pure, sans Slint.
//!
//! Les champs numériques restent du texte tant que l'utilisateur tape : ils ne sont
//! vérifiés qu'à l'enregistrement ([`DraftError`]).

use addr_core::command::CommandLineError;
use addr_core::{
    Action, ActionKind, Binding, KeyCode, LoadoutId, Modifier, MouseButton, SequenceMode, Step,
    StepInput, StepKind,
};
use addr_input::layout::{Chord, Keymap, KeymapError};

impl Mode {
    /// Identifiant (`while_held`).
    pub fn id(self) -> &'static str {
        match self {
            Mode::Once => "once",
            Mode::WhileHeld => "while_held",
            Mode::Toggle => "toggle",
            Mode::Times => "times",
        }
    }

    /// Mode d'un identifiant ; inconnu = une fois.
    pub fn from_id(id: &str) -> Self {
        match id {
            "while_held" => Mode::WhileHeld,
            "toggle" => Mode::Toggle,
            "times" => Mode::Times,
            _ => Mode::Once,
        }
    }
}

/// Mode de répétition d'une séquence (sans le nombre, saisi à part).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Une fois.
    #[default]
    Once,
    /// Tant que maintenu.
    WhileHeld,
    /// Bascule.
    Toggle,
    /// N fois.
    Times,
}

/// Un pas de séquence en cours d'édition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepDraft {
    /// Appuyer, relâcher, taper.
    pub kind: StepKind,
    /// Touche ou bouton ; `None` = pas encore choisi.
    pub input: Option<StepInput>,
    /// Délai après le pas (ms), tel que saisi.
    pub delay: String,
}

impl Default for StepDraft {
    fn default() -> Self {
        Self {
            kind: StepKind::Tap,
            input: None,
            delay: "0".into(),
        }
    }
}

/// Contenu du formulaire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// Label du bouton.
    pub label: String,
    /// Type d'action ; `None` = groupe (DPI, Loadout) choisi sans sa variante.
    pub kind: Option<ActionKind>,
    /// Touche (action `Key`).
    pub key: Option<KeyCode>,
    /// Modificateurs (action `Key`).
    pub modifiers: Vec<Modifier>,
    /// Bouton souris (action `Mouse`).
    pub mouse: MouseButton,
    /// DPI précis pour le sniper (sinon : sniper du Loadout ou de la souris).
    pub dpi_custom: bool,
    /// Valeur du DPI sniper, telle que saisie.
    pub dpi: String,
    /// Loadout cible (action `LoadoutSet`).
    pub loadout: String,
    /// Ligne de commande (action `Exec`), telle que saisie.
    pub command: String,
    /// Mode de la séquence.
    pub mode: Mode,
    /// Nombre de répétitions (mode `Times`), tel que saisi.
    pub times: String,
    /// Pas de la séquence.
    pub steps: Vec<StepDraft>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            label: String::new(),
            kind: Some(ActionKind::Default),
            key: None,
            modifiers: Vec::new(),
            mouse: MouseButton::Middle,
            dpi_custom: false,
            dpi: "400".into(),
            loadout: String::new(),
            command: String::new(),
            mode: Mode::Once,
            times: "2".into(),
            steps: Vec::new(),
        }
    }
}

/// Formulaire incomplet ou mal rempli (le texte est rédigé et traduit côté Slint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftError {
    /// Groupe d'actions (DPI, Loadout) choisi sans sa variante.
    MissingVariant,
    /// Aucune touche choisie.
    MissingKey,
    /// Pas n° (1-based) sans touche ni bouton.
    MissingStepInput(usize),
    /// Nombre invalide (texte saisi).
    BadNumber(String),
    /// Aucun Loadout cible.
    MissingLoadout,
    /// Commande vide.
    MissingCommand,
    /// Commande mal formée (guillemet non fermé, `\` final).
    BadCommand,
    /// Refusé par la validation du modèle (détail en français).
    Invalid(String),
}

impl Draft {
    /// Brouillon d'un binding existant (`None` = comportement d'origine).
    pub fn from_binding(binding: Option<&Binding>) -> Self {
        let mut d = Draft::default();
        let Some(b) = binding else {
            return d;
        };
        d.label = b.label.clone();
        d.kind = Some(b.action.kind());
        match &b.action {
            Action::Key { key, modifiers } => {
                d.key = Some(*key);
                d.modifiers = modifiers.clone();
            }
            Action::MouseButton { button } => {
                d.mouse = *button;
            }
            Action::Sequence { mode, steps } => {
                d.mode = match mode {
                    SequenceMode::Once => Mode::Once,
                    SequenceMode::WhileHeld => Mode::WhileHeld,
                    SequenceMode::Toggle => Mode::Toggle,
                    SequenceMode::Times(n) => {
                        d.times = n.to_string();
                        Mode::Times
                    }
                    // Mode futur inconnu de cette version : affiché comme « une fois ».
                    _ => Mode::Once,
                };
                d.steps = steps
                    .iter()
                    .map(|s| StepDraft {
                        kind: s.kind,
                        input: Some(s.input),
                        delay: s.delay_ms.to_string(),
                    })
                    .collect();
            }
            Action::DpiShift { dpi: Some(v) } => {
                d.dpi_custom = true;
                d.dpi = v.to_string();
            }
            Action::LoadoutSet { id } => {
                d.loadout = id.to_string();
            }
            Action::Exec { program, args } => {
                d.command = addr_core::command::join(program, args);
            }
            // Actions sans données.
            _ => {}
        }
        d
    }

    /// Binding à enregistrer ; `None` = comportement d'origine sans label (binding retiré).
    pub fn to_binding(&self) -> Result<Option<Binding>, DraftError> {
        let label = self.label.trim().to_owned();
        let Some(kind) = self.kind else {
            return Err(DraftError::MissingVariant);
        };
        let action = match kind {
            ActionKind::Default if label.is_empty() => return Ok(None),
            ActionKind::Default => Action::Default,
            ActionKind::Disabled => Action::Disabled,
            ActionKind::Key => Action::Key {
                key: self.key.ok_or(DraftError::MissingKey)?,
                modifiers: self.modifiers.clone(),
            },
            ActionKind::MouseButton => Action::MouseButton { button: self.mouse },
            ActionKind::Sequence => Action::Sequence {
                mode: match self.mode {
                    Mode::Once => SequenceMode::Once,
                    Mode::WhileHeld => SequenceMode::WhileHeld,
                    Mode::Toggle => SequenceMode::Toggle,
                    Mode::Times => SequenceMode::Times(number(&self.times)?),
                },
                steps: self
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        Ok(Step {
                            kind: s.kind,
                            input: s.input.ok_or(DraftError::MissingStepInput(i + 1))?,
                            delay_ms: number(&s.delay)?,
                        })
                    })
                    .collect::<Result<_, DraftError>>()?,
            },
            ActionKind::DpiUp => Action::DpiUp,
            ActionKind::DpiDown => Action::DpiDown,
            ActionKind::DpiCycle => Action::DpiCycle,
            ActionKind::DpiShift => Action::DpiShift {
                dpi: if self.dpi_custom {
                    Some(number(&self.dpi)?)
                } else {
                    None
                },
            },
            ActionKind::LoadoutNext => Action::LoadoutNext,
            ActionKind::LoadoutPrev => Action::LoadoutPrev,
            ActionKind::LoadoutSet => Action::LoadoutSet {
                id: self
                    .loadout
                    .parse::<LoadoutId>()
                    .map_err(|_| DraftError::MissingLoadout)?,
            },
            ActionKind::Exec => match addr_core::command::split(&self.command) {
                Ok((program, args)) => Action::Exec { program, args },
                Err(CommandLineError::Empty) => return Err(DraftError::MissingCommand),
                Err(_) => return Err(DraftError::BadCommand),
            },
        };
        Ok(Some(Binding { label, action }))
    }
}

/// Nombre entier positif saisi (espaces tolérés).
fn number(text: &str) -> Result<u32, DraftError> {
    text.trim()
        .parse()
        .map_err(|_| DraftError::BadNumber(text.trim().to_owned()))
}

/// Pas qui tapent `text` selon le layout : pour chaque caractère, modificateurs enfoncés,
/// touche tapée, modificateurs relâchés ; `delay` après chaque caractère.
pub fn text_steps(keymap: &Keymap, text: &str, delay: u32) -> Result<Vec<StepDraft>, KeymapError> {
    let mut steps = Vec::new();
    let chords: Vec<Chord> = keymap.type_text(text)?;
    for chord in chords {
        let step = |kind, key| StepDraft {
            kind,
            input: Some(StepInput::Key(key)),
            delay: "0".into(),
        };
        for m in &chord.modifiers {
            steps.push(step(StepKind::Press, m.key()));
        }
        steps.push(step(StepKind::Tap, chord.key));
        for m in chord.modifiers.iter().rev() {
            steps.push(step(StepKind::Release, m.key()));
        }
        if let Some(last) = steps.last_mut() {
            last.delay = delay.to_string();
        }
    }
    Ok(steps)
}

/// Texte d'un accord (« Ctrl+Shift+A ») selon le layout.
pub fn chord_label(keymap: &Keymap, key: KeyCode, modifiers: &[Modifier]) -> String {
    let mut text = String::new();
    for m in modifiers {
        text.push_str(&m.to_string());
        text.push('+');
    }
    text.push_str(&keymap.label(key));
    text
}

/// Identifiant stable d'un bouton souris (celui du fichier : `wheel_up`).
pub fn mouse_id(b: MouseButton) -> &'static str {
    match b {
        MouseButton::Left => "left",
        MouseButton::Right => "right",
        MouseButton::Middle => "middle",
        MouseButton::Back => "back",
        MouseButton::Forward => "forward",
        MouseButton::WheelUp => "wheel_up",
        MouseButton::WheelDown => "wheel_down",
        MouseButton::WheelLeft => "wheel_left",
        MouseButton::WheelRight => "wheel_right",
        // Bouton futur : affiché comme clic milieu.
        _ => "middle",
    }
}

/// Bouton souris d'un identifiant.
pub fn mouse_from_id(id: &str) -> Option<MouseButton> {
    [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::Back,
        MouseButton::Forward,
        MouseButton::WheelUp,
        MouseButton::WheelDown,
        MouseButton::WheelLeft,
        MouseButton::WheelRight,
    ]
    .into_iter()
    .find(|b| mouse_id(*b) == id)
}

#[cfg(test)]
mod tests {
    use addr_core::KeyboardLayout;

    use super::*;

    fn key(name: &str) -> KeyCode {
        name.parse().unwrap()
    }

    fn round_trip(action: Action) {
        let binding = Binding {
            label: "Grenade".into(),
            action,
        };
        let draft = Draft::from_binding(Some(&binding));
        assert_eq!(draft.to_binding(), Ok(Some(binding)));
    }

    #[test]
    fn every_action_round_trips() {
        let actions = [
            Action::Disabled,
            Action::Key {
                key: key("KEY_G"),
                modifiers: vec![Modifier::Ctrl, Modifier::Shift],
            },
            Action::MouseButton {
                button: MouseButton::WheelLeft,
            },
            Action::Sequence {
                mode: SequenceMode::Times(3),
                steps: vec![
                    Step {
                        kind: StepKind::Press,
                        input: StepInput::Key(key("KEY_LEFTSHIFT")),
                        delay_ms: 0,
                    },
                    Step {
                        kind: StepKind::Tap,
                        input: StepInput::Button(MouseButton::Left),
                        delay_ms: 50,
                    },
                    Step {
                        kind: StepKind::Release,
                        input: StepInput::Key(key("KEY_LEFTSHIFT")),
                        delay_ms: 0,
                    },
                ],
            },
            Action::Sequence {
                mode: SequenceMode::WhileHeld,
                steps: vec![Step {
                    kind: StepKind::Tap,
                    input: StepInput::Key(key("KEY_E")),
                    delay_ms: 20,
                }],
            },
            Action::DpiUp,
            Action::DpiDown,
            Action::DpiCycle,
            Action::DpiShift { dpi: None },
            Action::DpiShift { dpi: Some(400) },
            Action::LoadoutNext,
            Action::LoadoutPrev,
            Action::LoadoutSet {
                id: "cs2".parse().unwrap(),
            },
            Action::Exec {
                program: "/opt/my app/run".into(),
                args: vec!["--x".into(), "a \"b\"".into()],
            },
        ];
        for a in actions {
            round_trip(a);
        }
    }

    #[test]
    fn default_means_no_binding() {
        assert_eq!(Draft::from_binding(None).to_binding(), Ok(None));
        let mut d = Draft::from_binding(None);
        d.label = "  ".into();
        assert_eq!(d.to_binding(), Ok(None));
    }

    #[test]
    fn default_keeps_its_label() {
        let binding = Binding {
            label: "Push-to-talk".into(),
            action: Action::Default,
        };
        let d = Draft::from_binding(Some(&binding));
        assert_eq!(d.kind, Some(ActionKind::Default));
        assert_eq!(d.to_binding(), Ok(Some(binding)));
    }

    #[test]
    fn incomplete_forms_are_reported() {
        let mut d = Draft {
            kind: None,
            ..Draft::default()
        };
        assert_eq!(d.to_binding(), Err(DraftError::MissingVariant));
        d.kind = Some(ActionKind::Key);
        assert_eq!(d.to_binding(), Err(DraftError::MissingKey));
        d.kind = Some(ActionKind::Sequence);
        d.steps = vec![StepDraft::default()];
        assert_eq!(d.to_binding(), Err(DraftError::MissingStepInput(1)));
        d.steps[0].input = Some(StepInput::Key(key("KEY_A")));
        d.steps[0].delay = "abc".into();
        assert_eq!(d.to_binding(), Err(DraftError::BadNumber("abc".into())));
        d.kind = Some(ActionKind::LoadoutSet);
        assert_eq!(d.to_binding(), Err(DraftError::MissingLoadout));
        d.kind = Some(ActionKind::Exec);
        assert_eq!(d.to_binding(), Err(DraftError::MissingCommand));
        d.command = "obs \"replay".into();
        assert_eq!(d.to_binding(), Err(DraftError::BadCommand));
        d.kind = Some(ActionKind::DpiShift);
        d.dpi_custom = true;
        d.dpi = " 800 ".into();
        assert_eq!(
            d.to_binding().unwrap().unwrap().action,
            Action::DpiShift { dpi: Some(800) }
        );
    }

    #[test]
    fn label_is_trimmed() {
        let d = Draft {
            kind: Some(ActionKind::Disabled),
            label: "  Grenade ".into(),
            ..Draft::default()
        };
        assert_eq!(d.to_binding().unwrap().unwrap().label, "Grenade");
    }

    #[test]
    fn text_becomes_balanced_steps() {
        let fr: KeyboardLayout = "fr".parse().unwrap();
        let km = Keymap::compile_with_locale(&fr, "fr_FR.UTF-8").unwrap();
        // « a1 » en AZERTY : KEY_Q, puis Shift+KEY_1.
        let steps = text_steps(&km, "a1", 20).unwrap();
        let inputs: Vec<_> = steps.iter().map(|s| (s.kind, s.input)).collect();
        let k = |n| Some(StepInput::Key(key(n)));
        assert_eq!(
            inputs,
            [
                (StepKind::Tap, k("KEY_Q")),
                (StepKind::Press, k("KEY_LEFTSHIFT")),
                (StepKind::Tap, k("KEY_1")),
                (StepKind::Release, k("KEY_LEFTSHIFT")),
            ]
        );
        assert_eq!(steps[0].delay, "20");
        assert_eq!(steps[3].delay, "20");
        assert_eq!(steps[1].delay, "0");
        assert!(text_steps(&km, "漢", 0).is_err());
    }

    #[test]
    fn mode_ids_round_trip() {
        for mode in [Mode::Once, Mode::WhileHeld, Mode::Toggle, Mode::Times] {
            assert_eq!(Mode::from_id(mode.id()), mode);
        }
    }

    /// Texte de `src` entre `start` et la première occurrence suivante de `end`.
    fn section<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
        let from = src
            .find(start)
            .unwrap_or_else(|| panic!("« {start} » absent"));
        let rest = &src[from..];
        &rest[..rest.find(end).unwrap_or(rest.len())]
    }

    /// Chaque type d'action a ses phrases dans `names.slint` (résumé, nom) et sa place dans
    /// le choix d'action (`actions.slint` : icône ou variante d'un groupe, dans l'ordre de
    /// `ActionKind::ALL`) : une nouvelle action ne peut pas y être oubliée.
    #[test]
    fn every_action_kind_is_named_in_slint() {
        let names = include_str!("../ui/pages/names.slint");
        let picker = include_str!("../ui/pages/actions.slint");
        let summary = section(names, "function summary(", "\n    }");
        let kind = section(names, "function kind(", "\n    }");
        let group = section(picker, "function group-of(", "\n    }");
        for k in ActionKind::ALL {
            let id = k.id();
            assert!(
                summary.contains(&format!("kind == \"{id}\"")),
                "summary : {id}"
            );
            assert!(kind.contains(&format!("id == \"{id}\"")), "kind : {id}");
        }
        let ids = |src: &str| -> Vec<String> {
            src.split("{ id: \"")
                .skip(1)
                .filter_map(|p| p.split('"').next())
                .map(str::to_owned)
                .collect()
        };
        let variants = |list: &str| ids(section(names, list, "];"));
        let mut listed = Vec::new();
        for tile in ids(section(picker, "tiles:", "];")) {
            match tile.as_str() {
                "dpi" | "loadout" => {
                    let members = variants(&format!("{tile}-kinds:"));
                    for m in &members {
                        assert!(group.contains(&format!("kind == \"{m}\"")), "group : {m}");
                    }
                    listed.extend(members);
                }
                _ => listed.push(tile),
            }
        }
        let all: Vec<&str> = ActionKind::ALL.iter().map(|k| k.id()).collect();
        assert_eq!(listed, all, "choix d'action");
    }

    #[test]
    fn mouse_ids_round_trip() {
        for id in [
            "left",
            "right",
            "middle",
            "back",
            "forward",
            "wheel_up",
            "wheel_down",
            "wheel_left",
            "wheel_right",
        ] {
            assert_eq!(mouse_id(mouse_from_id(id).unwrap()), id);
        }
        assert_eq!(mouse_from_id("x"), None);
    }
}

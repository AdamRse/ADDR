//! Brouillon de l'éditeur de binding : ce que montre le formulaire, converti en
//! [`Binding`] à l'enregistrement (et inversement à l'ouverture). Logique pure, sans Slint.
//!
//! Les champs numériques restent du texte tant que l'utilisateur tape : ils ne sont
//! vérifiés qu'à l'enregistrement ([`DraftError`]).

use addr_core::command::CommandLineError;
use addr_core::{
    Action, Binding, KeyCode, LoadoutId, Modifier, MouseButton, SequenceMode, Step, StepInput,
    StepKind,
};
use addr_input::layout::{Chord, Keymap, KeymapError};

/// Type d'action choisi dans le formulaire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// Comportement d'origine (pas de binding).
    #[default]
    Default,
    /// Bouton désactivé.
    Disabled,
    /// Touche clavier.
    Key,
    /// Bouton souris.
    Mouse,
    /// Séquence.
    Sequence,
    /// Palier DPI suivant.
    DpiUp,
    /// Palier DPI précédent.
    DpiDown,
    /// Paliers DPI en boucle.
    DpiCycle,
    /// DPI temporaire (sniper).
    DpiShift,
    /// Loadout suivant.
    LoadoutNext,
    /// Loadout précédent.
    LoadoutPrev,
    /// Loadout précis.
    LoadoutSet,
    /// Lancer une commande.
    Exec,
}

impl Kind {
    /// Tous les types, avec leur identifiant (celui de l'interface et du fichier).
    const IDS: [(Kind, &'static str); 13] = [
        (Kind::Default, "default"),
        (Kind::Disabled, "disabled"),
        (Kind::Key, "key"),
        (Kind::Mouse, "mouse"),
        (Kind::Sequence, "sequence"),
        (Kind::DpiUp, "dpi_up"),
        (Kind::DpiDown, "dpi_down"),
        (Kind::DpiCycle, "dpi_cycle"),
        (Kind::DpiShift, "dpi_shift"),
        (Kind::LoadoutNext, "loadout_next"),
        (Kind::LoadoutPrev, "loadout_prev"),
        (Kind::LoadoutSet, "loadout_set"),
        (Kind::Exec, "exec"),
    ];

    /// Identifiant (`dpi_shift`).
    pub fn id(self) -> &'static str {
        Self::IDS
            .iter()
            .find(|(k, _)| *k == self)
            .map_or("default", |(_, id)| id)
    }

    /// Type d'un identifiant ; inconnu = comportement d'origine.
    pub fn from_id(id: &str) -> Self {
        Self::IDS
            .iter()
            .find(|(_, i)| *i == id)
            .map_or(Kind::Default, |(k, _)| *k)
    }
}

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
    /// Type d'action.
    pub kind: Kind,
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
            kind: Kind::Default,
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
        d.kind = match &b.action {
            Action::Default => Kind::Default,
            Action::Disabled => Kind::Disabled,
            Action::Key { key, modifiers } => {
                d.key = Some(*key);
                d.modifiers = modifiers.clone();
                Kind::Key
            }
            Action::MouseButton { button } => {
                d.mouse = *button;
                Kind::Mouse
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
                Kind::Sequence
            }
            Action::DpiUp => Kind::DpiUp,
            Action::DpiDown => Kind::DpiDown,
            Action::DpiCycle => Kind::DpiCycle,
            Action::DpiShift { dpi } => {
                if let Some(v) = dpi {
                    d.dpi_custom = true;
                    d.dpi = v.to_string();
                }
                Kind::DpiShift
            }
            Action::LoadoutNext => Kind::LoadoutNext,
            Action::LoadoutPrev => Kind::LoadoutPrev,
            Action::LoadoutSet { id } => {
                d.loadout = id.to_string();
                Kind::LoadoutSet
            }
            Action::Exec { program, args } => {
                d.command = addr_core::command::join(program, args);
                Kind::Exec
            }
            // Action future : traitée comme « comportement d'origine » à l'édition.
            _ => Kind::Default,
        };
        d
    }

    /// Binding à enregistrer ; `None` = comportement d'origine (binding retiré).
    pub fn to_binding(&self) -> Result<Option<Binding>, DraftError> {
        let action = match self.kind {
            Kind::Default => return Ok(None),
            Kind::Disabled => Action::Disabled,
            Kind::Key => Action::Key {
                key: self.key.ok_or(DraftError::MissingKey)?,
                modifiers: self.modifiers.clone(),
            },
            Kind::Mouse => Action::MouseButton { button: self.mouse },
            Kind::Sequence => Action::Sequence {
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
            Kind::DpiUp => Action::DpiUp,
            Kind::DpiDown => Action::DpiDown,
            Kind::DpiCycle => Action::DpiCycle,
            Kind::DpiShift => Action::DpiShift {
                dpi: if self.dpi_custom {
                    Some(number(&self.dpi)?)
                } else {
                    None
                },
            },
            Kind::LoadoutNext => Action::LoadoutNext,
            Kind::LoadoutPrev => Action::LoadoutPrev,
            Kind::LoadoutSet => Action::LoadoutSet {
                id: self
                    .loadout
                    .parse::<LoadoutId>()
                    .map_err(|_| DraftError::MissingLoadout)?,
            },
            Kind::Exec => match addr_core::command::split(&self.command) {
                Ok((program, args)) => Action::Exec { program, args },
                Err(CommandLineError::Empty) => return Err(DraftError::MissingCommand),
                Err(_) => return Err(DraftError::BadCommand),
            },
        };
        Ok(Some(Binding {
            label: self.label.trim().to_owned(),
            action,
        }))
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
        d.label = "ignoré".into();
        assert_eq!(d.to_binding(), Ok(None));
    }

    #[test]
    fn incomplete_forms_are_reported() {
        let mut d = Draft {
            kind: Kind::Key,
            ..Draft::default()
        };
        assert_eq!(d.to_binding(), Err(DraftError::MissingKey));
        d.kind = Kind::Sequence;
        d.steps = vec![StepDraft::default()];
        assert_eq!(d.to_binding(), Err(DraftError::MissingStepInput(1)));
        d.steps[0].input = Some(StepInput::Key(key("KEY_A")));
        d.steps[0].delay = "abc".into();
        assert_eq!(d.to_binding(), Err(DraftError::BadNumber("abc".into())));
        d.kind = Kind::LoadoutSet;
        assert_eq!(d.to_binding(), Err(DraftError::MissingLoadout));
        d.kind = Kind::Exec;
        assert_eq!(d.to_binding(), Err(DraftError::MissingCommand));
        d.command = "obs \"replay".into();
        assert_eq!(d.to_binding(), Err(DraftError::BadCommand));
        d.kind = Kind::DpiShift;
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
            kind: Kind::Disabled,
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
    fn kind_and_mode_ids_round_trip() {
        for (kind, id) in Kind::IDS {
            assert_eq!(kind.id(), id);
            assert_eq!(Kind::from_id(id), kind);
        }
        for mode in [Mode::Once, Mode::WhileHeld, Mode::Toggle, Mode::Times] {
            assert_eq!(Mode::from_id(mode.id()), mode);
        }
        assert_eq!(Kind::from_id("?"), Kind::Default);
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

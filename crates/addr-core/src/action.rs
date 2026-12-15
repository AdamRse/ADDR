//! Actions déclenchées par un bouton (côté « cible » d'un binding).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::id::LoadoutId;
use crate::keycode::KeyCode;

/// Ce qui se passe quand on appuie sur un bouton. Liste ouverte : ajouter une variante suffit
/// (les anciens fichiers restent lisibles).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Action {
    /// Comportement d'origine du bouton (aucun remap).
    Default,
    /// Bouton désactivé : l'appui est ignoré.
    Disabled,
    /// Touche clavier, avec modificateurs éventuels.
    Key {
        /// Position physique de la touche.
        key: KeyCode,
        /// Modificateurs maintenus pendant l'appui.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Bouton souris (le clic gauche ou droit peut être placé sur un autre bouton).
    MouseButton {
        /// Bouton émis.
        button: MouseButton,
    },
    /// Suite de pas clavier/souris.
    Sequence {
        /// Mode de déclenchement.
        #[serde(default)]
        mode: SequenceMode,
        /// Pas exécutés dans l'ordre.
        steps: Vec<Step>,
    },
    /// Palier DPI suivant.
    DpiUp,
    /// Palier DPI précédent.
    DpiDown,
    /// Paliers DPI en boucle.
    DpiCycle,
    /// DPI temporaire tant que le bouton est maintenu (sniper).
    DpiShift {
        /// DPI voulu ; absent = palier sniper de la souris.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dpi: Option<u32>,
    },
    /// Loadout suivant (ordre alphabétique des identifiants).
    LoadoutNext,
    /// Loadout précédent.
    LoadoutPrev,
    /// Active un Loadout précis.
    LoadoutSet {
        /// Identifiant du Loadout.
        id: LoadoutId,
    },
    /// Lance un programme (sans shell), détaché du démon.
    /// TOML : `{ type = "exec", program = "obs", args = ["--startreplaybuffer"] }`.
    Exec {
        /// Programme : nom cherché dans le `PATH`, chemin absolu, ou `~/…`.
        program: String,
        /// Arguments passés tels quels.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        args: Vec<String>,
    },
}

/// Modificateur clavier (côté gauche ; `AltGr` = Alt droit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Modifier {
    /// Ctrl.
    Ctrl,
    /// Shift (Maj).
    Shift,
    /// Alt.
    Alt,
    /// Alt Gr.
    AltGr,
    /// Super (touche Windows/Meta).
    Super,
}

/// Bouton souris émis par une action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum MouseButton {
    /// Clic gauche (`BTN_LEFT`).
    Left,
    /// Clic droit (`BTN_RIGHT`).
    Right,
    /// Clic milieu (`BTN_MIDDLE`).
    Middle,
    /// Précédent (`BTN_SIDE`).
    Back,
    /// Suivant (`BTN_EXTRA`).
    Forward,
    /// Molette vers le haut (un cran).
    WheelUp,
    /// Molette vers le bas (un cran).
    WheelDown,
    /// Molette vers la gauche.
    WheelLeft,
    /// Molette vers la droite.
    WheelRight,
}

/// Mode de déclenchement d'une séquence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SequenceMode {
    /// Une fois par appui.
    #[default]
    Once,
    /// En boucle tant que le bouton est maintenu.
    WhileHeld,
    /// Un appui démarre la boucle, le suivant l'arrête.
    Toggle,
    /// N fois par appui (TOML : `mode = { times = 3 }`).
    Times(u32),
}

/// Nature d'un pas de séquence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Enfoncer.
    Press,
    /// Relâcher.
    Release,
    /// Enfoncer puis relâcher.
    Tap,
}

/// Entrée visée par un pas : une touche ou un bouton souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepInput {
    /// Touche clavier.
    Key(KeyCode),
    /// Bouton souris.
    Button(MouseButton),
}

/// Un pas de séquence. TOML : `{ action = "tap", key = "KEY_A", delay_ms = 20 }`
/// (exactement un champ parmi `key` et `button`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StepRepr", into = "StepRepr")]
pub struct Step {
    /// Nature du pas.
    pub kind: StepKind,
    /// Entrée visée.
    pub input: StepInput,
    /// Attente après ce pas, en millisecondes.
    pub delay_ms: u32,
}

/// Forme TOML d'un [`Step`].
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepRepr {
    action: StepKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<KeyCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    button: Option<MouseButton>,
    #[serde(default, skip_serializing_if = "is_zero")]
    delay_ms: u32,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

impl TryFrom<StepRepr> for Step {
    type Error = &'static str;

    fn try_from(r: StepRepr) -> Result<Self, Self::Error> {
        let input = match (r.key, r.button) {
            (Some(k), None) => StepInput::Key(k),
            (None, Some(b)) => StepInput::Button(b),
            _ => return Err("un pas de séquence doit avoir exactement un champ `key` ou `button`"),
        };
        Ok(Step {
            kind: r.action,
            input,
            delay_ms: r.delay_ms,
        })
    }
}

impl From<Step> for StepRepr {
    fn from(s: Step) -> Self {
        let (key, button) = match s.input {
            StepInput::Key(k) => (Some(k), None),
            StepInput::Button(b) => (None, Some(b)),
        };
        StepRepr {
            action: s.kind,
            key,
            button,
            delay_ms: s.delay_ms,
        }
    }
}

/// Type d'une [`Action`], sans ses données. Source unique des identifiants : CLI, GUI
/// (`names.slint`, vérifié par un test) et fichiers (`id()` = tag `type` du TOML).
///
/// Volontairement sans `#[non_exhaustive]` : un `match` sur ce type (éditeur de la GUI) doit
/// être complété à chaque nouvelle action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ActionKind {
    /// [`Action::Default`].
    #[default]
    Default,
    /// [`Action::Disabled`].
    Disabled,
    /// [`Action::Key`].
    Key,
    /// [`Action::MouseButton`].
    MouseButton,
    /// [`Action::Sequence`].
    Sequence,
    /// [`Action::DpiUp`].
    DpiUp,
    /// [`Action::DpiDown`].
    DpiDown,
    /// [`Action::DpiCycle`].
    DpiCycle,
    /// [`Action::DpiShift`].
    DpiShift,
    /// [`Action::LoadoutNext`].
    LoadoutNext,
    /// [`Action::LoadoutPrev`].
    LoadoutPrev,
    /// [`Action::LoadoutSet`].
    LoadoutSet,
    /// [`Action::Exec`].
    Exec,
}

impl ActionKind {
    /// Tous les types, dans l'ordre de la liste de l'éditeur.
    pub const ALL: [ActionKind; 13] = [
        ActionKind::Default,
        ActionKind::Disabled,
        ActionKind::Key,
        ActionKind::MouseButton,
        ActionKind::Sequence,
        ActionKind::DpiUp,
        ActionKind::DpiDown,
        ActionKind::DpiCycle,
        ActionKind::DpiShift,
        ActionKind::LoadoutNext,
        ActionKind::LoadoutPrev,
        ActionKind::LoadoutSet,
        ActionKind::Exec,
    ];

    /// Identifiant (`dpi_shift`), identique au tag `type` du fichier.
    pub fn id(self) -> &'static str {
        match self {
            ActionKind::Default => "default",
            ActionKind::Disabled => "disabled",
            ActionKind::Key => "key",
            ActionKind::MouseButton => "mouse_button",
            ActionKind::Sequence => "sequence",
            ActionKind::DpiUp => "dpi_up",
            ActionKind::DpiDown => "dpi_down",
            ActionKind::DpiCycle => "dpi_cycle",
            ActionKind::DpiShift => "dpi_shift",
            ActionKind::LoadoutNext => "loadout_next",
            ActionKind::LoadoutPrev => "loadout_prev",
            ActionKind::LoadoutSet => "loadout_set",
            ActionKind::Exec => "exec",
        }
    }

    /// Type d'un identifiant (`None` s'il est inconnu).
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }
}

impl Action {
    /// Type de l'action. `match` exhaustif (`#[non_exhaustive]` ne vaut qu'hors de la
    /// crate) : une nouvelle variante oblige à compléter [`ActionKind`].
    pub fn kind(&self) -> ActionKind {
        match self {
            Action::Default => ActionKind::Default,
            Action::Disabled => ActionKind::Disabled,
            Action::Key { .. } => ActionKind::Key,
            Action::MouseButton { .. } => ActionKind::MouseButton,
            Action::Sequence { .. } => ActionKind::Sequence,
            Action::DpiUp => ActionKind::DpiUp,
            Action::DpiDown => ActionKind::DpiDown,
            Action::DpiCycle => ActionKind::DpiCycle,
            Action::DpiShift { .. } => ActionKind::DpiShift,
            Action::LoadoutNext => ActionKind::LoadoutNext,
            Action::LoadoutPrev => ActionKind::LoadoutPrev,
            Action::LoadoutSet { .. } => ActionKind::LoadoutSet,
            Action::Exec { .. } => ActionKind::Exec,
        }
    }
}

impl Modifier {
    /// Touche physique du modificateur (côté gauche ; AltGr = Alt droit).
    pub fn key(self) -> KeyCode {
        KeyCode::known(match self {
            Modifier::Ctrl => 29,   // KEY_LEFTCTRL
            Modifier::Shift => 42,  // KEY_LEFTSHIFT
            Modifier::Alt => 56,    // KEY_LEFTALT
            Modifier::AltGr => 100, // KEY_RIGHTALT
            Modifier::Super => 125, // KEY_LEFTMETA
        })
    }
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Modifier::Ctrl => "Ctrl",
            Modifier::Shift => "Shift",
            Modifier::Alt => "Alt",
            Modifier::AltGr => "AltGr",
            Modifier::Super => "Super",
        })
    }
}

impl fmt::Display for MouseButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MouseButton::Left => "clic gauche",
            MouseButton::Right => "clic droit",
            MouseButton::Middle => "clic milieu",
            MouseButton::Back => "précédent",
            MouseButton::Forward => "suivant",
            MouseButton::WheelUp => "molette haut",
            MouseButton::WheelDown => "molette bas",
            MouseButton::WheelLeft => "molette gauche",
            MouseButton::WheelRight => "molette droite",
        })
    }
}

impl fmt::Display for StepInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepInput::Key(k) => k.fmt(f),
            StepInput::Button(b) => b.fmt(f),
        }
    }
}

/// Résumé lisible (CLI). L'affichage des touches selon le layout viendra d'`addr-input`.
impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Action::Default => f.write_str("comportement d'origine"),
            Action::Disabled => f.write_str("désactivé"),
            Action::Key { key, modifiers } => {
                f.write_str("touche ")?;
                for m in modifiers {
                    write!(f, "{m}+")?;
                }
                key.fmt(f)
            }
            Action::MouseButton { button } => write!(f, "souris : {button}"),
            Action::Sequence { mode, steps } => {
                let mode = match mode {
                    SequenceMode::Once => "une fois".to_owned(),
                    SequenceMode::WhileHeld => "tant que maintenu".to_owned(),
                    SequenceMode::Toggle => "bascule".to_owned(),
                    SequenceMode::Times(n) => format!("{n} fois"),
                };
                write!(f, "séquence de {} pas ({mode})", steps.len())
            }
            Action::DpiUp => f.write_str("DPI +"),
            Action::DpiDown => f.write_str("DPI −"),
            Action::DpiCycle => f.write_str("DPI en boucle"),
            Action::DpiShift { dpi: Some(d) } => write!(f, "sniper {d} DPI"),
            Action::DpiShift { dpi: None } => f.write_str("sniper (palier de la souris)"),
            Action::LoadoutNext => f.write_str("Loadout suivant"),
            Action::LoadoutPrev => f.write_str("Loadout précédent"),
            Action::LoadoutSet { id } => write!(f, "Loadout « {id} »"),
            Action::Exec { program, args } => {
                write!(f, "commande : {}", crate::command::join(program, args))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une action de chaque type (`match` exhaustif : à compléter avec `ActionKind`).
    fn sample(kind: ActionKind) -> Action {
        match kind {
            ActionKind::Default => Action::Default,
            ActionKind::Disabled => Action::Disabled,
            ActionKind::Key => Action::Key {
                key: KeyCode::known(30),
                modifiers: Vec::new(),
            },
            ActionKind::MouseButton => Action::MouseButton {
                button: MouseButton::Back,
            },
            ActionKind::Sequence => Action::Sequence {
                mode: SequenceMode::Once,
                steps: Vec::new(),
            },
            ActionKind::DpiUp => Action::DpiUp,
            ActionKind::DpiDown => Action::DpiDown,
            ActionKind::DpiCycle => Action::DpiCycle,
            ActionKind::DpiShift => Action::DpiShift { dpi: None },
            ActionKind::LoadoutNext => Action::LoadoutNext,
            ActionKind::LoadoutPrev => Action::LoadoutPrev,
            ActionKind::LoadoutSet => Action::LoadoutSet {
                id: LoadoutId::default_id(),
            },
            ActionKind::Exec => Action::Exec {
                program: "obs".into(),
                args: Vec::new(),
            },
        }
    }

    #[test]
    fn kind_ids_are_the_file_tags() {
        let mut seen = std::collections::HashSet::new();
        for kind in ActionKind::ALL {
            assert!(seen.insert(kind), "{kind:?} en double dans ALL");
            let action = sample(kind);
            assert_eq!(action.kind(), kind);
            let tag = toml::Value::try_from(&action).unwrap()["type"].clone();
            assert_eq!(tag.as_str(), Some(kind.id()), "{kind:?}");
            assert_eq!(ActionKind::from_id(kind.id()), Some(kind));
        }
        assert_eq!(ActionKind::from_id("?"), None);
    }
}

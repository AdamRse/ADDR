//! Layouts clavier : traduction keycode ↔ libellé ↔ caractère (xkbcommon), détection du
//! layout actif et suivi de ses changements.
//!
//! Les Loadouts stockent des positions physiques (D6) ; ce module sert à les **afficher**
//! dans le layout de l'utilisateur et à convertir du texte en touches.

mod detect;
mod keymap;
mod labels;

pub use detect::{DetectError, Detected, LayoutWatcher, Source, detect};
pub use keymap::{Chord, Keymap, KeymapError};

//! Modèle ADDR : Loadouts, bindings, actions, validation et stockage (sans I/O matérielle).
//!
//! - [`Loadout`], [`Binding`], [`Action`], [`DpiSettings`], [`RgbSettings`] : le modèle (cf. `specs.md`).
//! - [`format`] : fichier TOML versionné (`schema_version`) et migrations.
//! - `foreign` (fonction `foreign`) : import des exports ckb-next et iCue.
//! - [`store`] : fichiers XDG, CRUD, Loadout actif, import/export.
//! - [`window`] : règles de fenêtre et choix du Loadout selon la fenêtre active.
//! - [`theme`] : thème de la GUI (palettes intégrées, personnalisation tolérante).
//! - [`backup`] : sauvegarde complète (réglages et Loadouts) en un seul fichier.

pub mod action;
#[cfg(feature = "foreign")]
pub mod archive;
pub mod backup;
pub mod button;
pub mod color;
pub mod command;
pub mod config;
pub mod dpi;
#[cfg(feature = "foreign")]
pub mod foreign;
pub mod format;
pub mod id;
pub mod image;
pub mod keyboard_layout;
pub mod keycode;
mod keycode_table;
pub mod loadout;
pub mod rgb;
pub mod store;
pub mod theme;
pub mod validate;
pub mod window;

pub use action::{
    Action, ActionKind, Modifier, MouseButton, SequenceMode, Step, StepInput, StepKind,
};
pub use button::Button;
pub use color::Color;
pub use config::PollingRate;
pub use dpi::{DpiSettings, DpiStage};
pub use id::LoadoutId;
pub use keyboard_layout::KeyboardLayout;
pub use keycode::KeyCode;
pub use loadout::{Binding, Loadout};
pub use rgb::{Brightness, Lighting, RgbSettings, Zone};
pub use store::{Store, StoreError};
pub use theme::{Theme, ThemeBase};
pub use validate::ValidationError;
pub use window::{MatchKind, WindowInfo, WindowRule, WindowRules};

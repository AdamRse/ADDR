//! Modèle ADDR : Loadouts, bindings, actions, validation et stockage (sans I/O matérielle).
//!
//! - [`Loadout`], [`Binding`], [`Action`] : le modèle (cf. `specs.md`).
//! - [`format`] : fichier TOML versionné (`schema_version`) et migrations.
//! - [`store`] : fichiers XDG, CRUD, Loadout actif, import/export.

pub mod action;
pub mod button;
pub mod config;
pub mod format;
pub mod id;
pub mod keyboard_layout;
pub mod keycode;
mod keycode_table;
pub mod loadout;
pub mod store;
pub mod validate;

pub use action::{Action, Modifier, MouseButton, SequenceMode, Step, StepInput, StepKind};
pub use button::Button;
pub use id::LoadoutId;
pub use keyboard_layout::KeyboardLayout;
pub use keycode::KeyCode;
pub use loadout::{Binding, Loadout};
pub use store::{Store, StoreError};
pub use validate::ValidationError;

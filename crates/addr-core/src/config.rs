//! Réglages globaux (`~/.config/addr/config.toml`).

use serde::{Deserialize, Serialize};

use crate::id::LoadoutId;
use crate::keyboard_layout::KeyboardLayout;

/// Contenu de `config.toml`. Chaque nouveau réglage est un champ `#[serde(default)]`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Version du format (1).
    pub schema_version: u32,
    /// Loadout actif ; absent = « Défaut ».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_loadout: Option<LoadoutId>,
    /// Layout clavier fixé à la main ; prioritaire sur la détection automatique (D26).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard_layout: Option<KeyboardLayout>,
}

/// Version courante du format de `config.toml`.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

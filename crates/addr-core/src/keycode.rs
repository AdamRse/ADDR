//! Touche clavier en **position physique** (keycode evdev), cf. D6.
//!
//! Le Loadout stocke le nom evdev (`KEY_Q`), jamais le caractère : l'affichage selon le layout
//! est fait par `addr-input` (xkbcommon). La table vient de `linux/input-event-codes.h`.
//! Pour la régénérer :
//! `grep -E '^#define KEY_[A-Z0-9_]+\s+(0x[0-9a-fA-F]+|[0-9]+)' /usr/include/linux/input-event-codes.h`
//! (sans `KEY_MAX` ni `KEY_RESERVED`), mis en forme comme `keycode_table.rs`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::keycode_table::KEYS;

/// Keycode evdev d'une touche clavier (ex. `KEY_Q` = 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyCode(u16);

/// Nom de touche inconnu.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("touche inconnue « {0} » (attendu un nom evdev, ex. KEY_Q)")]
pub struct UnknownKey(pub String);

impl KeyCode {
    /// Construit une touche depuis son code evdev, si ce code est connu.
    pub fn from_code(code: u16) -> Option<Self> {
        KEYS.binary_search_by_key(&code, |&(_, c)| c)
            .ok()
            .map(|_| Self(code))
    }

    /// Construit une touche dont le code est garanti présent dans la table (usage interne).
    pub(crate) const fn known(code: u16) -> Self {
        Self(code)
    }

    /// Toutes les touches connues, par code croissant (ex. pour déclarer un clavier virtuel).
    pub fn all() -> impl Iterator<Item = KeyCode> {
        KEYS.iter().map(|&(_, c)| Self(c))
    }

    /// Code evdev numérique.
    pub fn code(self) -> u16 {
        self.0
    }

    /// Nom evdev canonique (`KEY_Q`).
    pub fn name(self) -> &'static str {
        KEYS.binary_search_by_key(&self.0, |&(_, c)| c)
            .map(|i| KEYS[i].0)
            // Impossible : une `KeyCode` n'est construite qu'à partir de la table.
            .unwrap_or("KEY_UNKNOWN")
    }
}

impl FromStr for KeyCode {
    type Err = UnknownKey;

    /// Accepte `KEY_Q`, `key_q` ou `q` (insensible à la casse, préfixe facultatif).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let upper = s.trim().to_ascii_uppercase();
        let full = if upper.starts_with("KEY_") {
            upper
        } else {
            format!("KEY_{upper}")
        };
        KEYS.iter()
            .find(|(name, _)| *name == full)
            .map(|&(_, code)| Self(code))
            .ok_or_else(|| UnknownKey(s.to_owned()))
    }
}

impl fmt::Display for KeyCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for KeyCode {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for KeyCode {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_and_unique() {
        assert!(KEYS.windows(2).all(|w| w[0].1 < w[1].1));
    }

    #[test]
    fn all_lists_every_key() {
        assert_eq!(KeyCode::all().count(), KEYS.len());
        assert_eq!(KeyCode::all().next().map(KeyCode::name), Some("KEY_ESC"));
    }

    #[test]
    fn parses_names_case_insensitive_and_without_prefix() {
        let q = KeyCode::from_code(16).unwrap();
        assert_eq!("KEY_Q".parse::<KeyCode>().unwrap(), q);
        assert_eq!("key_q".parse::<KeyCode>().unwrap(), q);
        assert_eq!("q".parse::<KeyCode>().unwrap(), q);
        assert_eq!(q.name(), "KEY_Q");
        assert_eq!("KEY_EQUAL".parse::<KeyCode>().unwrap().code(), 13);
    }

    #[test]
    fn rejects_unknown_names_and_codes() {
        assert!("KEY_NOPE".parse::<KeyCode>().is_err());
        assert!("".parse::<KeyCode>().is_err());
        assert!(KeyCode::from_code(0).is_none());
        assert!(KeyCode::from_code(0xffff).is_none());
    }
}

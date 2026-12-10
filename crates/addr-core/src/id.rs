//! Identifiant de Loadout : slug tiré du nom (`Counter-Strike 2` → `counter-strike-2`).
//!
//! C'est aussi le nom du fichier (`<id>.toml`). Il ne change pas quand on renomme le Loadout.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Longueur maximale d'un identifiant.
pub const ID_MAX_LEN: usize = 64;
/// Longueur maximale d'un slug avant suffixe de dédoublonnage (`-2`, `-3`…).
const SLUG_BASE_MAX_LEN: usize = 48;

/// Identifiant de Loadout valide : `[a-z0-9]+(-[a-z0-9]+)*`, 64 caractères au plus.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LoadoutId(String);

/// Identifiant mal formé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "identifiant de Loadout invalide « {0} » (minuscules, chiffres et tirets, {ID_MAX_LEN} caractères max.)"
)]
pub struct InvalidId(pub String);

impl LoadoutId {
    /// Identifiant du Loadout « Défaut », toujours présent.
    pub fn default_id() -> Self {
        Self("default".to_owned())
    }

    /// `true` pour le Loadout « Défaut ».
    pub fn is_default(&self) -> bool {
        self.0 == "default"
    }

    /// Texte de l'identifiant.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Slug tiré d'un nom (accents retirés, `loadout` si rien d'utilisable).
    pub fn slugify(name: &str) -> Self {
        let mut slug = String::new();
        for c in name.chars().flat_map(|c| c.to_lowercase()) {
            match fold_accent(c) {
                Some(s) => slug.push_str(s),
                None if c.is_ascii_alphanumeric() => slug.push(c),
                None => {
                    if !slug.is_empty() && !slug.ends_with('-') {
                        slug.push('-');
                    }
                }
            }
            if slug.len() >= SLUG_BASE_MAX_LEN {
                break;
            }
        }
        slug.truncate(SLUG_BASE_MAX_LEN);
        let slug = slug.trim_end_matches('-');
        if slug.is_empty() {
            Self("loadout".to_owned())
        } else {
            Self(slug.to_owned())
        }
    }

    /// Variante dédoublonnée : `cs2` → `cs2-2`, `cs2-3`… (n ≥ 2).
    pub fn with_suffix(&self, n: u32) -> Self {
        let suffix = format!("-{n}");
        let mut base = self.0.clone();
        base.truncate(ID_MAX_LEN - suffix.len());
        let base = base.trim_end_matches('-');
        Self(format!("{base}{suffix}"))
    }
}

/// Translittération des caractères accentués courants (FR, DE, ES…).
fn fold_accent(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => "a",
        'é' | 'è' | 'ê' | 'ë' => "e",
        'î' | 'ï' | 'í' | 'ì' => "i",
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'ø' => "o",
        'ù' | 'û' | 'ü' | 'ú' => "u",
        'ÿ' | 'ý' => "y",
        'ç' => "c",
        'ñ' => "n",
        'ß' => "ss",
        'œ' => "oe",
        'æ' => "ae",
        _ => return None,
    })
}

fn is_valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= ID_MAX_LEN
        && s.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

impl TryFrom<String> for LoadoutId {
    type Error = InvalidId;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        if is_valid(&s) {
            Ok(Self(s))
        } else {
            Err(InvalidId(s))
        }
    }
}

impl From<LoadoutId> for String {
    fn from(id: LoadoutId) -> Self {
        id.0
    }
}

impl FromStr for LoadoutId {
    type Err = InvalidId;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.to_owned())
    }
}

impl fmt::Display for LoadoutId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_examples() {
        let cases = [
            ("Counter-Strike 2", "counter-strike-2"),
            ("Défaut", "defaut"),
            ("  Élden   Ring!! ", "elden-ring"),
            ("Straße", "strasse"),
            ("日本語", "loadout"),
            ("", "loadout"),
            ("---", "loadout"),
        ];
        for (name, slug) in cases {
            assert_eq!(LoadoutId::slugify(name).as_str(), slug, "{name}");
        }
    }

    #[test]
    fn slugify_is_bounded_and_valid() {
        let id = LoadoutId::slugify(&"ab ".repeat(100));
        assert!(id.as_str().len() <= SLUG_BASE_MAX_LEN);
        assert!(is_valid(id.as_str()));
        assert!(is_valid(
            LoadoutId::slugify(&"x".repeat(100))
                .with_suffix(999)
                .as_str()
        ));
    }

    #[test]
    fn suffix() {
        assert_eq!(LoadoutId::slugify("cs2").with_suffix(2).as_str(), "cs2-2");
    }

    #[test]
    fn validation() {
        for ok in ["default", "a", "cs2", "counter-strike-2"] {
            assert!(ok.parse::<LoadoutId>().is_ok(), "{ok}");
        }
        for bad in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a b",
            "../x",
            "é",
            &"a".repeat(65),
        ] {
            assert!(bad.parse::<LoadoutId>().is_err(), "{bad}");
        }
    }
}

//! Nom d'un layout clavier XKB (`fr`, `us`, `de(nodeadkeys)`), sans compilation.
//!
//! La traduction keycode ↔ caractère est faite par `addr-input` (xkbcommon) ; ici on ne
//! manipule que le nom, pour la configuration (`keyboard_layout` dans `config.toml`).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Layout XKB : nom + variante facultative. Écrit `fr` ou `de(nodeadkeys)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyboardLayout {
    layout: String,
    variant: Option<String>,
}

/// Nom de layout invalide.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("layout invalide « {0} » (attendu ex. fr, us, de(nodeadkeys) ou fr:bepo)")]
pub struct InvalidLayout(pub String);

/// Longueur maximale d'un nom ou d'une variante (les noms XKB sont courts).
const MAX_LEN: usize = 64;

fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_LEN
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl KeyboardLayout {
    /// Construit un layout ; la variante vide équivaut à aucune variante.
    pub fn new(layout: &str, variant: Option<&str>) -> Result<Self, InvalidLayout> {
        let layout = layout.trim().to_ascii_lowercase();
        let variant = variant
            .map(|v| v.trim().to_ascii_lowercase())
            .filter(|v| !v.is_empty());
        let ok = valid_part(&layout) && variant.as_deref().is_none_or(valid_part);
        if !ok {
            let shown = match &variant {
                Some(v) => format!("{layout}({v})"),
                None => layout,
            };
            return Err(InvalidLayout(shown));
        }
        Ok(Self { layout, variant })
    }

    /// Layout américain, repli final de la détection.
    pub fn us() -> Self {
        Self {
            layout: "us".to_owned(),
            variant: None,
        }
    }

    /// Nom XKB du layout (`fr`).
    pub fn layout(&self) -> &str {
        &self.layout
    }

    /// Variante XKB (`nodeadkeys`), si elle existe.
    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }
}

impl FromStr for KeyboardLayout {
    type Err = InvalidLayout;

    /// Accepte `fr`, `de(nodeadkeys)` et `fr:bepo`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let bad = || InvalidLayout(s.to_owned());
        let (layout, variant) = if let Some(rest) = s.strip_suffix(')') {
            let (layout, variant) = rest.split_once('(').ok_or_else(bad)?;
            (layout, Some(variant))
        } else if let Some((layout, variant)) = s.split_once(':') {
            (layout, Some(variant))
        } else {
            (s, None)
        };
        // Une variante écrite doit être non vide (`fr()` et `fr:` sont refusés).
        if variant.is_some_and(|v| v.trim().is_empty()) {
            return Err(bad());
        }
        Self::new(layout, variant).map_err(|_| bad())
    }
}

impl fmt::Display for KeyboardLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.variant {
            Some(v) => write!(f, "{}({v})", self.layout),
            None => f.write_str(&self.layout),
        }
    }
}

impl Serialize for KeyboardLayout {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for KeyboardLayout {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_notations() {
        let fr: KeyboardLayout = "fr".parse().unwrap();
        assert_eq!((fr.layout(), fr.variant()), ("fr", None));
        let de: KeyboardLayout = "de(nodeadkeys)".parse().unwrap();
        assert_eq!((de.layout(), de.variant()), ("de", Some("nodeadkeys")));
        assert_eq!(
            "fr:bepo".parse::<KeyboardLayout>().unwrap().to_string(),
            "fr(bepo)"
        );
        assert_eq!(
            " US ".parse::<KeyboardLayout>().unwrap(),
            KeyboardLayout::us()
        );
        assert_eq!(KeyboardLayout::new("fr", Some("")).unwrap().variant(), None);
    }

    #[test]
    fn rejects_garbage() {
        for s in ["", "fr(", "fr()", "f r", "../etc", "fr(a b)", "fr:", "é"] {
            assert!(s.parse::<KeyboardLayout>().is_err(), "{s:?}");
        }
        assert!("a".repeat(65).parse::<KeyboardLayout>().is_err());
    }

    #[test]
    fn display_roundtrip() {
        for s in ["fr", "de(nodeadkeys)", "us(intl)"] {
            assert_eq!(s.parse::<KeyboardLayout>().unwrap().to_string(), s);
        }
    }
}

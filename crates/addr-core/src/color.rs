//! Couleur RGB, écrite `#rrggbb` dans les fichiers et la CLI.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Couleur RGB 8 bits par canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Color {
    /// Rouge.
    pub r: u8,
    /// Vert.
    pub g: u8,
    /// Bleu.
    pub b: u8,
}

impl Color {
    /// Couleur à partir de ses trois canaux.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Luminance relative (WCAG), de 0 (noir) à 1 (blanc).
    pub fn luminance(self) -> f64 {
        let linear = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    /// Texte lisible posé sur cette couleur : blanc tant que le contraste atteint 3:1 (seuil
    /// WCAG des libellés de boutons, comme les palettes intégrées), sinon noir.
    pub fn readable_text(self) -> Self {
        let on_white = 1.05 / (self.luminance() + 0.05);
        if on_white >= 3.0 {
            Self::new(0xff, 0xff, 0xff)
        } else {
            Self::new(0, 0, 0)
        }
    }
}

/// Texte qui n'est pas une couleur `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("couleur invalide « {0} » (attendu : #rrggbb)")]
pub struct InvalidColor(pub String);

impl FromStr for Color {
    type Err = InvalidColor;

    /// Accepte `#rrggbb` ou `rrggbb`, majuscules ou minuscules.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex = s.strip_prefix('#').unwrap_or(s);
        let bad = || InvalidColor(s.to_owned());
        if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
        Ok(Self::new(channel(0)?, channel(2)?, channel(4)?))
    }
}

impl TryFrom<String> for Color {
    type Error = InvalidColor;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Color> for String {
    fn from(c: Color) -> Self {
        c.to_string()
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_text_contrasts() {
        let white = Color::new(0xff, 0xff, 0xff);
        let black = Color::new(0, 0, 0);
        assert_eq!(Color::new(0x4f, 0x8c, 0xff).readable_text(), white);
        assert_eq!(Color::new(0x2f, 0x6f, 0xe0).readable_text(), white);
        assert_eq!(Color::new(0xf5, 0xc2, 0x11).readable_text(), black);
        assert_eq!(Color::new(0x7c, 0x3a, 0xed).readable_text(), white);
    }

    #[test]
    fn parses_and_prints_hex() {
        assert_eq!("#FF8000".parse(), Ok(Color::new(255, 128, 0)));
        assert_eq!("00bfff".parse(), Ok(Color::new(0, 0xbf, 0xff)));
        assert_eq!(Color::new(1, 2, 3).to_string(), "#010203");
        for bad in ["", "#fff", "#gg0000", "#ff00001", "+f0000"] {
            assert!(bad.parse::<Color>().is_err(), "{bad}");
        }
    }
}

//! Entrées physiques de la souris (côté « source » d'un binding).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Bouton physique de la Scimitar RGB Elite (19 entrées, cf. `specs.md`).
///
/// Sérialisé en `snake_case` (`side_1`, `wheel_up`…), clé des bindings dans le TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Button {
    /// Clic gauche (jamais remappable).
    Left,
    /// Clic droit (jamais remappable).
    Right,
    /// Clic de la molette.
    WheelClick,
    /// Cran de molette vers le haut.
    WheelUp,
    /// Cran de molette vers le bas.
    WheelDown,
    /// Bouton latéral 1.
    #[serde(rename = "side_1")]
    Side1,
    /// Bouton latéral 2.
    #[serde(rename = "side_2")]
    Side2,
    /// Bouton latéral 3.
    #[serde(rename = "side_3")]
    Side3,
    /// Bouton latéral 4.
    #[serde(rename = "side_4")]
    Side4,
    /// Bouton latéral 5.
    #[serde(rename = "side_5")]
    Side5,
    /// Bouton latéral 6.
    #[serde(rename = "side_6")]
    Side6,
    /// Bouton latéral 7.
    #[serde(rename = "side_7")]
    Side7,
    /// Bouton latéral 8.
    #[serde(rename = "side_8")]
    Side8,
    /// Bouton latéral 9.
    #[serde(rename = "side_9")]
    Side9,
    /// Bouton latéral 10.
    #[serde(rename = "side_10")]
    Side10,
    /// Bouton latéral 11.
    #[serde(rename = "side_11")]
    Side11,
    /// Bouton latéral 12.
    #[serde(rename = "side_12")]
    Side12,
    /// Bouton DPI + (au-dessus de la molette).
    DpiUp,
    /// Bouton DPI −.
    DpiDown,
}

impl Button {
    /// Toutes les entrées, dans l'ordre d'affichage.
    pub const ALL: [Button; 19] = [
        Button::Left,
        Button::Right,
        Button::WheelClick,
        Button::WheelUp,
        Button::WheelDown,
        Button::Side1,
        Button::Side2,
        Button::Side3,
        Button::Side4,
        Button::Side5,
        Button::Side6,
        Button::Side7,
        Button::Side8,
        Button::Side9,
        Button::Side10,
        Button::Side11,
        Button::Side12,
        Button::DpiUp,
        Button::DpiDown,
    ];

    /// Identifiant stable (`side_1`), utilisé dans le TOML et la CLI.
    pub fn id(self) -> &'static str {
        match self {
            Button::Left => "left",
            Button::Right => "right",
            Button::WheelClick => "wheel_click",
            Button::WheelUp => "wheel_up",
            Button::WheelDown => "wheel_down",
            Button::Side1 => "side_1",
            Button::Side2 => "side_2",
            Button::Side3 => "side_3",
            Button::Side4 => "side_4",
            Button::Side5 => "side_5",
            Button::Side6 => "side_6",
            Button::Side7 => "side_7",
            Button::Side8 => "side_8",
            Button::Side9 => "side_9",
            Button::Side10 => "side_10",
            Button::Side11 => "side_11",
            Button::Side12 => "side_12",
            Button::DpiUp => "dpi_up",
            Button::DpiDown => "dpi_down",
        }
    }

    /// `false` pour les clics gauche et droit : les remapper rendrait la souris inutilisable.
    pub fn is_remappable(self) -> bool {
        !matches!(self, Button::Left | Button::Right)
    }
}

impl fmt::Display for Button {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// Identifiant de bouton inconnu.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "bouton inconnu « {0} » (attendu : side_1…side_12, wheel_click, wheel_up, wheel_down, dpi_up, dpi_down)"
)]
pub struct UnknownButton(pub String);

impl FromStr for Button {
    type Err = UnknownButton;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let wanted = s.trim().to_ascii_lowercase();
        Button::ALL
            .into_iter()
            .find(|b| b.id() == wanted)
            .ok_or_else(|| UnknownButton(s.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_through_from_str_and_serde() {
        for b in Button::ALL {
            assert_eq!(b.id().parse::<Button>().unwrap(), b);
            let v = toml::Value::try_from(b).unwrap();
            assert_eq!(v.as_str(), Some(b.id()));
        }
    }

    #[test]
    fn only_left_and_right_are_protected() {
        let protected: Vec<_> = Button::ALL
            .into_iter()
            .filter(|b| !b.is_remappable())
            .collect();
        assert_eq!(protected, [Button::Left, Button::Right]);
    }
}

//! Éclairage d'un Loadout (section `[rgb]`).
//!
//! La souris ne sait afficher que des couleurs fixes (aucun effet animé pilotable, cf.
//! `protocol.md`). Section absente ou vide : l'éclairage de la souris (celui de son profil
//! enregistré, éventuellement animé) est conservé. Dès qu'une zone est réglée, ADDR prend la
//! main sur tout l'éclairage : une zone absente est éteinte, sauf l'indicateur DPI qui garde
//! alors la couleur du palier courant. Appliqué en valeurs actives par le démon (D62).

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::color::Color;

/// Zone lumineuse de la souris. Ordre = ordre d'affichage (avant → arrière).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Zone {
    /// Bande à l'avant, sous le clic droit.
    Front,
    /// Molette.
    Wheel,
    /// Indicateur DPI (absent du Loadout : couleur du palier courant).
    Dpi,
    /// Bloc des boutons latéraux.
    Side,
    /// Logo à l'arrière.
    Logo,
}

impl Zone {
    /// Toutes les zones, dans l'ordre d'affichage.
    pub const ALL: [Zone; 5] = [Zone::Front, Zone::Wheel, Zone::Dpi, Zone::Side, Zone::Logo];

    /// Nom dans les fichiers et la CLI (`front`, `dpi`…).
    pub const fn key(self) -> &'static str {
        match self {
            Zone::Front => "front",
            Zone::Wheel => "wheel",
            Zone::Dpi => "dpi",
            Zone::Side => "side",
            Zone::Logo => "logo",
        }
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl FromStr for Zone {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Zone::ALL
            .into_iter()
            .find(|z| z.key().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| {
                let keys: Vec<_> = Zone::ALL.iter().map(|z| z.key()).collect();
                format!("zone inconnue « {s} » (zones : {})", keys.join(", "))
            })
    }
}

/// Effet d'une zone. Liste extensible : un nouvel effet = une variante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Lighting {
    /// Couleur fixe.
    Static {
        /// Couleur affichée.
        color: Color,
    },
    /// Zone éteinte.
    Off,
}

impl Lighting {
    /// Couleur envoyée à la souris (noir pour une zone éteinte).
    pub const fn color(self) -> Color {
        match self {
            Lighting::Static { color } => color,
            Lighting::Off => Color::new(0, 0, 0),
        }
    }
}

impl fmt::Display for Lighting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lighting::Static { color } => write!(f, "{color}"),
            Lighting::Off => f.write_str("off"),
        }
    }
}

impl FromStr for Lighting {
    type Err = String;

    /// `off` ou une couleur `#rrggbb` (statique).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("off") {
            return Ok(Lighting::Off);
        }
        s.parse::<Color>()
            .map(|color| Lighting::Static { color })
            .map_err(|_| format!("éclairage invalide « {s} » (attendu : #rrggbb ou off)"))
    }
}

/// Section `[rgb]` d'un Loadout : zone → effet.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RgbSettings {
    /// Zones réglées. Vide = éclairage de la souris.
    pub zones: BTreeMap<Zone, Lighting>,
}

impl RgbSettings {
    /// Vrai si la section ne change rien (équivaut à son absence).
    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }

    /// Couleurs à envoyer quand ADDR a la main : chaque zone, sauf l'indicateur DPI s'il
    /// n'est pas réglé (il suit alors le palier). Vide si la section est vide.
    pub fn frame(&self) -> Vec<(Zone, Color)> {
        if self.is_empty() {
            return Vec::new();
        }
        Zone::ALL
            .into_iter()
            .filter_map(|z| match self.zones.get(&z) {
                Some(l) => Some((z, l.color())),
                None if z == Zone::Dpi => None,
                None => Some((z, Lighting::Off.color())),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zones_and_lighting() {
        assert_eq!("Logo".parse(), Ok(Zone::Logo));
        assert!("top".parse::<Zone>().is_err());
        assert_eq!("OFF".parse(), Ok(Lighting::Off));
        assert_eq!(
            "#ff8000".parse(),
            Ok(Lighting::Static {
                color: Color::new(255, 128, 0)
            })
        );
        assert!("red".parse::<Lighting>().is_err());
        assert_eq!(Lighting::Off.to_string(), "off");
    }

    #[test]
    fn frame_turns_missing_zones_off_but_leaves_the_dpi_indicator() {
        assert!(RgbSettings::default().frame().is_empty());
        let red = Color::new(255, 0, 0);
        let mut rgb = RgbSettings::default();
        rgb.zones
            .insert(Zone::Logo, Lighting::Static { color: red });
        let frame = rgb.frame();
        assert_eq!(frame.len(), 4);
        assert!(frame.contains(&(Zone::Logo, red)));
        assert!(frame.contains(&(Zone::Front, Color::default())));
        assert!(!frame.iter().any(|(z, _)| *z == Zone::Dpi));
        rgb.zones.insert(Zone::Dpi, Lighting::Off);
        assert!(rgb.frame().contains(&(Zone::Dpi, Color::default())));
    }

    #[test]
    fn toml_form() {
        let rgb: RgbSettings = toml::from_str(
            "front = { effect = \"static\", color = \"#00ff00\" }\nlogo = { effect = \"off\" }\n",
        )
        .unwrap();
        assert_eq!(rgb.zones.len(), 2);
        assert_eq!(rgb.zones[&Zone::Logo], Lighting::Off);
        assert!(toml::from_str::<RgbSettings>("top = { effect = \"off\" }").is_err());
        assert!(toml::from_str::<RgbSettings>("logo = { effect = \"blink\" }").is_err());
        assert!(
            toml::from_str::<RgbSettings>("logo = { effect = \"static\", color = \"x\" }").is_err()
        );
    }
}

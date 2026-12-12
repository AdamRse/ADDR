//! Éclairage d'un Loadout (section `[rgb]`).
//!
//! Couleurs fixes seulement (aucun effet animé pilotable, cf. `protocol.md`), toujours
//! pilotées par le démon en valeurs actives (D62). Section absente ou vide : couleurs
//! enregistrées dans la souris, lues par le démon (blanc si illisibles) ; voir
//! [`RgbSettings::resolve`]. Section réglée : une zone absente est éteinte, sauf
//! l'indicateur DPI qui garde la couleur du palier courant.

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

/// Couleur des zones quand ni le Loadout ni la souris n'en donnent (blanc : neutre, visible).
pub const DEFAULT_COLOR: Color = Color::new(255, 255, 255);

/// Section `[rgb]` d'un Loadout : zone → effet.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RgbSettings {
    /// Zones réglées. Vide = couleurs de la souris (voir [`resolve`](Self::resolve)).
    pub zones: BTreeMap<Zone, Lighting>,
}

impl RgbSettings {
    /// Vrai si la section ne change rien (équivaut à son absence).
    pub fn is_empty(&self) -> bool {
        self.zones.is_empty()
    }

    /// Toutes les zones de `colors` en couleur fixe (l'indicateur DPI absent suit le palier).
    pub fn fixed(colors: impl IntoIterator<Item = (Zone, Color)>) -> Self {
        Self {
            zones: colors
                .into_iter()
                .map(|(z, color)| (z, Lighting::Static { color }))
                .collect(),
        }
    }

    /// Couleurs par défaut : [`DEFAULT_COLOR`] partout, indicateur DPI au palier.
    pub fn default_colors() -> Self {
        Self::fixed(
            Zone::ALL
                .into_iter()
                .filter(|z| *z != Zone::Dpi)
                .map(|z| (z, DEFAULT_COLOR)),
        )
    }

    /// Éclairage appliqué pour un Loadout : sa section si elle règle une zone, sinon les
    /// couleurs enregistrées dans la souris (`mouse`), sinon [`default_colors`](Self::default_colors).
    pub fn resolve(own: Option<&RgbSettings>, mouse: Option<&RgbSettings>) -> RgbSettings {
        own.filter(|r| !r.is_empty())
            .or(mouse.filter(|r| !r.is_empty()))
            .cloned()
            .unwrap_or_else(Self::default_colors)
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
    fn resolve_prefers_the_loadout_then_the_mouse() {
        let red = Color::new(255, 0, 0);
        let mouse = RgbSettings::fixed([(Zone::Front, red)]);
        let own = RgbSettings::fixed([(Zone::Logo, red)]);
        let empty = RgbSettings::default();
        assert_eq!(RgbSettings::resolve(Some(&own), Some(&mouse)), own);
        assert_eq!(RgbSettings::resolve(Some(&empty), Some(&mouse)), mouse);
        assert_eq!(RgbSettings::resolve(None, Some(&mouse)), mouse);
        let d = RgbSettings::resolve(None, None);
        assert_eq!(d, RgbSettings::default_colors());
        assert_eq!(d.zones.len(), 4);
        assert!(!d.zones.contains_key(&Zone::Dpi));
        assert_eq!(RgbSettings::resolve(None, Some(&empty)), d);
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

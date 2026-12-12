//! Éclairage d'un Loadout (section `[rgb]`).
//!
//! Couleurs fixes seulement (aucun effet animé pilotable, cf. `protocol.md`), toujours
//! pilotées par le démon en valeurs actives (D62). Section absente ou vide : couleurs
//! enregistrées dans la souris, lues par le démon (blanc si illisibles) ; voir
//! [`RgbSettings::resolve`]. Section réglée : une zone absente est éteinte, sauf
//! l'indicateur DPI qui garde la couleur du palier courant.
//!
//! Chaque couleur fixe a une intensité (0–100 %) : la couleur envoyée est assombrie en
//! proportion, ce qui marche sur tous les modèles sans commande matérielle.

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

/// Intensité d'une zone, en pour cent (0 à 100). Écrite `brightness = 50` dans les fichiers,
/// omise à 100 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Brightness(u8);

impl Brightness {
    /// Pleine intensité (100 %).
    pub const FULL: Self = Self(100);

    /// Intensité de `percent` % ; `None` au-delà de 100.
    pub const fn new(percent: u8) -> Option<Self> {
        if percent <= 100 {
            Some(Self(percent))
        } else {
            None
        }
    }

    /// Valeur en pour cent.
    pub const fn percent(self) -> u8 {
        self.0
    }

    /// Vrai à 100 % (valeur omise dans les fichiers).
    pub fn is_full(&self) -> bool {
        *self == Self::FULL
    }

    /// `color` assombrie selon l'intensité (proportionnelle, arrondie).
    pub fn scale(self, color: Color) -> Color {
        let p = u16::from(self.0);
        // ≤ 255 puisque p ≤ 100 : la conversion ne peut pas échouer.
        let s = |c: u8| u8::try_from((u16::from(c) * p + 50) / 100).unwrap_or(u8::MAX);
        Color::new(s(color.r), s(color.g), s(color.b))
    }
}

impl Default for Brightness {
    fn default() -> Self {
        Self::FULL
    }
}

impl TryFrom<u8> for Brightness {
    type Error = String;

    fn try_from(percent: u8) -> Result<Self, Self::Error> {
        Self::new(percent).ok_or_else(|| format!("intensité invalide {percent} (0 à 100)"))
    }
}

impl From<Brightness> for u8 {
    fn from(b: Brightness) -> Self {
        b.0
    }
}

impl FromStr for Brightness {
    type Err = String;

    /// `50` ou `50%`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let t = s.trim();
        t.strip_suffix('%')
            .unwrap_or(t)
            .trim()
            .parse::<u8>()
            .map_err(|_| format!("intensité invalide « {s} » (0 à 100)"))
            .and_then(Self::try_from)
    }
}

impl fmt::Display for Brightness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} %", self.0)
    }
}

/// Effet d'une zone. Liste extensible : un nouvel effet = une variante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
#[non_exhaustive]
pub enum Lighting {
    /// Couleur fixe.
    Static {
        /// Couleur choisie (à pleine intensité).
        color: Color,
        /// Intensité (100 % si absente).
        #[serde(default, skip_serializing_if = "Brightness::is_full")]
        brightness: Brightness,
    },
    /// Zone éteinte.
    Off,
}

impl Lighting {
    /// Couleur fixe à pleine intensité.
    pub const fn fixed(color: Color) -> Self {
        Lighting::Static {
            color,
            brightness: Brightness::FULL,
        }
    }

    /// Couleur envoyée à la souris : la couleur assombrie selon l'intensité (noir pour une
    /// zone éteinte).
    pub fn color(self) -> Color {
        match self {
            Lighting::Static { color, brightness } => brightness.scale(color),
            Lighting::Off => Color::new(0, 0, 0),
        }
    }

    /// Même effet avec l'intensité `b` ; `None` si l'effet n'en a pas (zone éteinte).
    pub fn with_brightness(self, b: Brightness) -> Option<Self> {
        match self {
            Lighting::Static { color, .. } => Some(Lighting::Static {
                color,
                brightness: b,
            }),
            Lighting::Off => None,
        }
    }
}

impl fmt::Display for Lighting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Lighting::Static { color, brightness } if brightness.is_full() => {
                write!(f, "{color}")
            }
            Lighting::Static { color, brightness } => write!(f, "{color} {brightness}"),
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
            .map(Lighting::fixed)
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

    /// Règle l'intensité des zones `zones` qui ont une couleur fixe (les autres sont
    /// inchangées).
    pub fn set_brightness(&mut self, zones: &[Zone], b: Brightness) {
        for z in zones {
            if let Some(l) = self.zones.get_mut(z)
                && let Some(new) = l.with_brightness(b)
            {
                *l = new;
            }
        }
    }

    /// Règle une zone ; une couleur fixe qui en remplace une autre garde son intensité.
    pub fn set_keeping_brightness(&mut self, zone: Zone, lighting: Lighting) {
        let kept = match self.zones.get(&zone) {
            Some(Lighting::Static { brightness, .. }) => lighting.with_brightness(*brightness),
            _ => None,
        };
        self.zones.insert(zone, kept.unwrap_or(lighting));
    }

    /// Toutes les zones de `colors` en couleur fixe (l'indicateur DPI absent suit le palier).
    pub fn fixed(colors: impl IntoIterator<Item = (Zone, Color)>) -> Self {
        Self {
            zones: colors
                .into_iter()
                .map(|(z, color)| (z, Lighting::fixed(color)))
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
            Ok(Lighting::fixed(Color::new(255, 128, 0)))
        );
        assert!("red".parse::<Lighting>().is_err());
        assert_eq!(Lighting::Off.to_string(), "off");
    }

    #[test]
    fn frame_turns_missing_zones_off_but_leaves_the_dpi_indicator() {
        assert!(RgbSettings::default().frame().is_empty());
        let red = Color::new(255, 0, 0);
        let mut rgb = RgbSettings::default();
        rgb.zones.insert(Zone::Logo, Lighting::fixed(red));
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
        let dim: RgbSettings =
            toml::from_str("logo = { effect = \"static\", color = \"#ff0000\", brightness = 50 }")
                .unwrap();
        assert_eq!(dim.zones[&Zone::Logo].color(), Color::new(128, 0, 0));
        assert!(toml::to_string(&dim).unwrap().contains("brightness = 50"));
        let full = RgbSettings::fixed([(Zone::Logo, Color::new(1, 2, 3))]);
        assert!(!toml::to_string(&full).unwrap().contains("brightness"));
        assert!(
            toml::from_str::<RgbSettings>(
                "logo = { effect = \"static\", color = \"#ff0000\", brightness = 101 }"
            )
            .is_err()
        );
    }

    #[test]
    fn brightness_scales_and_parses() {
        let b = |p| Brightness::new(p).unwrap();
        assert_eq!(b(0).scale(Color::new(255, 10, 1)), Color::new(0, 0, 0));
        assert_eq!(b(100).scale(Color::new(255, 10, 1)), Color::new(255, 10, 1));
        assert_eq!(b(50).scale(Color::new(255, 10, 1)), Color::new(128, 5, 1));
        assert_eq!(Brightness::new(101), None);
        assert_eq!(" 40% ".parse(), Ok(b(40)));
        assert_eq!("40".parse(), Ok(b(40)));
        assert!("140".parse::<Brightness>().is_err());
        let red = Lighting::Static {
            color: Color::new(255, 0, 0),
            brightness: b(40),
        };
        assert_eq!(red.to_string(), "#ff0000 40 %");
        assert_eq!(Lighting::Off.with_brightness(b(10)), None);
        let mut rgb = RgbSettings::fixed([(Zone::Logo, Color::new(255, 0, 0))]);
        rgb.zones.insert(Zone::Front, Lighting::Off);
        rgb.set_brightness(&Zone::ALL, b(40));
        assert_eq!(rgb.zones[&Zone::Logo], red);
        assert_eq!(rgb.zones[&Zone::Front], Lighting::Off);
        assert!(!rgb.zones.contains_key(&Zone::Dpi));
        rgb.set_keeping_brightness(Zone::Logo, Lighting::fixed(Color::new(0, 0, 255)));
        assert_eq!(rgb.zones[&Zone::Logo].color(), Color::new(0, 0, 102));
        rgb.set_keeping_brightness(Zone::Front, Lighting::fixed(Color::new(0, 0, 255)));
        assert_eq!(rgb.zones[&Zone::Front].color(), Color::new(0, 0, 255));
    }
}

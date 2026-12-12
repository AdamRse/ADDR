//! Réglages globaux (`~/.config/addr/config.toml`).

use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::id::LoadoutId;
use crate::keyboard_layout::KeyboardLayout;
use crate::theme::ThemeBase;

/// Contenu de `config.toml`. Chaque nouveau réglage est un champ `#[serde(default)]`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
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
    /// Polling rate imposé à la souris ; absent = celui de la souris. Global et non par
    /// Loadout : le changer reconnecte la souris (D47).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub polling_rate: Option<PollingRate>,
    /// Langue de l'interface graphique (`fr`, `en`…) ; absente = langue du système.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Recherche d'une nouvelle version sur GitHub à l'ouverture de l'interface ; absent =
    /// activée ([`Config::checks_updates`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_updates: Option<bool>,
    /// Loadout remis en quittant une fenêtre qui avait une règle (un jeu) ; absent = celui
    /// choisi à la main en dernier (D51).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_loadout: Option<LoadoutId>,
    /// Bulle de notification du bureau quand le Loadout change avec la fenêtre active.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub notifications: bool,
    /// Fermer la fenêtre de l'interface la réduit dans la zone de notification.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub close_to_tray: bool,
    /// Thème de l'interface graphique, gardé brut : seule la GUI l'interprète, de façon
    /// tolérante ([`crate::theme::Theme::from_table`]). Une faute ici ne bloque jamais le démon.
    #[serde(skip_serializing_if = "toml::Table::is_empty")]
    pub theme: toml::Table,
}

impl Config {
    /// Vrai si l'interface doit chercher une mise à jour (`check_updates`, activé par défaut).
    pub fn checks_updates(&self) -> bool {
        self.check_updates.unwrap_or(true)
    }

    /// Palette de départ du thème (`base` de `[theme]`) ; celle du système si absente ou
    /// invalide.
    pub fn theme_base(&self) -> ThemeBase {
        self.theme
            .get("base")
            .and_then(toml::Value::as_str)
            .and_then(ThemeBase::parse)
            .unwrap_or_default()
    }

    /// Change la palette de départ ; les couleurs personnalisées de `[theme]` sont gardées.
    pub fn set_theme_base(&mut self, base: ThemeBase) {
        self.theme.insert(
            "base".to_owned(),
            toml::Value::String(base.name().to_owned()),
        );
    }

    /// Couleur d'accent choisie (`accent` de `[theme]`), `None` si celle de la palette.
    pub fn accent(&self) -> Option<Color> {
        self.theme
            .get("accent")
            .and_then(toml::Value::as_str)
            .and_then(|s| s.parse().ok())
    }

    /// Change la couleur d'accent et le texte posé dessus (blanc ou noir, le plus lisible) ;
    /// `None` revient à ceux de la palette.
    pub fn set_accent(&mut self, accent: Option<Color>) {
        match accent {
            Some(c) => {
                let text = |c: Color| toml::Value::String(c.to_string());
                self.theme.insert("accent".to_owned(), text(c));
                self.theme
                    .insert("accent_text".to_owned(), text(c.readable_text()));
            }
            None => {
                self.theme.remove("accent");
                self.theme.remove("accent_text");
            }
        }
    }

    /// Taille du texte choisie (`font_size` de `[theme]`, entière), `None` si celle par défaut.
    pub fn font_size(&self) -> Option<u32> {
        match self.theme.get("font_size")? {
            toml::Value::Integer(i) => u32::try_from(*i).ok(),
            toml::Value::Float(f) if f.fract() == 0.0 && *f >= 0.0 => Some(*f as u32),
            _ => None,
        }
    }

    /// Change la taille du texte ; `None` revient à celle par défaut.
    pub fn set_font_size(&mut self, size: Option<u32>) {
        match size {
            Some(px) => {
                self.theme
                    .insert("font_size".to_owned(), toml::Value::Integer(i64::from(px)));
            }
            None => {
                self.theme.remove("font_size");
            }
        }
    }
}

/// Version courante du format de `config.toml`.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Fréquence d'interrogation USB de la souris, écrite en Hz (`polling_rate = 1000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum PollingRate {
    /// 125 Hz (8 ms).
    Hz125,
    /// 250 Hz (4 ms).
    Hz250,
    /// 500 Hz (2 ms).
    Hz500,
    /// 1000 Hz (1 ms).
    Hz1000,
}

impl PollingRate {
    /// Toutes les valeurs, de la plus lente à la plus rapide.
    pub const ALL: [Self; 4] = [Self::Hz125, Self::Hz250, Self::Hz500, Self::Hz1000];

    /// Fréquence en Hz.
    pub const fn hz(self) -> u32 {
        match self {
            Self::Hz125 => 125,
            Self::Hz250 => 250,
            Self::Hz500 => 500,
            Self::Hz1000 => 1000,
        }
    }

    /// Intervalle entre deux rapports, en ms.
    pub const fn interval_ms(self) -> u8 {
        match self {
            Self::Hz125 => 8,
            Self::Hz250 => 4,
            Self::Hz500 => 2,
            Self::Hz1000 => 1,
        }
    }

    /// Fréquence correspondant à un intervalle en ms.
    pub fn from_interval_ms(ms: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.interval_ms() == ms)
    }
}

/// Fréquence non prise en charge.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("polling rate {0} Hz non pris en charge (125, 250, 500 ou 1000)")]
pub struct InvalidPollingRate(pub u32);

impl TryFrom<u32> for PollingRate {
    type Error = InvalidPollingRate;
    fn try_from(hz: u32) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|r| r.hz() == hz)
            .ok_or(InvalidPollingRate(hz))
    }
}

impl From<PollingRate> for u32 {
    fn from(r: PollingRate) -> Self {
        r.hz()
    }
}

impl std::str::FromStr for PollingRate {
    type Err = InvalidPollingRate;
    /// `1000` ou `1000hz`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let n = s.trim().trim_end_matches(['h', 'H', 'z', 'Z']).trim();
        n.parse::<u32>()
            .map_err(|_| InvalidPollingRate(0))
            .and_then(Self::try_from)
    }
}

impl std::fmt::Display for PollingRate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} Hz", self.hz())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_base_keeps_custom_colors() {
        let mut c: Config =
            toml::from_str("[theme]\nbase = \"pink\"\naccent = \"#ff0000\"").unwrap();
        assert_eq!(c.theme_base(), ThemeBase::System);
        c.set_theme_base(ThemeBase::Light);
        assert_eq!(c.theme_base(), ThemeBase::Light);
        let text = toml::to_string(&c).unwrap();
        assert!(
            text.contains("base = \"light\"") && text.contains("accent"),
            "{text}"
        );
    }

    #[test]
    fn accent_and_font_size_edit_the_theme_table() {
        let mut c = Config::default();
        assert_eq!((c.accent(), c.font_size()), (None, None));
        c.set_accent(Some(Color::new(0xf5, 0xc2, 0x11)));
        c.set_font_size(Some(18));
        assert_eq!(c.accent(), Some(Color::new(0xf5, 0xc2, 0x11)));
        assert_eq!(c.font_size(), Some(18));
        let (theme, warnings) = crate::Theme::from_table(&c.theme, true);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.accent_text, Color::new(0, 0, 0));
        assert_eq!(theme.font_size, 18.0);
        c.set_accent(None);
        c.set_font_size(None);
        assert!(c.theme.is_empty(), "{:?}", c.theme);
    }

    #[test]
    fn new_switches_are_off_and_omitted_by_default() {
        let text = toml::to_string(&Config::default()).unwrap();
        assert!(!text.contains("notifications") && !text.contains("close_to_tray"));
        let c: Config = toml::from_str(
            "notifications = true\nclose_to_tray = true\nfallback_loadout = \"cs2\"",
        )
        .unwrap();
        assert!(c.notifications && c.close_to_tray);
        assert_eq!(
            c.fallback_loadout.map(|i| i.to_string()).as_deref(),
            Some("cs2")
        );
    }

    #[test]
    fn polling_rate_conversions() {
        assert_eq!("500".parse(), Ok(PollingRate::Hz500));
        assert_eq!("125Hz".parse(), Ok(PollingRate::Hz125));
        assert!("300".parse::<PollingRate>().is_err());
        assert_eq!(PollingRate::from_interval_ms(1), Some(PollingRate::Hz1000));
        assert_eq!(PollingRate::from_interval_ms(3), None);
        let c: Config = toml::from_str("polling_rate = 250").unwrap();
        assert_eq!(c.polling_rate, Some(PollingRate::Hz250));
        assert!(toml::to_string(&c).unwrap().contains("polling_rate = 250"));
        assert!(toml::from_str::<Config>("polling_rate = 300").is_err());
    }

    #[test]
    fn update_check_is_enabled_by_default() {
        assert!(Config::default().checks_updates());
        let c: Config = toml::from_str("check_updates = false").unwrap();
        assert!(!c.checks_updates());
        assert!(
            toml::to_string(&c)
                .unwrap()
                .contains("check_updates = false")
        );
        assert!(
            !toml::to_string(&Config::default())
                .unwrap()
                .contains("check_updates")
        );
    }

    #[test]
    fn theme_is_kept_raw_and_round_trips() {
        let text = "language = \"en\"\n\n[theme]\nbase = \"light\"\nradius = \"oops\"\n";
        let c: Config = toml::from_str(text).unwrap();
        assert_eq!(c.language.as_deref(), Some("en"));
        assert_eq!(c.theme.len(), 2);
        let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        assert!(
            !toml::to_string(&Config::default())
                .unwrap()
                .contains("theme")
        );
    }
}

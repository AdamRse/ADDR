//! Thème de l'interface graphique : palettes intégrées (sombre, clair) et personnalisation
//! par la table `[theme]` de `config.toml`.
//!
//! ```toml
//! [theme]
//! base = "light"        # "system" (défaut, suit le bureau), "dark" ou "light"
//! accent = "#ff8800"    # toute couleur ou taille de `Theme::KEYS` peut être remplacée
//! radius = 4
//! ```
//!
//! La table est lue **de façon tolérante** : une entrée invalide est ignorée et signalée
//! ([`ThemeWarning`]), les autres s'appliquent. Une faute dans le thème ne gêne donc jamais
//! le démon ni la CLI, qui ne lisent pas cette table.

use std::fmt;

use crate::color::Color;

/// Palette de départ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeBase {
    /// Suit la préférence clair/sombre du bureau (défaut).
    #[default]
    System,
    /// Thème sombre.
    Dark,
    /// Thème clair.
    Light,
}

impl ThemeBase {
    /// Nom dans `config.toml`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Palette d'un nom de `config.toml` (`system`, `dark`, `light`).
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "system" => Some(Self::System),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }

    /// Palette concrète : `System` devient sombre ou clair selon le bureau (`system_dark`).
    pub const fn resolve(self, system_dark: bool) -> Self {
        match self {
            Self::System if system_dark => Self::Dark,
            Self::System => Self::Light,
            other => other,
        }
    }
}

/// Valeurs concrètes du thème, l'équivalent de variables CSS. Chaque champ correspond à une
/// propriété du `global Theme` Slint (même nom, `_` remplacé par `-`).
#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// Fond de la fenêtre.
    pub bg: Color,
    /// Fond des panneaux (barre latérale, cartes).
    pub surface: Color,
    /// Fond secondaire (survol, champs).
    pub surface_alt: Color,
    /// Bordures et séparateurs.
    pub border: Color,
    /// Texte principal.
    pub text: Color,
    /// Texte secondaire.
    pub text_muted: Color,
    /// Couleur d'accent (sélection, boutons principaux).
    pub accent: Color,
    /// Texte posé sur l'accent.
    pub accent_text: Color,
    /// État positif (souris branchée…).
    pub success: Color,
    /// Avertissement (démon arrêté…).
    pub warning: Color,
    /// Erreur, action destructrice.
    pub danger: Color,
    /// Texte posé sur `danger` (bouton de suppression).
    pub danger_text: Color,
    /// Arrondi des coins, en pixels logiques.
    pub radius: f32,
    /// Espacement de base, en pixels logiques.
    pub spacing: f32,
    /// Taille du texte courant, en pixels logiques.
    pub font_size: f32,
}

/// Nature d'une valeur du thème.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// Couleur `#rrggbb`.
    Color,
    /// Taille en pixels, bornée.
    Size {
        /// Minimum accepté.
        min: u16,
        /// Maximum accepté.
        max: u16,
    },
}

/// Entrée de `[theme]` ignorée.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeWarning {
    /// Clé fautive.
    pub key: String,
    /// Raison, lisible.
    pub reason: String,
}

impl fmt::Display for ThemeWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[theme] {} ignoré : {}", self.key, self.reason)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

impl Theme {
    /// Clés personnalisables et leur nature (ajouter une valeur : un champ, une entrée ici,
    /// une branche dans `set`, la propriété Slint du même nom).
    pub const KEYS: &'static [(&'static str, TokenKind)] = &[
        ("bg", TokenKind::Color),
        ("surface", TokenKind::Color),
        ("surface_alt", TokenKind::Color),
        ("border", TokenKind::Color),
        ("text", TokenKind::Color),
        ("text_muted", TokenKind::Color),
        ("accent", TokenKind::Color),
        ("accent_text", TokenKind::Color),
        ("success", TokenKind::Color),
        ("warning", TokenKind::Color),
        ("danger", TokenKind::Color),
        ("danger_text", TokenKind::Color),
        ("radius", TokenKind::Size { min: 0, max: 32 }),
        ("spacing", TokenKind::Size { min: 2, max: 32 }),
        ("font_size", TokenKind::Size { min: 8, max: 32 }),
    ];

    /// Thème sombre intégré.
    pub const fn dark() -> Self {
        Self {
            bg: Color::new(0x16, 0x18, 0x1d),
            surface: Color::new(0x1f, 0x22, 0x29),
            surface_alt: Color::new(0x2a, 0x2e, 0x37),
            border: Color::new(0x35, 0x3a, 0x45),
            text: Color::new(0xe6, 0xe8, 0xec),
            text_muted: Color::new(0x9a, 0xa1, 0xad),
            accent: Color::new(0x4f, 0x8c, 0xff),
            accent_text: Color::new(0xff, 0xff, 0xff),
            success: Color::new(0x3f, 0xb9, 0x7a),
            warning: Color::new(0xe0, 0xa4, 0x3a),
            danger: Color::new(0xe5, 0x53, 0x4b),
            danger_text: Color::new(0xff, 0xff, 0xff),
            radius: 6.0,
            spacing: 8.0,
            font_size: 14.0,
        }
    }

    /// Thème clair intégré.
    pub const fn light() -> Self {
        Self {
            bg: Color::new(0xf4, 0xf5, 0xf7),
            surface: Color::new(0xff, 0xff, 0xff),
            surface_alt: Color::new(0xe9, 0xec, 0xf1),
            border: Color::new(0xd5, 0xd9, 0xe0),
            text: Color::new(0x1c, 0x1f, 0x24),
            text_muted: Color::new(0x5f, 0x66, 0x73),
            accent: Color::new(0x2f, 0x6f, 0xe0),
            accent_text: Color::new(0xff, 0xff, 0xff),
            success: Color::new(0x23, 0x93, 0x5a),
            warning: Color::new(0xb7, 0x79, 0x1f),
            danger: Color::new(0xc9, 0x37, 0x2c),
            danger_text: Color::new(0xff, 0xff, 0xff),
            radius: 6.0,
            spacing: 8.0,
            font_size: 14.0,
        }
    }

    /// Palette intégrée ; `system_dark` choisit celle de `ThemeBase::System`.
    pub const fn base(base: ThemeBase, system_dark: bool) -> Self {
        match base.resolve(system_dark) {
            ThemeBase::Light => Self::light(),
            _ => Self::dark(),
        }
    }

    /// Thème issu de la table `[theme]` : palette `base`, puis remplacements. Les entrées
    /// invalides sont ignorées et renvoyées. `system_dark` : préférence du bureau, utilisée
    /// si `base` vaut `system` (ou est absente).
    pub fn from_table(table: &toml::Table, system_dark: bool) -> (Self, Vec<ThemeWarning>) {
        let mut warnings = Vec::new();
        let warn = |key: &str, reason: String| ThemeWarning {
            key: key.to_owned(),
            reason,
        };
        let base = match table.get("base") {
            None => ThemeBase::default(),
            Some(toml::Value::String(s)) => ThemeBase::parse(s).unwrap_or_else(|| {
                warnings.push(warn(
                    "base",
                    format!("« {s} » inconnu (system, dark ou light)"),
                ));
                ThemeBase::default()
            }),
            Some(_) => {
                warnings.push(warn(
                    "base",
                    "attendu : \"system\", \"dark\" ou \"light\"".to_owned(),
                ));
                ThemeBase::default()
            }
        };
        let mut theme = Self::base(base, system_dark);
        for (key, value) in table {
            if key == "base" {
                continue;
            }
            if let Err(reason) = theme.set(key, value) {
                warnings.push(warn(key, reason));
            }
        }
        (theme, warnings)
    }

    /// Remplace une valeur ; `Err` (raison lisible) si la clé ou la valeur est invalide.
    pub fn set(&mut self, key: &str, value: &toml::Value) -> Result<(), String> {
        let Some(&(_, kind)) = Self::KEYS.iter().find(|(k, _)| *k == key) else {
            return Err("clé inconnue".to_owned());
        };
        match kind {
            TokenKind::Color => {
                let s = value
                    .as_str()
                    .ok_or_else(|| "attendu : couleur \"#rrggbb\"".to_owned())?;
                let c: Color = s
                    .parse()
                    .map_err(|e: crate::color::InvalidColor| e.to_string())?;
                let slot = match key {
                    "bg" => &mut self.bg,
                    "surface" => &mut self.surface,
                    "surface_alt" => &mut self.surface_alt,
                    "border" => &mut self.border,
                    "text" => &mut self.text,
                    "text_muted" => &mut self.text_muted,
                    "accent" => &mut self.accent,
                    "accent_text" => &mut self.accent_text,
                    "success" => &mut self.success,
                    "warning" => &mut self.warning,
                    "danger" => &mut self.danger,
                    "danger_text" => &mut self.danger_text,
                    _ => return Err("clé inconnue".to_owned()),
                };
                *slot = c;
            }
            TokenKind::Size { min, max } => {
                let n = match value {
                    toml::Value::Integer(i) => *i as f64,
                    toml::Value::Float(f) => *f,
                    _ => return Err(format!("attendu : nombre de {min} à {max}")),
                };
                if !(f64::from(min)..=f64::from(max)).contains(&n) {
                    return Err(format!("{n} hors limites ({min} à {max})"));
                }
                let slot = match key {
                    "radius" => &mut self.radius,
                    "spacing" => &mut self.spacing,
                    "font_size" => &mut self.font_size,
                    _ => return Err("clé inconnue".to_owned()),
                };
                *slot = n as f32;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Table {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn defaults_to_the_system_preference() {
        let (theme, warnings) = Theme::from_table(&toml::Table::new(), true);
        assert_eq!(theme, Theme::dark());
        assert!(warnings.is_empty());
        assert_eq!(
            Theme::from_table(&toml::Table::new(), false).0,
            Theme::light()
        );
        let (forced, _) = Theme::from_table(&table("base = \"dark\""), false);
        assert_eq!(forced, Theme::dark());
        assert_eq!(ThemeBase::parse("system"), Some(ThemeBase::System));
    }

    #[test]
    fn base_and_overrides() {
        let (theme, warnings) = Theme::from_table(
            &table("base = \"light\"\naccent = \"#FF8800\"\nradius = 2.5"),
            true,
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.accent, Color::new(0xff, 0x88, 0));
        assert_eq!(theme.radius, 2.5);
        assert_eq!(theme.bg, Theme::light().bg);
    }

    #[test]
    fn invalid_entries_are_ignored_and_reported() {
        let (theme, warnings) = Theme::from_table(
            &table(
                "base = \"blue\"\naccnt = \"#000000\"\ntext = \"red\"\nspacing = 100\nborder = 3\nfont_size = 16",
            ),
            true,
        );
        let keys: Vec<_> = warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(keys.len(), 5, "{warnings:?}");
        for k in ["base", "accnt", "text", "spacing", "border"] {
            assert!(keys.contains(&k), "{k}");
        }
        assert_eq!(theme.text, Theme::dark().text);
        assert_eq!(theme.font_size, 16.0);
    }

    #[test]
    fn every_key_is_settable() {
        for (key, kind) in Theme::KEYS {
            let mut theme = Theme::dark();
            let value = match kind {
                TokenKind::Color => toml::Value::String("#123456".into()),
                TokenKind::Size { max, .. } => toml::Value::Integer(i64::from(*max)),
            };
            theme.set(key, &value).unwrap();
            assert_ne!(theme, Theme::dark(), "{key}");
        }
    }
}

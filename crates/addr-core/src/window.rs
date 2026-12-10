//! Règles de fenêtre : quelle fenêtre active déclenche quel Loadout.
//!
//! Inspiré des règles KWin : une règle compare un texte à la **classe** de la fenêtre
//! (`resourceClass`, ou son `resourceName`), en nom exact ou en « contient », sensible
//! à la casse ou non. Dans le fichier, une chaîne seule est la forme courte d'une règle
//! exacte insensible à la casse :
//! ```toml
//! window_classes = ["cs2", { class = "steam_app_", match = "contains", case_sensitive = true }]
//! ```

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::id::LoadoutId;

/// Fenêtre active signalée par le compositeur.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowInfo {
    /// Classe de la fenêtre (`resourceClass` : `cs2`, `steam_app_730`, `org.kde.konsole`).
    pub class: String,
    /// Nom de ressource (`resourceName`), souvent proche de la classe.
    pub name: String,
}

impl WindowInfo {
    /// Vrai si aucune fenêtre n'a le focus (bureau, écran vide).
    pub fn is_empty(&self) -> bool {
        self.class.is_empty() && self.name.is_empty()
    }
}

/// Façon de comparer le texte d'une règle à la classe de la fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// La classe doit être égale au texte.
    #[default]
    Exact,
    /// La classe doit contenir le texte.
    Contains,
}

/// Règle de fenêtre d'un Loadout.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WindowRule {
    /// Texte comparé à la classe de la fenêtre.
    pub class: String,
    /// Exact ou « contient ».
    pub match_kind: MatchKind,
    /// Respecter les majuscules (faux par défaut).
    pub case_sensitive: bool,
}

impl WindowRule {
    /// Règle exacte, insensible à la casse (forme courte du fichier).
    pub fn exact(class: impl Into<String>) -> Self {
        Self {
            class: class.into(),
            match_kind: MatchKind::Exact,
            case_sensitive: false,
        }
    }

    /// Vrai si la règle n'utilise que les options par défaut (écrite en chaîne seule).
    fn is_short(&self) -> bool {
        self.match_kind == MatchKind::Exact && !self.case_sensitive
    }

    /// Vrai si la règle accepte cette fenêtre (classe ou nom de ressource).
    pub fn matches(&self, window: &WindowInfo) -> bool {
        [&window.class, &window.name]
            .into_iter()
            .any(|value| !value.is_empty() && self.matches_text(value))
    }

    fn matches_text(&self, value: &str) -> bool {
        match (self.match_kind, self.case_sensitive) {
            (MatchKind::Exact, true) => value == self.class,
            (MatchKind::Exact, false) => value.to_lowercase() == self.class.to_lowercase(),
            (MatchKind::Contains, true) => value.contains(self.class.as_str()),
            (MatchKind::Contains, false) => value
                .to_lowercase()
                .contains(self.class.to_lowercase().as_str()),
        }
    }
}

impl fmt::Display for WindowRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.class)?;
        match (self.match_kind, self.case_sensitive) {
            (MatchKind::Exact, false) => Ok(()),
            (MatchKind::Exact, true) => f.write_str(" (exact, casse respectée)"),
            (MatchKind::Contains, false) => f.write_str(" (contient)"),
            (MatchKind::Contains, true) => f.write_str(" (contient, casse respectée)"),
        }
    }
}

/// Forme longue dans le fichier.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FullRule {
    class: String,
    #[serde(rename = "match", default)]
    match_kind: MatchKind,
    #[serde(default)]
    case_sensitive: bool,
}

impl Serialize for WindowRule {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.is_short() {
            s.serialize_str(&self.class)
        } else {
            FullRule {
                class: self.class.clone(),
                match_kind: self.match_kind,
                case_sensitive: self.case_sensitive,
            }
            .serialize(s)
        }
    }
}

impl<'de> Deserialize<'de> for WindowRule {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct RuleVisitor;
        impl<'de> Visitor<'de> for RuleVisitor {
            type Value = WindowRule;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("une classe de fenêtre ou { class, match, case_sensitive }")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<WindowRule, E> {
                Ok(WindowRule::exact(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<WindowRule, A::Error> {
                let r = FullRule::deserialize(de::value::MapAccessDeserializer::new(map))?;
                Ok(WindowRule {
                    class: r.class,
                    match_kind: r.match_kind,
                    case_sensitive: r.case_sensitive,
                })
            }
        }
        d.deserialize_any(RuleVisitor)
    }
}

/// Index des règles de tous les Loadouts, consulté à chaque changement de fenêtre
/// (aucune lecture de fichier à ce moment-là).
#[derive(Debug, Clone, Default)]
pub struct WindowRules {
    /// Dans l'ordre des identifiants.
    entries: Vec<(LoadoutId, Vec<WindowRule>)>,
}

impl WindowRules {
    /// Construit l'index ; `entries` doit être trié par identifiant (ordre de priorité).
    pub fn new(entries: Vec<(LoadoutId, Vec<WindowRule>)>) -> Self {
        let entries = entries.into_iter().filter(|(_, r)| !r.is_empty()).collect();
        Self { entries }
    }

    /// Vrai si aucun Loadout n'a de règle.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Loadout à appliquer pour cette fenêtre. Une règle exacte l'emporte sur une règle
    /// « contient » (plus précise) ; à égalité, le premier identifiant dans l'ordre alphabétique.
    pub fn resolve(&self, window: &WindowInfo) -> Option<&LoadoutId> {
        if window.is_empty() {
            return None;
        }
        let find = |kind: MatchKind| {
            self.entries.iter().find_map(|(id, rules)| {
                rules
                    .iter()
                    .any(|r| r.match_kind == kind && r.matches(window))
                    .then_some(id)
            })
        };
        find(MatchKind::Exact).or_else(|| find(MatchKind::Contains))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(class: &str, name: &str) -> WindowInfo {
        WindowInfo {
            class: class.into(),
            name: name.into(),
        }
    }

    fn rule(class: &str, match_kind: MatchKind, case_sensitive: bool) -> WindowRule {
        WindowRule {
            class: class.into(),
            match_kind,
            case_sensitive,
        }
    }

    #[test]
    fn matching_modes() {
        let w = win("steam_app_730", "Steam_App_730");
        assert!(WindowRule::exact("STEAM_APP_730").matches(&w));
        assert!(!WindowRule::exact("steam_app_").matches(&w));
        assert!(rule("steam_app_730", MatchKind::Exact, true).matches(&w));
        assert!(!rule("STEAM_APP_730", MatchKind::Exact, true).matches(&w));
        assert!(rule("app_", MatchKind::Contains, false).matches(&w));
        assert!(rule("App_", MatchKind::Contains, true).matches(&w)); // via le nom
        assert!(!rule("APP_", MatchKind::Contains, true).matches(&w));
        // Fenêtre vide : jamais de correspondance, même avec « contient ».
        assert!(!rule("", MatchKind::Contains, false).matches(&WindowInfo::default()));
    }

    #[test]
    fn resolve_prefers_exact_then_id_order() {
        let id = |s: &str| s.parse::<LoadoutId>().unwrap();
        let rules = WindowRules::new(vec![
            (
                id("all-games"),
                vec![rule("steam_app_", MatchKind::Contains, false)],
            ),
            (id("cs2"), vec![WindowRule::exact("steam_app_730")]),
            (id("empty"), vec![]),
            (id("z-cs2"), vec![WindowRule::exact("steam_app_730")]),
        ]);
        assert_eq!(rules.resolve(&win("steam_app_730", "")), Some(&id("cs2")));
        assert_eq!(
            rules.resolve(&win("steam_app_570", "")),
            Some(&id("all-games"))
        );
        assert_eq!(rules.resolve(&win("firefox", "")), None);
        assert_eq!(rules.resolve(&WindowInfo::default()), None);
        assert!(WindowRules::default().is_empty());
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Wrap {
        r: Vec<WindowRule>,
    }

    #[test]
    fn short_and_full_forms() {
        let w: Wrap = toml::from_str(
            r#"r = ["cs2", { class = "steam_app_", match = "contains" }, { class = "X", case_sensitive = true }]"#,
        )
        .unwrap();
        assert_eq!(
            w.r,
            [
                WindowRule::exact("cs2"),
                rule("steam_app_", MatchKind::Contains, false),
                rule("X", MatchKind::Exact, true),
            ]
        );
        let text = toml::to_string(&w).unwrap();
        assert!(text.contains("\"cs2\""), "{text}");
        assert_eq!(toml::from_str::<Wrap>(&text).unwrap(), w);
        for bad in [
            "r = [{ class = \"a\", match = \"regex\" }]",
            "r = [{ class = \"a\", foo = 1 }]",
            "r = [{ match = \"exact\" }]",
            "r = [3]",
        ] {
            assert!(toml::from_str::<Wrap>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn display() {
        assert_eq!(WindowRule::exact("cs2").to_string(), "cs2");
        assert_eq!(
            rule("a", MatchKind::Contains, true).to_string(),
            "a (contient, casse respectée)"
        );
    }
}

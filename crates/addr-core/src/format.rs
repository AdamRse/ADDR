//! Format de fichier d'un Loadout : TOML versionné par `schema_version`, avec migrations.
//!
//! Lire un fichier = TOML → table brute → migration jusqu'à [`SCHEMA_VERSION`] → types → validation.
//! Un fichier plus récent que ce binaire est refusé (jamais de perte silencieuse de données).

use serde::Serialize;
use toml::Table;

use crate::loadout::Loadout;
use crate::validate::ValidationErrors;

/// Version courante du format.
pub const SCHEMA_VERSION: u32 = 3;
/// Taille maximale d'un fichier de Loadout (garde-fou à l'import).
pub const MAX_FILE_SIZE: u64 = 1024 * 1024;

/// Migration `n` : table au format `n + 1` → format `n + 2`.
/// Pour ajouter la v4 : incrémenter [`SCHEMA_VERSION`] et ajouter `migrate_v3_to_v4` ici.
const MIGRATIONS: [fn(&mut Table); SCHEMA_VERSION as usize - 1] =
    [migrate_v1_to_v2, migrate_v2_to_v3];

/// v2 : les règles de fenêtre acceptent aussi la forme longue `{ class, match, case_sensitive }`.
/// Une chaîne v1 garde son sens (règle exacte, insensible à la casse) : rien à convertir. La
/// version change pour qu'un ADDR v1 refuse proprement un fichier qui utilise la forme longue.
fn migrate_v1_to_v2(_: &mut Table) {}

/// v3 : l'épingle (`pinned`) disparaît, un Loadout épinglé devient favori.
fn migrate_v2_to_v3(table: &mut Table) {
    if let Some(pinned) = table.remove("pinned")
        && pinned.as_bool() == Some(true)
    {
        table.insert("favorite".into(), toml::Value::Boolean(true));
    }
}

/// Fichier de Loadout illisible ou invalide.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FormatError {
    /// Syntaxe TOML ou champ inattendu (message avec ligne et colonne).
    #[error("{0}")]
    Toml(String),
    /// `schema_version` absent ou non entier positif.
    #[error("champ `schema_version` manquant ou invalide (fichier ADDR attendu)")]
    MissingVersion,
    /// Fichier créé par une version plus récente d'ADDR.
    #[error(
        "format v{found} créé par une version plus récente d'ADDR (cette version lit jusqu'à v{SCHEMA_VERSION})"
    )]
    TooNew {
        /// Version trouvée.
        found: i64,
    },
    /// Fichier plus gros que [`MAX_FILE_SIZE`].
    #[error("fichier trop gros (max. {MAX_FILE_SIZE} octets)")]
    TooLarge,
    /// Règles du modèle non respectées.
    #[error(transparent)]
    Invalid(#[from] ValidationErrors),
}

/// Lit, migre et valide un Loadout depuis du TOML.
pub fn parse(text: &str) -> Result<Loadout, FormatError> {
    if text.len() as u64 > MAX_FILE_SIZE {
        return Err(FormatError::TooLarge);
    }
    let mut table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| FormatError::Toml(e.to_string()))?;
    let version = match table.remove("schema_version") {
        Some(toml::Value::Integer(v)) if v >= 1 => v,
        _ => return Err(FormatError::MissingVersion),
    };
    if version > i64::from(SCHEMA_VERSION) {
        return Err(FormatError::TooNew { found: version });
    }
    // `version` ∈ 1..=SCHEMA_VERSION : la conversion ne peut pas échouer.
    let from = usize::try_from(version - 1).unwrap_or(0);
    for migrate in &MIGRATIONS[from..] {
        migrate(&mut table);
    }
    let loadout: Loadout = table
        .try_into()
        .map_err(|e: toml::de::Error| FormatError::Toml(e.to_string()))?;
    loadout.validate().map_err(ValidationErrors)?;
    Ok(loadout)
}

/// Forme écrite sur disque : `schema_version` en tête, puis le Loadout.
#[derive(Serialize)]
struct FileOut<'a> {
    schema_version: u32,
    #[serde(flatten)]
    loadout: &'a Loadout,
}

/// Sérialise un Loadout **validé** en TOML autonome (aucun chemin absolu).
pub fn to_toml(loadout: &Loadout) -> Result<String, FormatError> {
    loadout.validate().map_err(ValidationErrors)?;
    let body = toml::to_string(&FileOut {
        schema_version: SCHEMA_VERSION,
        loadout,
    })
    .map_err(|e| FormatError::Toml(e.to_string()))?;
    Ok(format!(
        "# Loadout ADDR — https://github.com/AdamRse/ADDR\n{body}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action, Modifier, MouseButton, SequenceMode, Step, StepInput, StepKind};
    use crate::button::Button;
    use crate::loadout::Binding;

    /// Loadout qui utilise toutes les variantes d'action.
    fn full() -> Loadout {
        let key = |n: &str| n.parse().unwrap();
        let actions = [
            Action::Default,
            Action::Disabled,
            Action::Key {
                key: key("KEY_G"),
                modifiers: vec![Modifier::Ctrl, Modifier::Shift],
            },
            Action::MouseButton {
                button: MouseButton::Left,
            },
            Action::Sequence {
                mode: SequenceMode::Times(3),
                steps: vec![
                    Step {
                        kind: StepKind::Press,
                        input: StepInput::Key(key("KEY_LEFTSHIFT")),
                        delay_ms: 0,
                    },
                    Step {
                        kind: StepKind::Tap,
                        input: StepInput::Button(MouseButton::Right),
                        delay_ms: 25,
                    },
                    Step {
                        kind: StepKind::Release,
                        input: StepInput::Key(key("KEY_LEFTSHIFT")),
                        delay_ms: 0,
                    },
                ],
            },
            Action::Sequence {
                mode: SequenceMode::Toggle,
                steps: vec![Step {
                    kind: StepKind::Tap,
                    input: StepInput::Key(key("KEY_SPACE")),
                    delay_ms: 100,
                }],
            },
            Action::DpiUp,
            Action::DpiDown,
            Action::DpiCycle,
            Action::DpiShift { dpi: Some(400) },
            Action::DpiShift { dpi: None },
            Action::LoadoutNext,
            Action::LoadoutPrev,
            Action::LoadoutSet {
                id: "default".parse().unwrap(),
            },
            Action::Exec {
                program: "obs".into(),
                args: vec!["--startreplaybuffer".into(), "a \"b\"".into()],
            },
        ];
        let mut l = Loadout::new("Counter-Strike 2");
        l.favorite = true;
        l.window_classes = vec![
            crate::window::WindowRule::exact("cs2"),
            crate::window::WindowRule {
                class: "steam_app_".into(),
                match_kind: crate::window::MatchKind::Contains,
                case_sensitive: true,
            },
        ];
        let buttons = Button::ALL.into_iter().filter(|b| b.is_remappable());
        for (button, action) in buttons.zip(actions) {
            let label = format!("label {button}");
            l.bindings.insert(button, Binding { label, action });
        }
        l
    }

    #[test]
    fn round_trip_all_actions() {
        let l = full();
        assert_eq!(l.bindings.len(), 15);
        let text = to_toml(&l).unwrap();
        assert!(text.contains("\nschema_version = 3\n"), "{text}");
        assert_eq!(parse(&text).unwrap(), l);
    }

    #[test]
    fn unset_marks_are_not_written() {
        let text = to_toml(&Loadout::new("A")).unwrap();
        assert!(!text.contains("favorite"), "{text}");
        let mut l = Loadout::new("A");
        l.favorite = true;
        let text = to_toml(&l).unwrap();
        assert!(text.contains("\nfavorite = true\n"), "{text}");
        assert_eq!(parse(&text).unwrap(), l);
    }

    #[test]
    fn documented_example_parses() {
        let text = r#"
schema_version = 1
name = "Counter-Strike 2"
window_classes = ["cs2"]

[bindings.side_1]
label = "Grenade"
action = { type = "key", key = "KEY_G" }

[bindings.side_2]
action = { type = "key", key = "KEY_Z", modifiers = ["ctrl"] }

[bindings.side_3]
label = "Spam"
action = { type = "sequence", mode = "while_held", steps = [
  { action = "tap", key = "KEY_E", delay_ms = 50 },
] }

[bindings.dpi_down]
action = { type = "dpi_shift", dpi = 400 }

[bindings.wheel_click]
action = { type = "mouse_button", button = "back" }
"#;
        let l = parse(text).unwrap();
        assert_eq!(l.name, "Counter-Strike 2");
        assert_eq!(l.bindings.len(), 5);
        assert_eq!(l.bindings[&Button::Side1].label, "Grenade");
    }

    #[test]
    fn version_checks() {
        assert!(matches!(
            parse("name = \"x\""),
            Err(FormatError::MissingVersion)
        ));
        assert!(matches!(
            parse("schema_version = 0\nname = \"x\""),
            Err(FormatError::MissingVersion)
        ));
        assert!(matches!(
            parse("schema_version = \"1\"\nname = \"x\""),
            Err(FormatError::MissingVersion)
        ));
        assert!(matches!(
            parse("schema_version = 4\nname = \"x\""),
            Err(FormatError::TooNew { found: 4 })
        ));
        assert!(parse("schema_version = 1\nname = \"x\"").is_ok());
        assert!(parse("schema_version = 2\nname = \"x\"").is_ok());
        assert!(parse("schema_version = 3\nname = \"x\"").is_ok());
    }

    #[test]
    fn v2_pinned_becomes_favorite() {
        let l = parse("schema_version = 2\nname = \"x\"\npinned = true").unwrap();
        assert!(l.favorite);
        let l = parse("schema_version = 2\nname = \"x\"\npinned = false").unwrap();
        assert!(!l.favorite);
        let l = parse("schema_version = 2\nname = \"x\"\npinned = true\nfavorite = true").unwrap();
        assert!(l.favorite);
        assert!(parse("schema_version = 3\nname = \"x\"\npinned = true").is_err());
    }

    #[test]
    fn v1_window_classes_keep_their_meaning() {
        let l = parse("schema_version = 1\nname = \"x\"\nwindow_classes = [\"cs2\"]").unwrap();
        assert_eq!(l.window_classes, [crate::window::WindowRule::exact("cs2")]);
    }

    #[test]
    fn rejects_bad_content() {
        // Limite connue de serde : un champ en trop sur une action sans paramètre
        // (`{ type = "disabled", x = 1 }`) est ignoré, pas refusé.
        let bad = [
            "schema_version = 1\nname = \"x\"\nfoo = 1",
            "schema_version = 1\nname = \"x\"\n[bindings.side_13]\naction = { type = \"disabled\" }",
            "schema_version = 1\nname = \"x\"\n[bindings.side_1]\naction = { type = \"nope\" }",
            "schema_version = 1\nname = \"x\"\n[bindings.side_1]\naction = { type = \"key\", key = \"KEY_NOPE\" }",
            "schema_version = 1\nname = \"x\"\n[bindings.side_1]\naction = { type = \"loadout_set\", id = \"../etc\" }",
            "schema_version = 1\nname = \"x\"\n[bindings.side_1]\naction = { type = \"sequence\", steps = [{ action = \"tap\" }] }",
            "schema_version = 1\nname = \"x\"\n[bindings.side_1]\naction = { type = \"sequence\", steps = [{ action = \"tap\", key = \"KEY_A\", button = \"left\" }] }",
            "schema_version = 1\nname = \"x\"\n[bindings.left]\naction = { type = \"disabled\" }",
            "schema_version = 1\nname = \"\"",
            "not toml at all [",
        ];
        for text in bad {
            assert!(parse(text).is_err(), "accepté à tort :\n{text}");
        }
    }

    #[test]
    fn protected_button_gives_validation_error() {
        let err = parse(
            "schema_version = 1\nname = \"x\"\n[bindings.right]\naction = { type = \"disabled\" }",
        )
        .unwrap_err();
        assert!(matches!(err, FormatError::Invalid(_)));
        assert!(err.to_string().contains("right"));
    }

    #[test]
    fn rejects_huge_input() {
        let text = format!(
            "schema_version = 1\nname = \"x\"\n#{}",
            "a".repeat(MAX_FILE_SIZE as usize)
        );
        assert!(matches!(parse(&text), Err(FormatError::TooLarge)));
    }
}

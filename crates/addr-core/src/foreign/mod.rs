//! Import des exports d'autres logiciels : ckb-next (`.ckb`) et iCue (`.cueprofile`).
//!
//! Seuls les boutons et les règles de fenêtre sont repris ; DPI, éclairage et le reste sont
//! ignorés. Ce qui ne peut pas être converti est signalé dans [`Conversion::warnings`] au lieu
//! de faire échouer l'import.

mod ckb;
mod icue;
mod keys;
pub(crate) mod zip;

use crate::action::Action;
use crate::button::Button;
use crate::loadout::{Binding, Loadout};
use crate::validate::Limits;
use crate::window::{MatchKind, WindowRule};

/// Logiciel d'origine d'un export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// ckb-next : archive zip contenant un ou plusieurs profils `.ini`.
    CkbNext,
    /// iCue : profil XML (`.cueprofile`).
    Icue,
}

impl Source {
    /// Nom affiché du logiciel.
    pub fn name(self) -> &'static str {
        match self {
            Source::CkbNext => "ckb-next",
            Source::Icue => "iCue",
        }
    }
}

/// Résultat d'une conversion : Loadouts valides et remarques pour l'utilisateur.
#[derive(Debug, Clone, Default)]
pub struct Conversion {
    /// Loadouts prêts à enregistrer (déjà validés).
    pub loadouts: Vec<Loadout>,
    /// Éléments ignorés ou à vérifier, en français.
    pub warnings: Vec<String>,
}

/// Export illisible (format reconnu mais contenu invalide).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("export {source_name} illisible : {reason}")]
pub struct ForeignError {
    /// Logiciel d'origine (« ckb-next », « iCue »).
    pub source_name: &'static str,
    /// Raison lisible.
    pub reason: String,
}

/// Reconnaît un export étranger d'après son contenu ; `None` : autre chose (TOML d'ADDR…).
pub fn detect(data: &[u8]) -> Option<Source> {
    if data.starts_with(b"PK\x03\x04") {
        return Some(Source::CkbNext);
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(512)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    (head.starts_with("<?xml") && head.contains("<cereal>")).then_some(Source::Icue)
}

/// Convertit un export reconnu par [`detect`]. Erreur aussi si aucun Loadout n'est utilisable.
pub fn convert(source: Source, data: &[u8]) -> Result<Conversion, ForeignError> {
    let result = match source {
        Source::CkbNext => ckb::convert(data),
        Source::Icue => icue::convert(data),
    };
    let error = |reason| ForeignError {
        source_name: source.name(),
        reason,
    };
    let conversion = result.map_err(error)?;
    if conversion.loadouts.is_empty() {
        let details = conversion.warnings.join(" ; ");
        return Err(error(format!("aucun bouton utilisable ({details})")));
    }
    Ok(conversion)
}

/// Loadout en construction : n'ajoute que des bindings valides, note le reste.
struct Builder<'a> {
    loadout: Loadout,
    warnings: &'a mut Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(name: &str, fallback: &str, warnings: &'a mut Vec<String>) -> Self {
        let name = name.trim();
        let name: String = if name.is_empty() { fallback } else { name }
            .chars()
            .take(Limits::NAME_MAX)
            .collect();
        Self {
            loadout: Loadout::new(name),
            warnings,
        }
    }

    /// Ajoute une remarque préfixée par le nom du Loadout.
    fn warn(&mut self, text: impl AsRef<str>) {
        let line = format!("{} : {}", self.loadout.name, text.as_ref());
        self.warnings.push(line);
    }

    /// Ajoute un binding s'il est valide (sinon remarque).
    fn bind(&mut self, button: Button, label: &str, action: Action) {
        if !button.is_remappable() {
            self.warn(format!(
                "{button} ignoré (clics gauche et droit jamais remappés)"
            ));
            return;
        }
        let label: String = label.trim().chars().take(Limits::LABEL_MAX).collect();
        let binding = Binding { label, action };
        let mut probe = Loadout::new(self.loadout.name.clone());
        probe.bindings.insert(button, binding.clone());
        match probe.validate() {
            Ok(()) => {
                self.loadout.bindings.insert(button, binding);
            }
            Err(errors) => {
                let reasons: Vec<String> = errors.iter().map(ToString::to_string).collect();
                self.warn(format!("{button} ignoré ({})", reasons.join(", ")));
            }
        }
    }

    /// Ajoute une règle de fenêtre (doublons et texte vide ignorés).
    fn rule(&mut self, rule: WindowRule) {
        let rules = &mut self.loadout.window_classes;
        if rule.class.is_empty() || rules.contains(&rule) {
            return;
        }
        if rules.len() == Limits::WINDOW_CLASSES_MAX {
            self.warn(format!("règle « {} » ignorée (trop de règles)", rule.class));
            return;
        }
        rules.push(rule);
    }

    /// Termine : ajoute le Loadout à `out`, sauf s'il n'a aucun bouton (remarque).
    fn finish(self, out: &mut Vec<Loadout>) {
        let loadout = self.loadout;
        if loadout.bindings.is_empty() {
            self.warnings.push(format!(
                "{} : aucun bouton configuré, non importé",
                loadout.name
            ));
            return;
        }
        if let Err(errors) = loadout.validate() {
            let reasons: Vec<String> = errors.iter().map(ToString::to_string).collect();
            self.warnings.push(format!(
                "{} : non importé ({})",
                loadout.name,
                reasons.join(", ")
            ));
            return;
        }
        out.push(loadout);
    }
}

/// Règle « contient », casse ignorée, tirée d'un titre de fenêtre ou d'un nom de programme :
/// minuscules, sans espaces ni ponctuation (« Baldur's Gate 3 » → `baldursgate3`).
fn approx_rule(text: &str) -> WindowRule {
    let class: String = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .take(Limits::WINDOW_CLASS_MAX)
        .collect();
    WindowRule {
        class,
        match_kind: MatchKind::Contains,
        case_sensitive: false,
    }
}

/// Nom de fichier sans dossier ni extension (`C:/…/dota2.exe` → `dota2`).
fn program_stem(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_from_content() {
        assert_eq!(detect(b"PK\x03\x04rest"), Some(Source::CkbNext));
        let xml = "\u{feff}<?xml version=\"1.0\"?>\r\n<cereal>";
        assert_eq!(detect(xml.as_bytes()), Some(Source::Icue));
        assert_eq!(detect(b"schema_version = 2"), None);
        assert_eq!(detect(b"<?xml version=\"1.0\"?><other/>"), None);
    }

    #[test]
    fn approximates_titles_and_programs() {
        assert_eq!(approx_rule("Baldur's Gate 3").class, "baldursgate3");
        assert_eq!(approx_rule("Dota 2").class, "dota2");
        assert_eq!(program_stem("C:/Program Files/dota 2/dota2.exe"), "dota2");
        assert_eq!(program_stem("/usr/bin/code"), "code");
        assert_eq!(program_stem("C:\\Games\\.hidden"), ".hidden");
    }
}

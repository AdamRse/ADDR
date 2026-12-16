//! Choix de la langue de l'interface. Les textes source (`@tr`) sont en français ; les
//! traductions sont intégrées au binaire (`lang/<langue>/LC_MESSAGES/addr-gui.po`, D55).
//! Sans réglage, Slint suit la langue du système (`LANG`…), français par défaut.

/// Langues disponibles : (code de `config.toml`, nom de traduction Slint ; vide = source).
const LANGUAGES: &[(&str, &str)] = &[("fr", ""), ("en", "en")];

/// Traduction Slint correspondant au réglage `language` (`fr`, `en`, `en_US.UTF-8`…).
/// `None` si la langue n'est pas disponible.
pub fn bundle_for(language: &str) -> Option<&'static str> {
    let base = language
        .split(['_', '-', '.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(code, _)| *code == base)
        .map(|(_, bundle)| *bundle)
}

/// Langue du système (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES` puis `LANG`), vide si inconnue.
fn system_language() -> String {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .map(|v| v.split(':').next().unwrap_or_default().to_owned())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// Impose la langue du réglage, ou celle du système (`None`). Possible à tout moment :
/// Slint retraduit l'interface ouverte.
pub fn select(language: Option<&str>) {
    let Some(language) = language else {
        // Langue du système non traduite : textes source (français).
        let bundle = bundle_for(&system_language()).unwrap_or("");
        if let Err(e) = slint::select_bundled_translation(bundle) {
            log::warn!("langue du système : {e}");
        }
        return;
    };
    match bundle_for(language) {
        Some(bundle) => {
            if let Err(e) = slint::select_bundled_translation(bundle) {
                log::warn!("langue « {language} » : {e}");
            }
        }
        None => {
            let known: Vec<_> = LANGUAGES.iter().map(|(c, _)| *c).collect();
            log::warn!(
                "langue « {language} » non disponible ({}) : langue du système utilisée",
                known.join(", ")
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_settings_to_bundles() {
        assert_eq!(bundle_for("fr"), Some(""));
        assert_eq!(bundle_for("fr_FR.UTF-8"), Some(""));
        assert_eq!(bundle_for("EN"), Some("en"));
        assert_eq!(bundle_for("en-GB"), Some("en"));
        assert_eq!(bundle_for("de"), None);
        assert_eq!(bundle_for(""), None);
    }

    /// Chaque `@tr("…")` des fichiers `.slint` doit avoir sa traduction anglaise.
    #[test]
    fn english_translation_is_complete() {
        let po = include_str!("../lang/en/LC_MESSAGES/addr-gui.po");
        let sources = [
            include_str!("../ui/app.slint"),
            include_str!("../ui/widgets.slint"),
            include_str!("../ui/pages/registry.slint"),
            include_str!("../ui/pages/placeholder.slint"),
            include_str!("../ui/state.slint"),
            include_str!("../ui/pages/loadouts.slint"),
            include_str!("../ui/pages/buttons.slint"),
            include_str!("../ui/pages/editor.slint"),
            include_str!("../ui/pages/lighting.slint"),
            include_str!("../ui/pages/dpi.slint"),
            include_str!("../ui/pages/keyboard.slint"),
            include_str!("../ui/pages/mouse.slint"),
            include_str!("../ui/pages/names.slint"),
            include_str!("../ui/pages/actions.slint"),
            include_str!("../ui/pages/settings.slint"),
        ];
        for src in sources {
            for part in src.split("@tr(\"").skip(1) {
                let msg = part.split('"').next().unwrap();
                assert!(
                    po.contains(&format!("msgid \"{msg}\"")),
                    "non traduit : {msg}"
                );
            }
        }
    }
}

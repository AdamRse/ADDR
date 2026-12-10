//! Compile l'interface Slint (`ui/`) et intègre les traductions (`lang/`, D55).
//! Pas de contexte de traduction par défaut : un même texte a une seule traduction, quel que
//! soit le composant, et le fichier `.po` reste simple.

use slint_build::{CompilerConfiguration, DefaultTranslationContext};

fn main() {
    let config = CompilerConfiguration::new()
        .with_bundled_translations("lang")
        .with_default_translation_context(DefaultTranslationContext::None);
    #[allow(clippy::expect_used)] // Script de compilation : un échec doit arrêter la compilation.
    slint_build::compile_with_config("ui/app.slint", config).expect("compilation de ui/app.slint");
}

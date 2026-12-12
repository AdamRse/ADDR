//! Page Réglages : réglages globaux de `config.toml` (mises à jour, polling rate, langue,
//! thème). Chaque changement est enregistré aussitôt par le thread du client ; la config
//! relue revient par [`crate::client::Update::Config`] et s'applique à chaud (thème, langue).

use addr_core::config::Config;
use addr_core::{PollingRate, Theme, ThemeBase};
use slint::ComponentHandle;

use crate::client::Command;
use crate::pages::Shared;
use crate::{i18n, theme, ui};

/// Réglage modifié depuis la page.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Setting {
    /// Recherche d'une nouvelle version à l'ouverture de l'interface.
    CheckUpdates(bool),
    /// Polling rate imposé (`None` : celui de la souris).
    PollingRate(Option<PollingRate>),
    /// Langue (`None` : celle du système).
    Language(Option<String>),
    /// Palette de départ du thème.
    ThemeBase(ThemeBase),
}

impl Setting {
    /// Reporte le réglage dans la configuration.
    pub fn apply(self, config: &mut Config) {
        match self {
            Self::CheckUpdates(on) => config.check_updates = Some(on),
            Self::PollingRate(rate) => config.polling_rate = rate,
            Self::Language(lang) => config.language = lang,
            Self::ThemeBase(base) => config.set_theme_base(base),
        }
    }

    /// Vrai si le démon doit relire la configuration (il applique le polling rate).
    pub fn concerns_daemon(&self) -> bool {
        matches!(self, Self::PollingRate(_))
    }
}

/// Polling rate choisi dans la page (`""` : celui de la souris, sinon les Hz).
fn parse_polling(id: &str) -> Option<Option<PollingRate>> {
    if id.is_empty() {
        return Some(None);
    }
    id.parse().ok().map(Some)
}

/// Branche les callbacks du global `Settings`.
pub fn connect(window: &ui::AppWindow, pages: &Shared) {
    let g = window.global::<ui::Settings>();
    let send = |pages: &Shared, s: Setting| pages.borrow().send(Command::SetSetting(s));
    let p = std::rc::Rc::clone(pages);
    g.on_set_check_updates(move |on| send(&p, Setting::CheckUpdates(on)));
    let p = std::rc::Rc::clone(pages);
    g.on_set_polling_rate(move |id| match parse_polling(&id) {
        Some(rate) => send(&p, Setting::PollingRate(rate)),
        None => log::warn!("polling rate inconnu : {id}"),
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_language(move |id| {
        let lang = (!id.is_empty()).then(|| id.to_string());
        send(&p, Setting::Language(lang));
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_theme_base(move |id| match ThemeBase::parse(&id) {
        Some(base) => send(&p, Setting::ThemeBase(base)),
        None => log::warn!("thème inconnu : {id}"),
    });
}

/// Affiche la configuration dans la page et applique thème et langue (au démarrage puis à
/// chaque modification de `config.toml`, par l'interface ou à la main).
pub fn on_config(window: &ui::AppWindow, config: &Config) {
    let (t, warnings) = Theme::from_table(&config.theme, true);
    for w in &warnings {
        log::warn!("{w}");
    }
    theme::apply(window, &t);

    let g = window.global::<ui::Settings>();
    let language = config.language.clone().unwrap_or_default();
    // Changer de langue retraduit toute l'interface : seulement si elle a changé.
    if g.get_language() != language.as_str() || !g.get_ready() {
        i18n::select(config.language.as_deref());
    }
    g.set_language(language.into());
    g.set_check_updates(config.checks_updates());
    g.set_polling_rate(
        config
            .polling_rate
            .map(|r| r.hz().to_string())
            .unwrap_or_default()
            .into(),
    );
    g.set_theme_base(config.theme_base().name().into());
    g.set_ready(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_change_only_their_field() {
        let mut c = Config {
            language: Some("en".into()),
            ..Config::default()
        };
        Setting::CheckUpdates(false).apply(&mut c);
        Setting::PollingRate(Some(PollingRate::Hz500)).apply(&mut c);
        Setting::ThemeBase(ThemeBase::Light).apply(&mut c);
        assert_eq!(c.check_updates, Some(false));
        assert_eq!(c.polling_rate, Some(PollingRate::Hz500));
        assert_eq!(c.theme_base(), ThemeBase::Light);
        assert_eq!(c.language.as_deref(), Some("en"));
        Setting::Language(None).apply(&mut c);
        assert_eq!(c.language, None);
    }

    #[test]
    fn polling_ids() {
        assert_eq!(parse_polling(""), Some(None));
        assert_eq!(parse_polling("250"), Some(Some(PollingRate::Hz250)));
        assert_eq!(parse_polling("300"), None);
        assert!(Setting::PollingRate(None).concerns_daemon());
        assert!(!Setting::CheckUpdates(true).concerns_daemon());
    }
}

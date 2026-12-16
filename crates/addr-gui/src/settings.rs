//! Page Réglages : réglages globaux de `config.toml` (polling rate, Loadout de repli,
//! notifications, layout clavier, apparence, mises à jour…). Chaque changement est enregistré
//! aussitôt par le thread du client ; la config relue revient par
//! [`crate::client::Update::Config`] et s'applique à chaud (thème, langue).

use std::cell::{Cell, RefCell};

use addr_core::config::Config;
use addr_core::{Color, KeyboardLayout, LoadoutId, PollingRate, Theme, ThemeBase};
use slint::ComponentHandle;

use crate::client::Command;
use crate::pages::Shared;
use crate::tray::{TrayEvent, TrayLabels};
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
    /// Couleur d'accent (`None` : celle de la palette).
    Accent(Option<Color>),
    /// Taille du texte en px (`None` : celle par défaut).
    FontSize(Option<u32>),
    /// Layout clavier forcé (`None` : détection automatique).
    KeyboardLayout(Option<KeyboardLayout>),
    /// Loadout remis en quittant un jeu (`None` : le dernier choisi à la main).
    FallbackLoadout(Option<LoadoutId>),
    /// Bulle quand le Loadout change avec la fenêtre.
    Notifications(bool),
    /// Fermer la fenêtre la réduit dans la zone de notification.
    CloseToTray(bool),
}

impl Setting {
    /// Reporte le réglage dans la configuration.
    pub fn apply(self, config: &mut Config) {
        match self {
            Self::CheckUpdates(on) => config.check_updates = Some(on),
            Self::PollingRate(rate) => config.polling_rate = rate,
            Self::Language(lang) => config.language = lang,
            Self::ThemeBase(base) => config.set_theme_base(base),
            Self::Accent(color) => config.set_accent(color),
            Self::FontSize(px) => config.set_font_size(px),
            Self::KeyboardLayout(layout) => config.keyboard_layout = layout,
            Self::FallbackLoadout(id) => config.fallback_loadout = id,
            Self::Notifications(on) => config.notifications = on,
            Self::CloseToTray(on) => config.close_to_tray = on,
        }
    }

    /// Vrai si le démon doit relire la configuration (polling rate, repli, notifications).
    pub fn concerns_daemon(&self) -> bool {
        matches!(
            self,
            Self::PollingRate(_) | Self::FallbackLoadout(_) | Self::Notifications(_)
        )
    }
}

/// Polling rate choisi dans la page (`""` : celui de la souris, sinon les Hz).
fn parse_polling(id: &str) -> Option<Option<PollingRate>> {
    if id.is_empty() {
        return Some(None);
    }
    id.parse().ok().map(Some)
}

/// Valeur facultative choisie dans la page : `""` = aucune, sinon analysée.
fn parse_optional<T: std::str::FromStr>(id: &str) -> Option<Option<T>> {
    if id.is_empty() {
        return Some(None);
    }
    id.parse().ok().map(Some)
}

thread_local! {
    /// Dernière configuration reçue et préférence sombre du bureau : le thème « Système »
    /// dépend des deux (thread de Slint).
    static LAST: RefCell<Option<Config>> = const { RefCell::new(None) };
    static SYSTEM_DARK: Cell<bool> = const { Cell::new(true) };
    /// Envoi des commandes (posé par `connect`), pour l'icône de la zone de notification.
    static PAGES: RefCell<Option<Shared>> = const { RefCell::new(None) };
    /// Dernière demande envoyée pour l'icône (`None` : aucune encore).
    static TRAY_SENT: RefCell<Option<Option<TrayLabels>>> = const { RefCell::new(None) };
    /// Icône publiée : fermer la fenêtre la cache au lieu de quitter.
    static TRAY_ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Lancée cachée (ouverture de session) et jamais affichée depuis.
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
    /// Noms des Loadouts (identifiant, nom), pour afficher le Loadout de repli.
    static NAMES: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// Vrai si fermer la fenêtre doit seulement la cacher (icône publiée).
pub fn closes_to_tray() -> bool {
    TRAY_ACTIVE.with(Cell::get)
}

/// Lancement caché (ouverture de session) : sans icône, l'interface quittera au lieu de
/// s'afficher.
pub fn start_hidden() {
    HIDDEN.with(|h| h.set(true));
}

/// Icône publiée ou retirée par le client.
pub fn on_tray_active(window: &ui::AppWindow, on: bool) {
    TRAY_ACTIVE.with(|a| a.set(on));
    window.global::<ui::Settings>().set_tray_active(on);
    if on {
        return;
    }
    // Icône impossible au démarrage de la session : quitter plutôt qu'ouvrir une fenêtre.
    if HIDDEN.with(Cell::get) {
        log::info!("zone de notification indisponible : arrêt de l'interface cachée");
        if let Err(e) = slint::quit_event_loop() {
            log::warn!("arrêt : {e}");
        }
        return;
    }
    // Icône disparue pendant que la fenêtre est cachée : on la remontre.
    show(window);
}

/// Action demandée depuis l'icône ou par une seconde instance.
pub fn on_window_event(window: &ui::AppWindow, event: TrayEvent) {
    match event {
        TrayEvent::Toggle if window.window().is_visible() => {
            if let Err(e) = window.hide() {
                log::warn!("fenêtre : {e}");
            }
        }
        TrayEvent::Toggle | TrayEvent::Show => show(window),
        TrayEvent::Quit => {
            if let Err(e) = slint::quit_event_loop() {
                log::warn!("arrêt : {e}");
            }
        }
    }
}

fn show(window: &ui::AppWindow) {
    HIDDEN.with(|h| h.set(false));
    if let Err(e) = window.show() {
        log::warn!("fenêtre : {e}");
    }
    window.window().set_minimized(false);
}

/// Publie ou retire l'icône selon `close_to_tray`, avec les textes de la langue courante.
fn sync_tray(window: &ui::AppWindow) {
    let wanted = LAST.with(|l| l.borrow().as_ref().is_some_and(|c| c.close_to_tray));
    let g = window.global::<ui::Settings>();
    let labels = wanted.then(|| TrayLabels {
        show: g.get_tray_show().into(),
        quit: g.get_tray_quit().into(),
    });
    if TRAY_SENT.with(|s| s.borrow().as_ref() == Some(&labels)) {
        return;
    }
    PAGES.with(|p| {
        if let Some(pages) = p.borrow().as_ref() {
            pages.borrow().send(Command::SetTray(labels.clone()));
            TRAY_SENT.with(|s| s.replace(Some(labels)));
        }
    });
}

/// Nouvelle liste des Loadouts : le nom du Loadout de repli peut avoir changé.
pub fn on_loadouts(window: &ui::AppWindow, names: Vec<(String, String)>) {
    NAMES.with(|n| n.replace(names));
    show_fallback_name(window);
}

/// Nom du Loadout de repli (son identifiant s'il est introuvable).
fn show_fallback_name(window: &ui::AppWindow) {
    let g = window.global::<ui::Settings>();
    let id = g.get_fallback_loadout();
    let name = NAMES.with(|n| {
        n.borrow()
            .iter()
            .find(|(i, _)| *i == id.as_str())
            .map_or_else(|| id.to_string(), |(_, name)| name.clone())
    });
    g.set_fallback_name(name.into());
}

/// Préférence du bureau connue avant le premier affichage.
pub fn set_system_dark(dark: bool) {
    SYSTEM_DARK.with(|d| d.set(dark));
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
    let p = std::rc::Rc::clone(pages);
    g.on_set_accent(move |id| match parse_optional::<Color>(&id) {
        Some(c) => {
            send(&p, Setting::Accent(c));
            true
        }
        None => {
            log::warn!("couleur d'accent invalide : {id}");
            false
        }
    });
    let w = window.as_weak();
    g.on_preview_accent(move |id| match (w.upgrade(), id.parse::<Color>()) {
        (Some(window), Ok(c)) => theme::preview_accent(&window, c),
        _ => log::warn!("aperçu d'accent invalide : {id}"),
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_font_size(move |id| match parse_optional::<u32>(&id) {
        Some(px) => send(&p, Setting::FontSize(px)),
        None => log::warn!("taille de texte invalide : {id}"),
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_keyboard_layout(move |id| match parse_optional::<KeyboardLayout>(&id) {
        Some(l) => send(&p, Setting::KeyboardLayout(l)),
        None => log::warn!("layout invalide : {id}"),
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_fallback_loadout(move |id| match parse_optional::<LoadoutId>(&id) {
        Some(l) => send(&p, Setting::FallbackLoadout(l)),
        None => log::warn!("Loadout de repli invalide : {id}"),
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_notifications(move |on| send(&p, Setting::Notifications(on)));
    let p = std::rc::Rc::clone(pages);
    g.on_backup(move |title| {
        let title = title.into();
        p.borrow().send(Command::Backup { title });
    });
    let p = std::rc::Rc::clone(pages);
    g.on_restore(move |title| {
        let title = title.into();
        p.borrow().send(Command::Restore { title });
    });
    let p = std::rc::Rc::clone(pages);
    g.on_set_autostart(move |on| p.borrow().send(Command::SetAutostart(on)));
    let p = std::rc::Rc::clone(pages);
    g.on_set_close_to_tray(move |on| send(&p, Setting::CloseToTray(on)));
    PAGES.with(|p| p.replace(Some(std::rc::Rc::clone(pages))));
    sync_tray(window);
}

/// Affiche la configuration dans la page et applique thème et langue (au démarrage puis à
/// chaque modification de `config.toml`, par l'interface ou à la main).
pub fn on_config(window: &ui::AppWindow, config: &Config) {
    apply_theme(window, config);
    let g = window.global::<ui::Settings>();
    let language = config.language.clone().unwrap_or_default();
    // Changer de langue retraduit toute l'interface : seulement si elle a changé.
    if g.get_language() != language.as_str() || !g.get_ready() {
        i18n::select(config.language.as_deref());
    }
    let text = |v: Option<String>| slint::SharedString::from(v.unwrap_or_default());
    g.set_language(language.into());
    g.set_check_updates(config.checks_updates());
    g.set_polling_rate(text(config.polling_rate.map(|r| r.hz().to_string())));
    g.set_theme_base(config.theme_base().name().into());
    g.set_accent(text(config.accent().map(|c| c.to_string())));
    g.set_font_size(text(config.font_size().map(|px| px.to_string())));
    g.set_keyboard_layout(text(
        config.keyboard_layout.as_ref().map(ToString::to_string),
    ));
    g.set_fallback_loadout(text(
        config.fallback_loadout.as_ref().map(ToString::to_string),
    ));
    g.set_notifications(config.notifications);
    g.set_close_to_tray(config.close_to_tray);
    show_fallback_name(window);
    g.set_ready(true);
    LAST.with(|l| l.replace(Some(config.clone())));
    sync_tray(window);
}

/// Nouvelle préférence clair/sombre du bureau : le thème est réappliqué s'il la suit.
pub fn on_color_scheme(window: &ui::AppWindow, dark: bool) {
    if SYSTEM_DARK.with(|d| d.replace(dark)) == dark {
        return;
    }
    LAST.with(|l| {
        if let Some(config) = l.borrow().as_ref() {
            apply_theme(window, config);
        }
    });
}

/// Thème de la configuration, `base = "system"` résolu avec la préférence du bureau.
fn apply_theme(window: &ui::AppWindow, config: &Config) {
    let (t, warnings) = Theme::from_table(&config.theme, SYSTEM_DARK.with(Cell::get));
    for w in &warnings {
        log::warn!("{w}");
    }
    theme::apply(window, &t);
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
        Setting::FontSize(Some(18)).apply(&mut c);
        Setting::Notifications(true).apply(&mut c);
        assert_eq!(c.check_updates, Some(false));
        assert_eq!(c.polling_rate, Some(PollingRate::Hz500));
        assert_eq!(c.theme_base(), ThemeBase::Light);
        assert_eq!(c.font_size(), Some(18));
        assert!(c.notifications && !c.close_to_tray);
        assert_eq!(c.language.as_deref(), Some("en"));
        Setting::Language(None).apply(&mut c);
        assert_eq!(c.language, None);
    }

    #[test]
    fn page_ids() {
        assert_eq!(parse_polling(""), Some(None));
        assert_eq!(parse_polling("250"), Some(Some(PollingRate::Hz250)));
        assert_eq!(parse_polling("300"), None);
        assert_eq!(
            parse_optional::<KeyboardLayout>("fr(bepo)"),
            Some(Some(KeyboardLayout::new("fr", Some("bepo")).unwrap()))
        );
        assert_eq!(parse_optional::<Color>(""), Some(None));
        assert_eq!(parse_optional::<Color>("#zz0000"), None);
        assert_eq!(parse_optional::<LoadoutId>("Pas Valide"), None);
        assert!(Setting::PollingRate(None).concerns_daemon());
        assert!(Setting::FallbackLoadout(None).concerns_daemon());
        assert!(!Setting::CheckUpdates(true).concerns_daemon());
        assert!(!Setting::KeyboardLayout(None).concerns_daemon());
    }

    /// Les tailles proposées dans `settings.slint` doivent être acceptées par le thème.
    #[test]
    fn font_sizes_are_valid_theme_values() {
        for px in [12, 16, 18, 20] {
            let mut c = Config::default();
            c.set_font_size(Some(px));
            assert!(Theme::from_table(&c.theme, true).1.is_empty(), "{px}");
        }
    }
}

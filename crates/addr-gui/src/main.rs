//! Interface graphique ADDR (Slint).
//!
//! - `ui/` : composants Slint ; `ui/pages/registry.slint` = registre des pages.
//! - [`theme`] : `addr_core::Theme` → `global Theme` Slint.
//! - [`i18n`] : langue (réglage `language`, sinon celle du système).
//! - [`client`] : client D-Bus du démon (thread dédié), repli direct sur les fichiers,
//!   surveillance des fichiers ([`watch`]), dialogues de fichiers ([`portal`]) ;
//!   [`status`] le relie aux globals Slint. [`edit`] : modifications des Loadouts.
//! - [`pages`] : pages Loadouts et Boutons ; [`editor`] (brouillon d'un binding),
//!   [`capture`] (touche au clavier), [`keyboard`] (clavier visuel).
//! - [`settings`] : page Réglages (`config.toml`), thème et langue appliqués à chaud ;
//!   [`appearance`] : préférence clair/sombre du bureau (thème « Système »).
//! - [`update`] : recherche et installation d'une nouvelle version (GitHub).
//!
//! Le processus ne vit que le temps de la fenêtre : la fermer quitte l'application, sauf
//! avec l'option `close_to_tray` ([`tray`] : icône de la zone de notification). Une seule
//! interface à la fois ([`instance`]). Lancée par l'entrée de démarrage automatique, elle
//! reste cachée dans la zone de notification ou quitte ([`boot`]).

mod appearance;
mod autostart;
mod boot;
mod capture;
mod client;
mod dpi;
mod edit;
mod editor;
mod i18n;
mod instance;
mod keyboard;
mod lighting;
mod pages;
mod picture;
mod portal;
mod recorder;
mod search;
mod settings;
mod snapshot;
mod status;
mod theme;
mod tray;
mod update;
mod watch;

/// Code généré depuis `ui/app.slint` (hors de nos règles : il n'est pas écrit à la main).
#[allow(missing_docs, clippy::all, clippy::unwrap_used, clippy::expect_used)]
mod ui {
    slint::include_modules!();
}

use addr_core::Store;
use anyhow::Context;
use slint::ComponentHandle;

/// Identifiant d'application (Wayland `app_id`), identique au nom du fichier `.desktop`.
const APP_ID: &str = "io.github.adamrse.Addr";

fn main() -> anyhow::Result<()> {
    let started = std::time::Instant::now();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    // Configuration illisible : on démarre quand même avec les valeurs par défaut.
    let config = store.read_config().unwrap_or_else(|e| {
        log::warn!("{e}");
        Default::default()
    });

    // Ouverture de session : jamais de fenêtre, seulement l'icône si tout est réuni.
    let hidden = boot::requested();
    if hidden && !boot::allowed(config.close_to_tray) {
        log::info!("démarrage automatique de l'interface non demandé : arrêt");
        return Ok(());
    }

    // Interface déjà lancée (peut-être réduite dans la zone de notification) : on l'affiche.
    let startup = instance::probe(
        config.theme_base() == addr_core::ThemeBase::System,
        !hidden,
        std::time::Duration::from_millis(150),
    );
    if startup.shown_existing {
        log::info!("interface déjà ouverte : affichée");
        return Ok(());
    }

    let window = ui::AppWindow::new().context("création de la fenêtre")?;
    slint::set_xdg_app_id(APP_ID).context("identifiant d'application")?;

    // Thème et langue posés avant l'affichage (le client renverra la même configuration).
    // Thème « Système » : préférence du bureau lue d'abord, pour ne pas clignoter.
    if let Some(dark) = startup.system_dark {
        settings::set_system_dark(dark);
    }
    settings::on_config(&window, &config);

    status::connect(&window, store).context("démarrage du client du démon")?;
    update::connect(&window, config.checks_updates());

    // Mesure du démarrage (budget 300 ms) : `RUST_LOG=addr_gui=debug addr-gui`. Le minuteur
    // se déclenche au premier tour de la boucle d'événements, quand la fenêtre est affichée.
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        log::debug!("fenêtre prête en {} ms", started.elapsed().as_millis());
    });

    // Aide au développement (captures d'écran, essais) : `ADDR_GUI_PAGE=buttons` ouvre une
    // page, `ADDR_GUI_EDIT=side_1` l'éditeur d'un bouton, une fois l'état reçu du client.
    if let Ok(page) = std::env::var("ADDR_GUI_PAGE") {
        if page == "settings" {
            window.set_settings_open(true);
        } else {
            window.set_current_page(page.into());
        }
    }
    if let Ok(button) = std::env::var("ADDR_GUI_EDIT") {
        let weak = window.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(500), move || {
            if let Some(w) = weak.upgrade() {
                w.global::<ui::Editor>().invoke_open(button.into());
            }
        });
    }

    // Fermer la fenêtre quitte, sauf si l'icône de la zone de notification est publiée.
    window.window().on_close_requested(|| {
        if !settings::closes_to_tray() {
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::HideWindow
    });
    snapshot::schedule(&window);
    if hidden {
        settings::start_hidden();
    } else {
        window.show().context("affichage de la fenêtre")?;
    }
    slint::run_event_loop_until_quit().context("boucle d'événements")?;
    Ok(())
}

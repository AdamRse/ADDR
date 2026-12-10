//! Interface graphique ADDR (Slint).
//!
//! - `ui/` : composants Slint ; `ui/pages/registry.slint` = registre des pages.
//! - [`theme`] : `addr_core::Theme` → `global Theme` Slint.
//! - [`i18n`] : langue (réglage `language`, sinon celle du système).
//! - [`client`] : client D-Bus du démon (thread dédié), repli direct sur les fichiers ;
//!   [`status`] le relie au `global Status`.
//!
//! Le processus ne vit que le temps de la fenêtre : la fermer quitte l'application.

mod client;
mod i18n;
mod status;
mod theme;

/// Code généré depuis `ui/app.slint` (hors de nos règles : il n'est pas écrit à la main).
#[allow(missing_docs, clippy::all, clippy::unwrap_used, clippy::expect_used)]
mod ui {
    slint::include_modules!();
}

use addr_core::{Store, Theme};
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

    let window = ui::AppWindow::new().context("création de la fenêtre")?;
    slint::set_xdg_app_id(APP_ID).context("identifiant d'application")?;

    let (theme, warnings) = Theme::from_table(&config.theme);
    for w in &warnings {
        log::warn!("{w}");
    }
    theme::apply(&window, &theme);
    if let Some(language) = &config.language {
        i18n::select(language);
    }

    status::connect(&window, store).context("démarrage du client du démon")?;

    // Mesure du démarrage (budget 300 ms) : `RUST_LOG=addr_gui=debug addr-gui`. Le minuteur
    // se déclenche au premier tour de la boucle d'événements, quand la fenêtre est affichée.
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        log::debug!("fenêtre prête en {} ms", started.elapsed().as_millis());
    });

    window.run().context("boucle d'événements")?;
    Ok(())
}

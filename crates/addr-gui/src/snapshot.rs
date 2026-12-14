//! Capture d'écran de développement : `ADDR_GUI_SNAPSHOT=fichier.png` enregistre le
//! rendu de la fenêtre peu après l'ouverture, puis quitte. Sert aux vérifications
//! visuelles sans capturer le bureau (avec `ADDR_GUI_PAGE`, `ADDR_GUI_EDIT`).

use std::path::PathBuf;
use std::time::Duration;

use slint::ComponentHandle;

use crate::ui::AppWindow;

/// Délai laissé au client pour envoyer l'état et à l'éditeur pour s'ouvrir.
const DELAY: Duration = Duration::from_millis(1500);

/// Programme la capture si `ADDR_GUI_SNAPSHOT` est défini.
pub fn schedule(window: &AppWindow) {
    let Some(path) = std::env::var_os("ADDR_GUI_SNAPSHOT").map(PathBuf::from) else {
        return;
    };
    let weak = window.as_weak();
    slint::Timer::single_shot(DELAY, move || {
        if let Some(w) = weak.upgrade()
            && let Err(e) = save(&w, &path)
        {
            log::error!("capture {} : {e}", path.display());
        }
        let _ = slint::quit_event_loop();
    });
}

/// Écrit le rendu courant de la fenêtre en PNG.
fn save(window: &AppWindow, path: &std::path::Path) -> anyhow::Result<()> {
    let shot = window.window().take_snapshot()?;
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, shot.width(), shot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(shot.as_bytes())?;
    Ok(())
}

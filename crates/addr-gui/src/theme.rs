//! Pose les valeurs de `addr_core::Theme` dans le `global Theme` Slint.

use addr_core::{Color, Theme};
use slint::ComponentHandle;

use crate::ui;

/// Couleur Slint d'une couleur ADDR.
fn color(c: Color) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

/// Affiche une couleur d'accent (et son texte lisible) sans toucher au reste du thème.
pub fn preview_accent(window: &ui::AppWindow, accent: Color) {
    let g = window.global::<ui::Theme>();
    g.set_accent(color(accent));
    g.set_accent_text(color(accent.readable_text()));
}

/// Applique le thème à la fenêtre (toutes les valeurs de `Theme::KEYS`).
pub fn apply(window: &ui::AppWindow, theme: &Theme) {
    let g = window.global::<ui::Theme>();
    g.set_bg(color(theme.bg));
    g.set_surface(color(theme.surface));
    g.set_surface_alt(color(theme.surface_alt));
    g.set_border(color(theme.border));
    g.set_text(color(theme.text));
    g.set_text_muted(color(theme.text_muted));
    g.set_accent(color(theme.accent));
    g.set_accent_text(color(theme.accent_text));
    g.set_success(color(theme.success));
    g.set_warning(color(theme.warning));
    g.set_danger(color(theme.danger));
    g.set_danger_text(color(theme.danger_text));
    g.set_radius(theme.radius);
    g.set_spacing(theme.spacing);
    g.set_font_size(theme.font_size);
    // Fond plus sombre qu'un gris moyen : thème sombre, quelle que soit la palette de base.
    g.set_dark(theme.bg.luminance() < 0.18);
}

#[cfg(test)]
mod tests {
    use addr_core::theme::Theme;

    /// Chaque clé de `Theme::KEYS` doit avoir sa propriété Slint et sa ligne dans `apply`.
    #[test]
    fn every_key_is_applied_and_declared() {
        let rust = include_str!("theme.rs");
        let slint = include_str!("../ui/theme.slint");
        for (key, _) in Theme::KEYS {
            assert!(rust.contains(&format!("g.set_{key}(")), "apply : {key}");
            let prop = key.replace('_', "-");
            assert!(
                slint.contains(&format!(" {prop}: ")),
                "theme.slint : {prop}"
            );
        }
    }
}

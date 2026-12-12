//! Page RGB : état des zones d'un Loadout pour l'affichage, et lecture de la saisie.
//! Logique pure (testée) ; le lien avec Slint est dans `pages.rs`.

use addr_core::{Color, Lighting, RgbSettings, Zone};

/// Effet affiché pour une zone (identifiants partagés avec `lighting.slint`).
pub mod effect {
    /// Couleur fixe.
    pub const STATIC: &str = "static";
    /// Éteinte.
    pub const OFF: &str = "off";
    /// Indicateur DPI non réglé : couleur du palier courant.
    pub const STAGE: &str = "stage";
}

/// Couleur proposée quand on personnalise l'éclairage (blanc : neutre, visible).
pub const DEFAULT_COLOR: Color = Color::new(255, 255, 255);

/// Palette de couleurs prêtes à l'emploi.
pub const PRESETS: [Color; 12] = [
    Color::new(255, 0, 0),
    Color::new(255, 96, 0),
    Color::new(255, 192, 0),
    Color::new(255, 255, 0),
    Color::new(96, 255, 0),
    Color::new(0, 255, 0),
    Color::new(0, 255, 160),
    Color::new(0, 192, 255),
    Color::new(0, 64, 255),
    Color::new(128, 0, 255),
    Color::new(255, 0, 192),
    Color::new(255, 255, 255),
];

/// Une zone telle qu'affichée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneView {
    /// Zone.
    pub zone: Zone,
    /// Effet (voir [`effect`]).
    pub effect: &'static str,
    /// Couleur (celle de la dernière couleur fixe, blanc par défaut).
    pub color: Color,
}

/// Zones d'un Loadout, dans l'ordre d'affichage. Section vide : `None` (éclairage de la
/// souris). Une zone absente est éteinte, sauf l'indicateur DPI (couleur du palier).
pub fn zones(rgb: Option<&RgbSettings>) -> Option<Vec<ZoneView>> {
    let rgb = rgb.filter(|r| !r.is_empty())?;
    Some(
        Zone::ALL
            .into_iter()
            .map(|zone| {
                let (effect, color) = match rgb.zones.get(&zone) {
                    Some(Lighting::Static { color }) => (effect::STATIC, *color),
                    Some(_) => (effect::OFF, DEFAULT_COLOR),
                    None if zone == Zone::Dpi => (effect::STAGE, DEFAULT_COLOR),
                    None => (effect::OFF, DEFAULT_COLOR),
                };
                ZoneView {
                    zone,
                    effect,
                    color,
                }
            })
            .collect(),
    )
}

/// Effet choisi dans l'interface → réglage de la zone (`Ok(None)` : zone non réglée).
/// `hex` n'est lu que pour une couleur fixe.
pub fn lighting_of(effect: &str, hex: &str) -> Result<Option<Lighting>, String> {
    match effect {
        effect::STATIC => hex
            .trim()
            .parse::<Color>()
            .map(|color| Some(Lighting::Static { color }))
            .map_err(|e| e.to_string()),
        effect::OFF => Ok(Some(Lighting::Off)),
        effect::STAGE => Ok(None),
        other => Err(format!("effet inconnu « {other} »")),
    }
}

/// Zones mises en couleur fixe quand on personnalise l'éclairage : toutes sauf
/// l'indicateur DPI, qui continue de suivre le palier.
pub fn custom_zones() -> Vec<Zone> {
    Zone::ALL.into_iter().filter(|z| *z != Zone::Dpi).collect()
}

/// Zones réglées par « Appliquer à toutes les zones » : les 5, indicateur DPI compris.
pub fn all_zones() -> Vec<Zone> {
    Zone::ALL.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_follow_the_file_rules() {
        assert!(zones(None).is_none());
        assert!(zones(Some(&RgbSettings::default())).is_none());
        let red = Color::new(255, 0, 0);
        let rgb = RgbSettings {
            zones: [(Zone::Logo, Lighting::Static { color: red })]
                .into_iter()
                .collect(),
        };
        let v = zones(Some(&rgb)).unwrap();
        assert_eq!(v.len(), Zone::ALL.len());
        let of = |z| v.iter().find(|x| x.zone == z).unwrap();
        assert_eq!(
            (of(Zone::Logo).effect, of(Zone::Logo).color),
            ("static", red)
        );
        assert_eq!(of(Zone::Front).effect, "off");
        assert_eq!(of(Zone::Dpi).effect, "stage");
    }

    #[test]
    fn reads_the_form() {
        assert_eq!(
            lighting_of("static", " #00FF00 "),
            Ok(Some(Lighting::Static {
                color: Color::new(0, 255, 0)
            }))
        );
        assert_eq!(lighting_of("off", "garbage"), Ok(Some(Lighting::Off)));
        assert_eq!(lighting_of("stage", ""), Ok(None));
        assert!(lighting_of("static", "#00ff").is_err());
        assert!(lighting_of("blink", "").is_err());
        assert!(!custom_zones().contains(&Zone::Dpi));
        assert!(all_zones().contains(&Zone::Dpi));
        assert_eq!(all_zones().len(), Zone::ALL.len());
    }
}

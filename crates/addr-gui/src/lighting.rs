//! Page RGB : état des zones d'un Loadout pour l'affichage, et lecture de la saisie.
//! Toujours des couleurs fixes ; un Loadout sans couleurs affiche celles de la souris.
//! Logique pure (testée) ; le lien avec Slint est dans `pages/lighting.rs`.

use addr_core::{Brightness, Color, Lighting, RgbSettings, Zone};

/// Effet affiché pour une zone (identifiants partagés avec `lighting.slint`).
pub mod effect {
    /// Couleur fixe.
    pub const STATIC: &str = "static";
    /// Éteinte.
    pub const OFF: &str = "off";
    /// Indicateur DPI non réglé : couleur du palier courant.
    pub const STAGE: &str = "stage";
}

/// Couleur affichée pour une zone éteinte (reprise si on la remet en couleur fixe).
const OFF_COLOR: Color = addr_core::rgb::DEFAULT_COLOR;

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
    /// Couleur (celle de la dernière couleur fixe, blanc par défaut), à pleine intensité.
    pub color: Color,
    /// Intensité en pour cent (100 hors couleur fixe).
    pub brightness: u8,
}

/// Zones affichées pour un éclairage (déjà résolu : celui du Loadout ou de la souris),
/// dans l'ordre d'affichage. Une zone absente est éteinte, sauf l'indicateur DPI (palier).
pub fn zones(rgb: &RgbSettings) -> Vec<ZoneView> {
    Zone::ALL
        .into_iter()
        .map(|zone| {
            let full = Brightness::FULL;
            let (effect, color, brightness) = match rgb.zones.get(&zone) {
                Some(Lighting::Static { color, brightness }) => {
                    (effect::STATIC, *color, *brightness)
                }
                Some(_) => (effect::OFF, OFF_COLOR, full),
                None if zone == Zone::Dpi => (effect::STAGE, OFF_COLOR, full),
                None => (effect::OFF, OFF_COLOR, full),
            };
            ZoneView {
                zone,
                effect,
                color,
                brightness: brightness.percent(),
            }
        })
        .collect()
}

/// Intensité générale affichée : celle des zones en couleur fixe si elles l'ont toutes en
/// commun, sinon `None` (réglages différents, ou aucune couleur fixe).
pub fn common_brightness(views: &[ZoneView]) -> Option<u8> {
    let mut fixed = views
        .iter()
        .filter(|v| v.effect == effect::STATIC)
        .map(|v| v.brightness);
    let first = fixed.next()?;
    fixed.all(|b| b == first).then_some(first)
}

/// Intensité saisie (curseur) ; `None` hors de 0 à 100.
pub fn brightness_of(percent: i32) -> Option<Brightness> {
    u8::try_from(percent).ok().and_then(Brightness::new)
}

/// Modifications qui recopient dans un Loadout les couleurs de la souris (l'indicateur DPI,
/// absent de la mémoire de la souris, garde son réglage).
pub fn import_changes(mouse: &RgbSettings) -> Vec<(Zone, Option<Lighting>)> {
    mouse.zones.iter().map(|(z, l)| (*z, Some(*l))).collect()
}

/// Effet choisi dans l'interface → réglage de la zone (`Ok(None)` : zone non réglée).
/// `hex` n'est lu que pour une couleur fixe.
pub fn lighting_of(effect: &str, hex: &str) -> Result<Option<Lighting>, String> {
    match effect {
        effect::STATIC => hex
            .trim()
            .parse::<Color>()
            .map(|color| Some(Lighting::fixed(color)))
            .map_err(|e| e.to_string()),
        effect::OFF => Ok(Some(Lighting::Off)),
        effect::STAGE => Ok(None),
        other => Err(format!("effet inconnu « {other} »")),
    }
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
        let red = Color::new(255, 0, 0);
        let rgb = RgbSettings::fixed([(Zone::Logo, red)]);
        let v = zones(&rgb);
        assert_eq!(v.len(), Zone::ALL.len());
        let of = |z| v.iter().find(|x| x.zone == z).unwrap();
        assert_eq!(
            (of(Zone::Logo).effect, of(Zone::Logo).color),
            ("static", red)
        );
        assert_eq!(of(Zone::Front).effect, "off");
        assert_eq!(of(Zone::Dpi).effect, "stage");
        let changes = import_changes(&rgb);
        assert_eq!(changes, [(Zone::Logo, Some(Lighting::fixed(red)))]);
        assert_eq!(of(Zone::Logo).brightness, 100);
        assert_eq!(common_brightness(&v), Some(100));
        let mut dim = rgb.clone();
        dim.zones.insert(Zone::Side, Lighting::fixed(red));
        dim.set_brightness(&[Zone::Side], Brightness::new(30).unwrap());
        assert_eq!(common_brightness(&zones(&dim)), None);
        dim.set_brightness(&Zone::ALL, Brightness::new(30).unwrap());
        assert_eq!(common_brightness(&zones(&dim)), Some(30));
        assert_eq!(common_brightness(&zones(&RgbSettings::default())), None);
        assert_eq!(brightness_of(40), Brightness::new(40));
        assert_eq!(brightness_of(-1), None);
        assert_eq!(brightness_of(101), None);
    }

    #[test]
    fn reads_the_form() {
        assert_eq!(
            lighting_of("static", " #00FF00 "),
            Ok(Some(Lighting::fixed(Color::new(0, 255, 0))))
        );
        assert_eq!(lighting_of("off", "garbage"), Ok(Some(Lighting::Off)));
        assert_eq!(lighting_of("stage", ""), Ok(None));
        assert!(lighting_of("static", "#00ff").is_err());
        assert!(lighting_of("blink", "").is_err());
        assert!(all_zones().contains(&Zone::Dpi));
        assert_eq!(all_zones().len(), Zone::ALL.len());
    }
}

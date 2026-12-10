//! Clavier visuel : disposition physique ISO 105 touches (bloc principal, flèches, pavé
//! numérique) avec le libellé de chaque position dans le layout actif. Cliquer une touche
//! choisit sa **position** (D6), comme la capture au clavier.

use addr_core::KeyCode;
use addr_input::layout::Keymap;

/// Une touche dessinée. Coordonnées et tailles en « unités de touche » (1 = touche normale).
#[derive(Debug, Clone, PartialEq)]
pub struct Cap {
    /// Position physique.
    pub key: KeyCode,
    /// Libellé dans le layout actif.
    pub label: String,
    /// Abscisse du coin haut-gauche.
    pub x: f32,
    /// Ordonnée du coin haut-gauche.
    pub y: f32,
    /// Largeur.
    pub w: f32,
    /// Hauteur.
    pub h: f32,
}

/// Largeur totale du clavier, en unités.
pub const WIDTH: f32 = 22.5;
/// Hauteur totale, en unités.
pub const HEIGHT: f32 = 6.5;

/// (keycode evdev, x, y, largeur, hauteur). Rangées : F (y = 0), puis y = 1,5 à 5,5.
#[rustfmt::skip]
const GEOMETRY: &[(u16, f32, f32, f32, f32)] = &[
    // Rangée des fonctions.
    (1, 0.0, 0.0, 1.0, 1.0),
    (59, 2.0, 0.0, 1.0, 1.0), (60, 3.0, 0.0, 1.0, 1.0), (61, 4.0, 0.0, 1.0, 1.0), (62, 5.0, 0.0, 1.0, 1.0),
    (63, 6.5, 0.0, 1.0, 1.0), (64, 7.5, 0.0, 1.0, 1.0), (65, 8.5, 0.0, 1.0, 1.0), (66, 9.5, 0.0, 1.0, 1.0),
    (67, 11.0, 0.0, 1.0, 1.0), (68, 12.0, 0.0, 1.0, 1.0), (87, 13.0, 0.0, 1.0, 1.0), (88, 14.0, 0.0, 1.0, 1.0),
    (99, 15.25, 0.0, 1.0, 1.0), (70, 16.25, 0.0, 1.0, 1.0), (119, 17.25, 0.0, 1.0, 1.0),
    // Rangée des chiffres.
    (41, 0.0, 1.5, 1.0, 1.0),
    (2, 1.0, 1.5, 1.0, 1.0), (3, 2.0, 1.5, 1.0, 1.0), (4, 3.0, 1.5, 1.0, 1.0), (5, 4.0, 1.5, 1.0, 1.0),
    (6, 5.0, 1.5, 1.0, 1.0), (7, 6.0, 1.5, 1.0, 1.0), (8, 7.0, 1.5, 1.0, 1.0), (9, 8.0, 1.5, 1.0, 1.0),
    (10, 9.0, 1.5, 1.0, 1.0), (11, 10.0, 1.5, 1.0, 1.0), (12, 11.0, 1.5, 1.0, 1.0), (13, 12.0, 1.5, 1.0, 1.0),
    (14, 13.0, 1.5, 2.0, 1.0),
    (110, 15.25, 1.5, 1.0, 1.0), (102, 16.25, 1.5, 1.0, 1.0), (104, 17.25, 1.5, 1.0, 1.0),
    (69, 18.5, 1.5, 1.0, 1.0), (98, 19.5, 1.5, 1.0, 1.0), (55, 20.5, 1.5, 1.0, 1.0), (74, 21.5, 1.5, 1.0, 1.0),
    // Rangée Q (AZERTY : A).
    (15, 0.0, 2.5, 1.5, 1.0),
    (16, 1.5, 2.5, 1.0, 1.0), (17, 2.5, 2.5, 1.0, 1.0), (18, 3.5, 2.5, 1.0, 1.0), (19, 4.5, 2.5, 1.0, 1.0),
    (20, 5.5, 2.5, 1.0, 1.0), (21, 6.5, 2.5, 1.0, 1.0), (22, 7.5, 2.5, 1.0, 1.0), (23, 8.5, 2.5, 1.0, 1.0),
    (24, 9.5, 2.5, 1.0, 1.0), (25, 10.5, 2.5, 1.0, 1.0), (26, 11.5, 2.5, 1.0, 1.0), (27, 12.5, 2.5, 1.0, 1.0),
    (28, 13.75, 2.5, 1.25, 2.0),
    (111, 15.25, 2.5, 1.0, 1.0), (107, 16.25, 2.5, 1.0, 1.0), (109, 17.25, 2.5, 1.0, 1.0),
    (71, 18.5, 2.5, 1.0, 1.0), (72, 19.5, 2.5, 1.0, 1.0), (73, 20.5, 2.5, 1.0, 1.0), (78, 21.5, 2.5, 1.0, 2.0),
    // Rangée A (AZERTY : Q).
    (58, 0.0, 3.5, 1.75, 1.0),
    (30, 1.75, 3.5, 1.0, 1.0), (31, 2.75, 3.5, 1.0, 1.0), (32, 3.75, 3.5, 1.0, 1.0), (33, 4.75, 3.5, 1.0, 1.0),
    (34, 5.75, 3.5, 1.0, 1.0), (35, 6.75, 3.5, 1.0, 1.0), (36, 7.75, 3.5, 1.0, 1.0), (37, 8.75, 3.5, 1.0, 1.0),
    (38, 9.75, 3.5, 1.0, 1.0), (39, 10.75, 3.5, 1.0, 1.0), (40, 11.75, 3.5, 1.0, 1.0), (43, 12.75, 3.5, 1.0, 1.0),
    (75, 18.5, 3.5, 1.0, 1.0), (76, 19.5, 3.5, 1.0, 1.0), (77, 20.5, 3.5, 1.0, 1.0),
    // Rangée Z (AZERTY : W).
    (42, 0.0, 4.5, 1.25, 1.0), (86, 1.25, 4.5, 1.0, 1.0),
    (44, 2.25, 4.5, 1.0, 1.0), (45, 3.25, 4.5, 1.0, 1.0), (46, 4.25, 4.5, 1.0, 1.0), (47, 5.25, 4.5, 1.0, 1.0),
    (48, 6.25, 4.5, 1.0, 1.0), (49, 7.25, 4.5, 1.0, 1.0), (50, 8.25, 4.5, 1.0, 1.0), (51, 9.25, 4.5, 1.0, 1.0),
    (52, 10.25, 4.5, 1.0, 1.0), (53, 11.25, 4.5, 1.0, 1.0), (54, 12.25, 4.5, 2.75, 1.0),
    (103, 16.25, 4.5, 1.0, 1.0),
    (79, 18.5, 4.5, 1.0, 1.0), (80, 19.5, 4.5, 1.0, 1.0), (81, 20.5, 4.5, 1.0, 1.0), (96, 21.5, 4.5, 1.0, 2.0),
    // Rangée de l'espace.
    (29, 0.0, 5.5, 1.25, 1.0), (125, 1.25, 5.5, 1.25, 1.0), (56, 2.5, 5.5, 1.25, 1.0),
    (57, 3.75, 5.5, 6.25, 1.0),
    (100, 10.0, 5.5, 1.25, 1.0), (126, 11.25, 5.5, 1.25, 1.0), (127, 12.5, 5.5, 1.25, 1.0), (97, 13.75, 5.5, 1.25, 1.0),
    (105, 15.25, 5.5, 1.0, 1.0), (108, 16.25, 5.5, 1.0, 1.0), (106, 17.25, 5.5, 1.0, 1.0),
    (82, 18.5, 5.5, 2.0, 1.0), (83, 20.5, 5.5, 1.0, 1.0),
];

/// Libellés courts des touches sans caractère (les libellés du layout sont trop longs
/// pour une touche dessinée : « Retour arrière »).
const SHORT: &[(&str, &str)] = &[
    ("KEY_ESC", "Esc"),
    ("KEY_BACKSPACE", "⌫"),
    ("KEY_TAB", "⇥"),
    ("KEY_ENTER", "↵"),
    ("KEY_KPENTER", "↵"),
    ("KEY_CAPSLOCK", "⇪"),
    ("KEY_LEFTSHIFT", "⇧"),
    ("KEY_RIGHTSHIFT", "⇧"),
    ("KEY_LEFTCTRL", "Ctrl"),
    ("KEY_RIGHTCTRL", "Ctrl"),
    ("KEY_LEFTMETA", "Super"),
    ("KEY_RIGHTMETA", "Super"),
    ("KEY_LEFTALT", "Alt"),
    ("KEY_RIGHTALT", "AltGr"),
    ("KEY_COMPOSE", "Menu"),
    ("KEY_SPACE", ""),
    ("KEY_SYSRQ", "PrtSc"),
    ("KEY_SCROLLLOCK", "ScrLk"),
    ("KEY_PAUSE", "Pause"),
    ("KEY_INSERT", "Ins"),
    ("KEY_DELETE", "Del"),
    ("KEY_HOME", "⇱"),
    ("KEY_END", "⇲"),
    ("KEY_PAGEUP", "PgUp"),
    ("KEY_PAGEDOWN", "PgDn"),
    ("KEY_NUMLOCK", "Num"),
];

/// Touches du clavier visuel, libellées selon `keymap`.
pub fn caps(keymap: &Keymap) -> Vec<Cap> {
    GEOMETRY
        .iter()
        .filter_map(|&(code, x, y, w, h)| {
            let key = KeyCode::from_code(code)?;
            Some(Cap {
                key,
                label: cap_label(keymap, key),
                x,
                y,
                w,
                h,
            })
        })
        .collect()
}

/// Libellé d'une touche dessinée.
fn cap_label(keymap: &Keymap, key: KeyCode) -> String {
    if let Some((_, short)) = SHORT.iter().find(|(n, _)| *n == key.name()) {
        return (*short).to_owned();
    }
    let label = keymap.label(key);
    // Le pavé numérique se reconnaît à sa place : « Pavé 7 » → « 7 ».
    match label.strip_prefix("Pavé ") {
        Some(rest) => rest.to_owned(),
        None => label,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use addr_core::KeyboardLayout;

    use super::*;

    fn keymap(layout: &str) -> Keymap {
        let layout: KeyboardLayout = layout.parse().unwrap();
        Keymap::compile_with_locale(&layout, "en_US.UTF-8").unwrap()
    }

    fn label_of(caps: &[Cap], name: &str) -> String {
        let key: KeyCode = name.parse().unwrap();
        caps.iter().find(|c| c.key == key).unwrap().label.clone()
    }

    #[test]
    fn geometry_is_consistent() {
        let fr = caps(&keymap("fr"));
        assert_eq!(fr.len(), GEOMETRY.len(), "keycode inconnu dans GEOMETRY");
        let unique: HashSet<_> = fr.iter().map(|c| c.key).collect();
        assert_eq!(unique.len(), fr.len(), "touche en double");
        for c in &fr {
            assert!(c.x + c.w <= WIDTH && c.y + c.h <= HEIGHT, "{c:?} déborde");
        }
        // Aucune touche n'en chevauche une autre.
        for (i, a) in fr.iter().enumerate() {
            for b in &fr[i + 1..] {
                let apart =
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} chevauche {b:?}");
            }
        }
    }

    #[test]
    fn labels_follow_the_layout() {
        let fr = caps(&keymap("fr"));
        let us = caps(&keymap("us"));
        let de = caps(&keymap("de"));
        assert_eq!(label_of(&fr, "KEY_Q"), "A");
        assert_eq!(label_of(&us, "KEY_Q"), "Q");
        assert_eq!(label_of(&de, "KEY_Y"), "Z");
        assert_eq!(label_of(&fr, "KEY_KP7"), "7");
        assert_eq!(label_of(&fr, "KEY_ENTER"), "↵");
    }
}

//! Libellés lisibles des touches (affichage CLI et GUI).

use addr_core::KeyCode;
use xkbcommon::xkb;

/// Noms français des touches sans caractère, par nom de keysym.
const SPECIAL: &[(&str, &str)] = &[
    ("Return", "Entrée"),
    ("KP_Enter", "Pavé Entrée"),
    ("space", "Espace"),
    ("Tab", "Tab"),
    ("ISO_Left_Tab", "Tab"),
    ("Escape", "Échap"),
    ("BackSpace", "Retour arrière"),
    ("Delete", "Suppr"),
    ("Insert", "Inser"),
    ("Home", "Début"),
    ("End", "Fin"),
    ("Prior", "Page préc."),
    ("Next", "Page suiv."),
    ("Left", "←"),
    ("Right", "→"),
    ("Up", "↑"),
    ("Down", "↓"),
    ("Shift_L", "Maj gauche"),
    ("Shift_R", "Maj droite"),
    ("Control_L", "Ctrl gauche"),
    ("Control_R", "Ctrl droit"),
    ("Alt_L", "Alt"),
    ("Alt_R", "Alt droit"),
    ("ISO_Level3_Shift", "AltGr"),
    ("Super_L", "Super gauche"),
    ("Super_R", "Super droit"),
    ("Caps_Lock", "Verr. Maj"),
    ("Num_Lock", "Verr. Num"),
    ("Scroll_Lock", "Arrêt défil"),
    ("Print", "Impr. écran"),
    ("Pause", "Pause"),
    ("Menu", "Menu"),
];

/// Caractère visible des touches mortes courantes (« morte + espace » donne parfois `'`).
const DEAD: &[(&str, char)] = &[
    ("dead_grave", '`'),
    ("dead_acute", '´'),
    ("dead_circumflex", '^'),
    ("dead_tilde", '~'),
    ("dead_diaeresis", '¨'),
    ("dead_cedilla", '¸'),
    ("dead_abovering", '°'),
    ("dead_macron", '¯'),
    ("dead_caron", 'ˇ'),
    ("dead_breve", '˘'),
    ("dead_ogonek", '˛'),
    ("dead_doubleacute", '˝'),
    ("dead_abovedot", '˙'),
];

/// `true` pour une touche morte (`dead_circumflex`…).
pub(super) fn is_dead(sym: xkb::Keysym) -> bool {
    xkb::keysym_get_name(sym).starts_with("dead_")
}

/// Nom evdev sans `KEY_` (`F5`, `MACRO1`) : touche sans caractère ou absente du layout.
pub(super) fn fallback(key: KeyCode) -> String {
    let name = key.name();
    name.strip_prefix("KEY_").unwrap_or(name).to_owned()
}

/// Libellé d'une touche à partir de son keysym de base (niveau sans modificateur).
/// `level_chars` : caractères de tous ses niveaux (pavé numérique) ; `dead_char` : caractère visible
/// d'une touche morte. `None` si la touche n'a aucun symbole dans ce layout.
pub(super) fn label(
    key: KeyCode,
    base: Option<xkb::Keysym>,
    level_chars: &[char],
    dead_char: impl Fn(xkb::Keysym) -> Option<char>,
) -> Option<String> {
    let sym = base.filter(|s| s.raw() != xkb::keysyms::KEY_NoSymbol)?;
    let name = xkb::keysym_get_name(sym);
    if let Some((_, l)) = SPECIAL.iter().find(|(n, _)| *n == name) {
        return Some((*l).to_owned());
    }
    if key.name().starts_with("KEY_KP") {
        if let Some(c) = level_chars.iter().find(|c| !c.is_control()) {
            return Some(format!("Pavé {c}"));
        }
    }
    if is_dead(sym) {
        let known = DEAD.iter().find(|(n, _)| *n == name).map(|(_, c)| *c);
        return Some(match known.or_else(|| dead_char(sym)) {
            Some(c) => c.to_string(),
            None => name.trim_start_matches("dead_").to_owned(),
        });
    }
    let text = xkb::keysym_to_utf8(sym);
    let mut chars = text.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if !c.is_control() {
            return Some(display_upper(c));
        }
    }
    // Touche de fonction ou multimédia : le nom evdev (`VOLUMEUP`) est plus clair que le
    // nom XKB (`XF86AudioRaiseVolume`).
    Some(fallback(key))
}

/// Majuscule si elle tient en un caractère (« a » → « A », mais « ß » reste « ß »).
fn display_upper(c: char) -> String {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u.to_string(),
        _ => c.to_string(),
    }
}

//! Capture d'une touche au clavier (« appuyez sur la touche ») dans la fenêtre de l'interface.
//!
//! Slint ne fournit que le **texte** d'une touche (caractère, ou code réservé pour F1, flèches,
//! modificateurs…), pas sa position physique. On retrouve la position (keycode evdev, D6)
//! grâce au layout actif : « a » → `KEY_Q` en AZERTY. Limites : les touches mortes (`^`) et le
//! pavé numérique (confondu avec la rangée des chiffres) se choisissent au clavier visuel.
//!
//! Un modificateur seul (Shift, Ctrl…) est capturé à son **relâchement** si aucune autre
//! touche n'a été frappée entre-temps : Ctrl+A donne `Ctrl+KEY_A`, pas `Ctrl`.

use addr_core::{KeyCode, Modifier};
use addr_input::layout::{Chord, Keymap};

/// Touches spéciales : code Slint (`slint::platform::Key`) → nom evdev.
const SPECIAL: &[(char, &str)] = &[
    ('\u{0008}', "KEY_BACKSPACE"),
    ('\u{0009}', "KEY_TAB"),
    ('\u{000a}', "KEY_ENTER"),
    ('\u{001b}', "KEY_ESC"),
    ('\u{007f}', "KEY_DELETE"),
    ('\u{0010}', "KEY_LEFTSHIFT"),
    ('\u{0011}', "KEY_LEFTCTRL"),
    ('\u{0012}', "KEY_LEFTALT"),
    ('\u{0013}', "KEY_RIGHTALT"),
    ('\u{0014}', "KEY_CAPSLOCK"),
    ('\u{0015}', "KEY_RIGHTSHIFT"),
    ('\u{0016}', "KEY_RIGHTCTRL"),
    ('\u{0017}', "KEY_LEFTMETA"),
    ('\u{0018}', "KEY_RIGHTMETA"),
    ('\u{0020}', "KEY_SPACE"),
    ('\u{F700}', "KEY_UP"),
    ('\u{F701}', "KEY_DOWN"),
    ('\u{F702}', "KEY_LEFT"),
    ('\u{F703}', "KEY_RIGHT"),
    ('\u{F704}', "KEY_F1"),
    ('\u{F705}', "KEY_F2"),
    ('\u{F706}', "KEY_F3"),
    ('\u{F707}', "KEY_F4"),
    ('\u{F708}', "KEY_F5"),
    ('\u{F709}', "KEY_F6"),
    ('\u{F70A}', "KEY_F7"),
    ('\u{F70B}', "KEY_F8"),
    ('\u{F70C}', "KEY_F9"),
    ('\u{F70D}', "KEY_F10"),
    ('\u{F70E}', "KEY_F11"),
    ('\u{F70F}', "KEY_F12"),
    ('\u{F710}', "KEY_F13"),
    ('\u{F711}', "KEY_F14"),
    ('\u{F712}', "KEY_F15"),
    ('\u{F713}', "KEY_F16"),
    ('\u{F714}', "KEY_F17"),
    ('\u{F715}', "KEY_F18"),
    ('\u{F716}', "KEY_F19"),
    ('\u{F717}', "KEY_F20"),
    ('\u{F718}', "KEY_F21"),
    ('\u{F719}', "KEY_F22"),
    ('\u{F71A}', "KEY_F23"),
    ('\u{F71B}', "KEY_F24"),
    ('\u{F727}', "KEY_INSERT"),
    ('\u{F729}', "KEY_HOME"),
    ('\u{F72B}', "KEY_END"),
    ('\u{F72C}', "KEY_PAGEUP"),
    ('\u{F72D}', "KEY_PAGEDOWN"),
    ('\u{F72F}', "KEY_SCROLLLOCK"),
    ('\u{F730}', "KEY_PAUSE"),
    ('\u{F731}', "KEY_SYSRQ"),
    ('\u{F734}', "KEY_STOP"),
    ('\u{F735}', "KEY_COMPOSE"),
];

/// Événement clavier reçu de Slint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyInput<'a> {
    /// Texte de la touche (`event.text`).
    pub text: &'a str,
    /// Ctrl enfoncé.
    pub ctrl: bool,
    /// Shift enfoncé.
    pub shift: bool,
    /// Alt enfoncé.
    pub alt: bool,
    /// Super (Meta) enfoncé.
    pub meta: bool,
    /// Appui (vrai) ou relâchement (faux).
    pub pressed: bool,
}

/// Machine à états de la capture.
#[derive(Debug, Default)]
pub struct KeyCapture {
    /// Modificateur enfoncé seul, capturé s'il est relâché sans autre touche.
    pending: Option<KeyCode>,
}

impl KeyCapture {
    /// Traite un événement ; renvoie la touche capturée, le cas échéant.
    pub fn on_event(&mut self, input: KeyInput<'_>, keymap: &Keymap) -> Option<Chord> {
        let mut chars = input.text.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            return None;
        };
        let special = special_key(ch);
        if let Some(key) = special.filter(|k| modifier_of(*k).is_some()) {
            if input.pressed {
                self.pending = Some(key);
                return None;
            }
            return (self.pending.take() == Some(key)).then(|| Chord {
                key,
                modifiers: Vec::new(),
            });
        }
        if !input.pressed {
            return None;
        }
        self.pending = None;
        let base = match special {
            Some(key) => Chord {
                key,
                modifiers: Vec::new(),
            },
            // Première touche directe du caractère (pas de touche morte).
            None => match keymap.chords_for(ch) {
                Some([chord]) => chord.clone(),
                _ => return None,
            },
        };
        Some(with_held_modifiers(base, input))
    }
}

/// Position physique (keycode evdev) d'une touche Slint, sans ses modificateurs : touche
/// spéciale ou première touche directe du caractère selon le layout (`None` : touche morte…).
pub fn key_of(text: &str, keymap: &Keymap) -> Option<KeyCode> {
    let mut chars = text.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return None;
    };
    special_key(ch).or_else(|| match keymap.chords_for(ch) {
        Some([chord]) => Some(chord.key),
        _ => None,
    })
}

/// Ajoute les modificateurs tenus à ceux qu'exige le caractère (Shift pour « A »…).
fn with_held_modifiers(mut chord: Chord, input: KeyInput<'_>) -> Chord {
    let altgr = chord.modifiers.contains(&Modifier::AltGr);
    let held = [
        (input.ctrl, Modifier::Ctrl),
        (input.shift, Modifier::Shift),
        // AltGr est parfois signalé comme Alt : ne pas ajouter Alt à un caractère AltGr.
        (input.alt && !altgr, Modifier::Alt),
        (input.meta, Modifier::Super),
    ];
    for (on, m) in held {
        if on && !chord.modifiers.contains(&m) {
            chord.modifiers.push(m);
        }
    }
    // Un modificateur ne se maintient pas sur lui-même (Shift seul, pas Shift+Shift).
    chord.modifiers.retain(|m| m.key() != chord.key);
    chord.modifiers.sort();
    chord
}

/// Touche spéciale correspondant au code Slint.
fn special_key(ch: char) -> Option<KeyCode> {
    SPECIAL
        .iter()
        .find(|(c, _)| *c == ch)
        .and_then(|(_, name)| name.parse().ok())
}

/// Modificateur porté par cette touche (gauche ou droite).
fn modifier_of(key: KeyCode) -> Option<Modifier> {
    match key.name() {
        "KEY_LEFTCTRL" | "KEY_RIGHTCTRL" => Some(Modifier::Ctrl),
        "KEY_LEFTSHIFT" | "KEY_RIGHTSHIFT" => Some(Modifier::Shift),
        "KEY_LEFTALT" => Some(Modifier::Alt),
        "KEY_RIGHTALT" => Some(Modifier::AltGr),
        "KEY_LEFTMETA" | "KEY_RIGHTMETA" => Some(Modifier::Super),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use addr_core::KeyboardLayout;

    use super::*;

    fn keymap(layout: &str) -> Keymap {
        let layout: KeyboardLayout = layout.parse().unwrap();
        Keymap::compile_with_locale(&layout, "en_US.UTF-8").unwrap()
    }

    fn press(text: &str) -> KeyInput<'_> {
        KeyInput {
            text,
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
            pressed: true,
        }
    }

    fn release(text: &str) -> KeyInput<'_> {
        KeyInput {
            pressed: false,
            ..press(text)
        }
    }

    fn chord(key: &str, modifiers: &[Modifier]) -> Chord {
        Chord {
            key: key.parse().unwrap(),
            modifiers: modifiers.to_vec(),
        }
    }

    #[test]
    fn characters_become_positions_of_the_layout() {
        let fr = keymap("fr");
        let us = keymap("us");
        let mut c = KeyCapture::default();
        assert_eq!(c.on_event(press("a"), &fr), Some(chord("KEY_Q", &[])));
        assert_eq!(c.on_event(press("a"), &us), Some(chord("KEY_A", &[])));
        // « & » est la touche 1 non shiftée en AZERTY.
        assert_eq!(c.on_event(press("&"), &fr), Some(chord("KEY_1", &[])));
        // Majuscule : Shift vient du caractère, pas de doublon avec Shift tenu.
        let upper = KeyInput {
            shift: true,
            ..press("A")
        };
        assert_eq!(
            c.on_event(upper, &us),
            Some(chord("KEY_A", &[Modifier::Shift]))
        );
    }

    #[test]
    fn held_modifiers_are_added() {
        let us = keymap("us");
        let mut c = KeyCapture::default();
        // Ctrl enfoncé d'abord : rien tant que la combinaison n'est pas finie.
        assert_eq!(c.on_event(press("\u{0011}"), &us), None);
        let ctrl_a = KeyInput {
            ctrl: true,
            ..press("a")
        };
        assert_eq!(
            c.on_event(ctrl_a, &us),
            Some(chord("KEY_A", &[Modifier::Ctrl]))
        );
        // Relâcher Ctrl après la combinaison : pas de capture de Ctrl seul.
        assert_eq!(c.on_event(release("\u{0011}"), &us), None);
    }

    #[test]
    fn lone_modifier_is_captured_on_release() {
        let us = keymap("us");
        let mut c = KeyCapture::default();
        let shift = KeyInput {
            shift: true,
            ..press("\u{0010}")
        };
        assert_eq!(c.on_event(shift, &us), None);
        assert_eq!(
            c.on_event(release("\u{0010}"), &us),
            Some(chord("KEY_LEFTSHIFT", &[]))
        );
        // Shift droit, signalé avec Shift tenu : pas de « Shift+Shift droit ».
        let mut c = KeyCapture::default();
        c.on_event(press("\u{0015}"), &us);
        let rshift = KeyInput {
            shift: true,
            ..release("\u{0015}")
        };
        assert_eq!(c.on_event(rshift, &us), Some(chord("KEY_RIGHTSHIFT", &[])));
    }

    #[test]
    fn special_keys_and_unknown_text() {
        let us = keymap("us");
        let mut c = KeyCapture::default();
        assert_eq!(
            c.on_event(press("\u{F708}"), &us),
            Some(chord("KEY_F5", &[]))
        );
        assert_eq!(c.on_event(press(" "), &us), Some(chord("KEY_SPACE", &[])));
        assert_eq!(c.on_event(press("\n"), &us), Some(chord("KEY_ENTER", &[])));
        // Texte vide, plusieurs caractères, caractère absent du layout : ignorés.
        assert_eq!(c.on_event(press(""), &us), None);
        assert_eq!(c.on_event(press("ab"), &us), None);
        assert_eq!(c.on_event(press("é"), &us), None);
        // Relâchement d'une touche normale : rien.
        assert_eq!(c.on_event(release("a"), &us), None);
    }

    #[test]
    fn altgr_characters_do_not_get_alt() {
        let fr = keymap("fr");
        let mut c = KeyCapture::default();
        // « @ » = AltGr + touche 0 en AZERTY.
        let at = KeyInput {
            alt: true,
            ..press("@")
        };
        assert_eq!(
            c.on_event(at, &fr),
            Some(chord("KEY_0", &[Modifier::AltGr]))
        );
    }

    #[test]
    fn key_of_ignores_modifiers_needed_by_the_character() {
        let fr = keymap("fr");
        let key = |name: &str| name.parse::<KeyCode>().ok();
        assert_eq!(key_of("A", &fr), key("KEY_Q"));
        assert_eq!(key_of("a", &fr), key("KEY_Q"));
        assert_eq!(key_of("@", &fr), key("KEY_0"));
        assert_eq!(key_of("\u{0010}", &fr), key("KEY_LEFTSHIFT"));
        assert_eq!(key_of("ab", &fr), None);
    }
}

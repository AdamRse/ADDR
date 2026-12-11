//! Noms de touches des exports étrangers → nom evdev (position physique, comme ADDR).

/// ckb-next : noms de `src/daemon/keymap.c` (positions physiques, layout US).
pub const CKB_KEYS: &[(&str, &str)] = &[
    ("esc", "KEY_ESC"),
    ("f1", "KEY_F1"),
    ("f2", "KEY_F2"),
    ("f3", "KEY_F3"),
    ("f4", "KEY_F4"),
    ("f5", "KEY_F5"),
    ("f6", "KEY_F6"),
    ("f7", "KEY_F7"),
    ("f8", "KEY_F8"),
    ("f9", "KEY_F9"),
    ("f10", "KEY_F10"),
    ("f11", "KEY_F11"),
    ("grave", "KEY_GRAVE"),
    ("1", "KEY_1"),
    ("2", "KEY_2"),
    ("3", "KEY_3"),
    ("4", "KEY_4"),
    ("5", "KEY_5"),
    ("6", "KEY_6"),
    ("7", "KEY_7"),
    ("8", "KEY_8"),
    ("9", "KEY_9"),
    ("0", "KEY_0"),
    ("minus", "KEY_MINUS"),
    ("tab", "KEY_TAB"),
    ("q", "KEY_Q"),
    ("w", "KEY_W"),
    ("e", "KEY_E"),
    ("r", "KEY_R"),
    ("t", "KEY_T"),
    ("y", "KEY_Y"),
    ("u", "KEY_U"),
    ("i", "KEY_I"),
    ("o", "KEY_O"),
    ("p", "KEY_P"),
    ("lbrace", "KEY_LEFTBRACE"),
    ("caps", "KEY_CAPSLOCK"),
    ("a", "KEY_A"),
    ("s", "KEY_S"),
    ("d", "KEY_D"),
    ("f", "KEY_F"),
    ("g", "KEY_G"),
    ("h", "KEY_H"),
    ("j", "KEY_J"),
    ("k", "KEY_K"),
    ("l", "KEY_L"),
    ("colon", "KEY_SEMICOLON"),
    ("quote", "KEY_APOSTROPHE"),
    ("lshift", "KEY_LEFTSHIFT"),
    ("bslash_iso", "KEY_102ND"),
    ("z", "KEY_Z"),
    ("x", "KEY_X"),
    ("c", "KEY_C"),
    ("v", "KEY_V"),
    ("b", "KEY_B"),
    ("n", "KEY_N"),
    ("m", "KEY_M"),
    ("comma", "KEY_COMMA"),
    ("dot", "KEY_DOT"),
    ("slash", "KEY_SLASH"),
    ("lctrl", "KEY_LEFTCTRL"),
    ("lwin", "KEY_LEFTMETA"),
    ("lalt", "KEY_LEFTALT"),
    ("hanja", "KEY_HANJA"),
    ("space", "KEY_SPACE"),
    ("hangul", "KEY_HANGEUL"),
    ("katahira", "KEY_KATAKANAHIRAGANA"),
    ("ralt", "KEY_RIGHTALT"),
    ("rwin", "KEY_RIGHTMETA"),
    ("rmenu", "KEY_COMPOSE"),
    ("f12", "KEY_F12"),
    ("prtscn", "KEY_SYSRQ"),
    ("scroll", "KEY_SCROLLLOCK"),
    ("pause", "KEY_PAUSE"),
    ("ins", "KEY_INSERT"),
    ("home", "KEY_HOME"),
    ("pgup", "KEY_PAGEUP"),
    ("rbrace", "KEY_RIGHTBRACE"),
    ("bslash", "KEY_BACKSLASH"),
    ("hash", "KEY_BACKSLASH"),
    ("enter", "KEY_ENTER"),
    ("ro", "KEY_RO"),
    ("equal", "KEY_EQUAL"),
    ("yen", "KEY_YEN"),
    ("bspace", "KEY_BACKSPACE"),
    ("del", "KEY_DELETE"),
    ("end", "KEY_END"),
    ("pgdn", "KEY_PAGEDOWN"),
    ("rshift", "KEY_RIGHTSHIFT"),
    ("rctrl", "KEY_RIGHTCTRL"),
    ("up", "KEY_UP"),
    ("left", "KEY_LEFT"),
    ("down", "KEY_DOWN"),
    ("right", "KEY_RIGHT"),
    ("mute", "KEY_MUTE"),
    ("stop", "KEY_STOPCD"),
    ("prev", "KEY_PREVIOUSSONG"),
    ("play", "KEY_PLAYPAUSE"),
    ("next", "KEY_NEXTSONG"),
    ("numlock", "KEY_NUMLOCK"),
    ("numslash", "KEY_KPSLASH"),
    ("numstar", "KEY_KPASTERISK"),
    ("numminus", "KEY_KPMINUS"),
    ("numplus", "KEY_KPPLUS"),
    ("numenter", "KEY_KPENTER"),
    ("num7", "KEY_KP7"),
    ("num8", "KEY_KP8"),
    ("num9", "KEY_KP9"),
    ("num4", "KEY_KP4"),
    ("num5", "KEY_KP5"),
    ("num6", "KEY_KP6"),
    ("num1", "KEY_KP1"),
    ("num2", "KEY_KP2"),
    ("num3", "KEY_KP3"),
    ("num0", "KEY_KP0"),
    ("numdot", "KEY_KPDOT"),
    ("volup", "KEY_VOLUMEUP"),
    ("voldn", "KEY_VOLUMEDOWN"),
    ("muhenkan", "KEY_MUHENKAN"),
    ("henkan", "KEY_HENKAN"),
    ("fn", "KEY_FN"),
    ("lightup", "KEY_BRIGHTNESSUP"),
    ("lightdn", "KEY_BRIGHTNESSDOWN"),
    ("eject", "KEY_EJECTCD"),
    ("power", "KEY_POWER"),
    ("f13", "KEY_F13"),
    ("f14", "KEY_F14"),
    ("f15", "KEY_F15"),
    ("f16", "KEY_F16"),
    ("f17", "KEY_F17"),
    ("f18", "KEY_F18"),
    ("f19", "KEY_F19"),
    ("f20", "KEY_F20"),
    ("f21", "KEY_F21"),
    ("f22", "KEY_F22"),
    ("f23", "KEY_F23"),
    ("f24", "KEY_F24"),
];

/// iCue : noms `keyName` (identifiants de touches Corsair, positions physiques, layout US).
pub const ICUE_KEYS: &[(&str, &str)] = &[
    ("Escape", "KEY_ESC"),
    ("GraveAccentAndTilde", "KEY_GRAVE"),
    ("MinusAndUnderscore", "KEY_MINUS"),
    ("EqualsAndPlus", "KEY_EQUAL"),
    ("Backspace", "KEY_BACKSPACE"),
    ("Tab", "KEY_TAB"),
    ("BracketLeft", "KEY_LEFTBRACE"),
    ("BracketRight", "KEY_RIGHTBRACE"),
    ("Backslash", "KEY_BACKSLASH"),
    ("NonUsTilde", "KEY_BACKSLASH"),
    ("CapsLock", "KEY_CAPSLOCK"),
    ("SemicolonAndColon", "KEY_SEMICOLON"),
    ("ApostropheAndDoubleQuote", "KEY_APOSTROPHE"),
    ("Enter", "KEY_ENTER"),
    ("LeftShift", "KEY_LEFTSHIFT"),
    ("NonUsBackslash", "KEY_102ND"),
    ("CommaAndLessThan", "KEY_COMMA"),
    ("PeriodAndBiggerThan", "KEY_DOT"),
    ("SlashAndQuestionMark", "KEY_SLASH"),
    ("RightShift", "KEY_RIGHTSHIFT"),
    ("LeftCtrl", "KEY_LEFTCTRL"),
    ("LeftGui", "KEY_LEFTMETA"),
    ("LeftAlt", "KEY_LEFTALT"),
    ("Space", "KEY_SPACE"),
    ("RightAlt", "KEY_RIGHTALT"),
    ("RightGui", "KEY_RIGHTMETA"),
    ("Application", "KEY_COMPOSE"),
    ("RightCtrl", "KEY_RIGHTCTRL"),
    ("PrintScreen", "KEY_SYSRQ"),
    ("ScrollLock", "KEY_SCROLLLOCK"),
    ("PauseBreak", "KEY_PAUSE"),
    ("Insert", "KEY_INSERT"),
    ("Home", "KEY_HOME"),
    ("PageUp", "KEY_PAGEUP"),
    ("Delete", "KEY_DELETE"),
    ("End", "KEY_END"),
    ("PageDown", "KEY_PAGEDOWN"),
    ("UpArrow", "KEY_UP"),
    ("LeftArrow", "KEY_LEFT"),
    ("DownArrow", "KEY_DOWN"),
    ("RightArrow", "KEY_RIGHT"),
    ("NumLock", "KEY_NUMLOCK"),
    ("KeypadSlash", "KEY_KPSLASH"),
    ("KeypadAsterisk", "KEY_KPASTERISK"),
    ("KeypadMinus", "KEY_KPMINUS"),
    ("KeypadPlus", "KEY_KPPLUS"),
    ("KeypadEnter", "KEY_KPENTER"),
    ("KeypadPeriodAndDelete", "KEY_KPDOT"),
    ("Keypad0", "KEY_KP0"),
    ("Keypad1", "KEY_KP1"),
    ("Keypad2", "KEY_KP2"),
    ("Keypad3", "KEY_KP3"),
    ("Keypad4", "KEY_KP4"),
    ("Keypad5", "KEY_KP5"),
    ("Keypad6", "KEY_KP6"),
    ("Keypad7", "KEY_KP7"),
    ("Keypad8", "KEY_KP8"),
    ("Keypad9", "KEY_KP9"),
    ("Mute", "KEY_MUTE"),
    ("VolumeUp", "KEY_VOLUMEUP"),
    ("VolumeDown", "KEY_VOLUMEDOWN"),
    ("Stop", "KEY_STOPCD"),
    ("ScanPreviousTrack", "KEY_PREVIOUSSONG"),
    ("PlayPause", "KEY_PLAYPAUSE"),
    ("ScanNextTrack", "KEY_NEXTSONG"),
    ("International1", "KEY_RO"),
    ("International2", "KEY_KATAKANAHIRAGANA"),
    ("International3", "KEY_YEN"),
    ("International4", "KEY_HENKAN"),
    ("International5", "KEY_MUHENKAN"),
    ("Lang1", "KEY_HANGEUL"),
    ("Lang2", "KEY_HANJA"),
];

use crate::keycode::KeyCode;

/// Touche ckb-next (`f4`, `lctrl`, `bslash_iso`…).
pub fn ckb_key(name: &str) -> Option<KeyCode> {
    lookup(CKB_KEYS, name)
}

/// Touche iCue (`H`, `4`, `F4`, `CommaAndLessThan`…). Lettres, chiffres et F1–F24 sont implicites.
pub fn icue_key(name: &str) -> Option<KeyCode> {
    let implicit = name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric())
        || (name.len() <= 3
            && name.starts_with('F')
            && name.len() > 1
            && name[1..].chars().all(|c| c.is_ascii_digit()));
    if implicit {
        return format!("KEY_{}", name.to_ascii_uppercase()).parse().ok();
    }
    lookup(ICUE_KEYS, name)
}

fn lookup(table: &[(&str, &str)], name: &str) -> Option<KeyCode> {
    table
        .iter()
        .find(|(foreign, _)| *foreign == name)
        .and_then(|(_, evdev)| evdev.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_entry_is_a_known_evdev_key() {
        for (foreign, evdev) in CKB_KEYS.iter().chain(ICUE_KEYS) {
            assert!(evdev.parse::<KeyCode>().is_ok(), "{foreign} → {evdev}");
        }
    }

    #[test]
    fn resolves_implicit_and_listed_names() {
        assert_eq!(icue_key("H").map(KeyCode::name), Some("KEY_H"));
        assert_eq!(icue_key("4").map(KeyCode::name), Some("KEY_4"));
        assert_eq!(icue_key("F12").map(KeyCode::name), Some("KEY_F12"));
        assert_eq!(
            icue_key("CommaAndLessThan").map(KeyCode::name),
            Some("KEY_COMMA")
        );
        assert_eq!(icue_key("Nope"), None);
        assert_eq!(ckb_key("f4").map(KeyCode::name), Some("KEY_F4"));
        assert_eq!(ckb_key("hash").map(KeyCode::name), Some("KEY_BACKSLASH"));
        assert_eq!(ckb_key("F4"), None);
    }
}

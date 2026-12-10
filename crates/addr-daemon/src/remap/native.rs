//! Comportement d'origine des boutons et codes evdev émis par la souris (cf. `protocol.md`).

use addr_core::{Action, Button, KeyCode, MouseButton};

/// Boutons latéraux dans l'ordre : `side_1` émet `KEY_1` (code 2) … `side_12` émet
/// `KEY_EQUAL` (code 13).
const SIDE: [Button; 12] = [
    Button::Side1,
    Button::Side2,
    Button::Side3,
    Button::Side4,
    Button::Side5,
    Button::Side6,
    Button::Side7,
    Button::Side8,
    Button::Side9,
    Button::Side10,
    Button::Side11,
    Button::Side12,
];

/// Code evdev du premier bouton latéral (`KEY_1`).
const FIRST_SIDE_CODE: u16 = 2;

/// Bouton latéral correspondant à un code reçu sur le nœud « Keyboard ».
pub fn side_button(code: u16) -> Option<Button> {
    let i = usize::from(code.checked_sub(FIRST_SIDE_CODE)?);
    SIDE.get(i).copied()
}

/// Vrai pour les 12 boutons latéraux (ceux du nœud « Keyboard »).
pub fn is_side(button: Button) -> bool {
    SIDE.contains(&button)
}

/// Comportement d'origine d'un bouton, rejoué quand son binding est `default` (ou absent)
/// alors que ses événements sont interceptés.
pub fn native_action(button: Button) -> Action {
    if let Some(i) = SIDE.iter().position(|&b| b == button) {
        // `i` < 12 : le code existe toujours dans la table des touches.
        if let Some(key) = u16::try_from(i)
            .ok()
            .and_then(|i| KeyCode::from_code(FIRST_SIDE_CODE + i))
        {
            return Action::Key {
                key,
                modifiers: Vec::new(),
            };
        }
    }
    match button {
        Button::WheelClick => Action::MouseButton {
            button: MouseButton::Middle,
        },
        Button::WheelUp => Action::MouseButton {
            button: MouseButton::WheelUp,
        },
        Button::WheelDown => Action::MouseButton {
            button: MouseButton::WheelDown,
        },
        Button::DpiUp => Action::DpiUp,
        Button::DpiDown => Action::DpiDown,
        _ => Action::Disabled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_codes_round_trip() {
        assert_eq!(side_button(1), None);
        assert_eq!(side_button(2), Some(Button::Side1));
        assert_eq!(side_button(13), Some(Button::Side12));
        assert_eq!(side_button(14), None);
        for (i, b) in SIDE.into_iter().enumerate() {
            let Action::Key { key, .. } = native_action(b) else {
                panic!("{b}");
            };
            assert_eq!(usize::from(key.code()), i + 2);
            assert_eq!(side_button(key.code()), Some(b));
        }
        assert_eq!(
            native_action(Button::Side12),
            Action::Key {
                key: "KEY_EQUAL".parse().unwrap(),
                modifiers: vec![]
            }
        );
    }

    #[test]
    fn other_natives() {
        assert_eq!(native_action(Button::DpiUp), Action::DpiUp);
        assert_eq!(
            native_action(Button::WheelClick),
            Action::MouseButton {
                button: MouseButton::Middle
            }
        );
        assert!(!is_side(Button::WheelClick));
    }
}

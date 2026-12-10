//! Comportement d'origine des boutons et codes evdev émis par la souris (cf. `protocol.md`).

use addr_core::{Action, Button, KeyCode, MouseButton};

use super::engine::Request;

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

/// Bouton correspondant à un bit du rapport Corsair (mode logiciel), parmi ceux qu'ADDR
/// traite : clic molette, DPI±, latéraux. Les clics et précédent/suivant restent en HID.
pub fn corsair_button(bit: u8) -> Option<Button> {
    use addr_device::nxp::button_bit as b;
    match bit {
        b::MIDDLE => Some(Button::WheelClick),
        b::DPI_UP => Some(Button::DpiUp),
        b::DPI_DOWN => Some(Button::DpiDown),
        _ => SIDE.get(usize::from(bit.checked_sub(b::SIDE_1)?)).copied(),
    }
}

/// Bits du rapport Corsair traités par [`corsair_button`].
pub fn corsair_bits() -> impl Iterator<Item = (u8, Button)> {
    (0..32).filter_map(|bit| corsair_button(bit).map(|b| (bit, b)))
}

/// Vrai pour les 12 boutons latéraux (ceux du nœud « Keyboard »).
pub fn is_side(button: Button) -> bool {
    SIDE.contains(&button)
}

/// Comportement d'origine d'un bouton (hors DPI, cf. [`native_request`]), rejoué quand son
/// binding est `default` (ou absent) alors que ses événements sont interceptés.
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
        _ => Action::Disabled,
    }
}

/// Comportement d'origine des boutons DPI, rejoué par le démon en mode logiciel (le firmware
/// ne les traite plus). Observé sur la souris (firmware 3.20, profil enregistré) : le bouton
/// avant (`dpi_up`) ramène au premier palier, le bouton arrière (`dpi_down`) passe au
/// palier suivant en bouclant. Cf. `protocol.md`.
pub fn native_request(button: Button) -> Option<Request> {
    match button {
        Button::DpiUp => Some(Request::DpiFirst),
        Button::DpiDown => Some(Request::DpiCycle),
        _ => None,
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
    fn corsair_bits_map_to_buttons() {
        assert_eq!(corsair_button(0), None); // clic gauche : jamais intercepté
        assert_eq!(corsair_button(2), Some(Button::WheelClick));
        assert_eq!(corsair_button(5), Some(Button::DpiUp));
        assert_eq!(corsair_button(8), Some(Button::Side1));
        assert_eq!(corsair_button(19), Some(Button::Side12));
        assert_eq!(corsair_button(20), None);
        assert_eq!(corsair_bits().count(), 15);
    }

    #[test]
    fn other_natives() {
        assert_eq!(native_request(Button::DpiUp), Some(Request::DpiFirst));
        assert_eq!(native_request(Button::DpiDown), Some(Request::DpiCycle));
        assert_eq!(native_request(Button::Side1), None);
        assert_eq!(
            native_action(Button::WheelClick),
            Action::MouseButton {
                button: MouseButton::Middle
            }
        );
        assert!(!is_side(Button::WheelClick));
    }
}

//! Périphériques virtuels uinput : un clavier et une souris.
//!
//! Deux périphériques plutôt qu'un : libinput classe chacun sans ambiguïté (un clavier qui
//! aurait aussi des boutons souris peut être mal interprété). Ils disparaissent quand
//! [`VirtualInput`] est détruit (fermeture de `/dev/uinput`).

use std::io;

use addr_core::{KeyCode, MouseButton};
use evdev::uinput::VirtualDevice;
use evdev::{
    AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode as EvKey, RelativeAxisCode,
};

use super::InputSink;

/// Nom du clavier virtuel (visible dans `libinput list-devices`).
pub const KEYBOARD_NAME: &str = "ADDR virtual keyboard";
/// Nom de la souris virtuelle.
pub const MOUSE_NAME: &str = "ADDR virtual mouse";

/// Boutons déclarés par la souris virtuelle : `BTN_LEFT` (0x110) à `BTN_TASK` (0x117).
const MOUSE_BUTTONS: std::ops::RangeInclusive<u16> = 0x110..=0x117;

/// Clavier + souris virtuels.
pub struct VirtualInput {
    keyboard: VirtualDevice,
    mouse: VirtualDevice,
}

impl VirtualInput {
    /// Crée les deux périphériques (droits sur `/dev/uinput` requis, cf. règle udev).
    pub fn new() -> io::Result<Self> {
        let id = InputId::new(BusType::BUS_VIRTUAL, 0, 0, 1);

        let mut keys = AttributeSet::<EvKey>::new();
        for k in KeyCode::all().filter(|k| !MOUSE_BUTTONS.contains(&k.code())) {
            keys.insert(EvKey::new(k.code()));
        }
        let keyboard = VirtualDevice::builder()?
            .name(KEYBOARD_NAME)
            .input_id(id.clone())
            .with_keys(&keys)?
            .build()?;

        let mut buttons = AttributeSet::<EvKey>::new();
        for code in MOUSE_BUTTONS {
            buttons.insert(EvKey::new(code));
        }
        // REL_X/REL_Y : sans eux, libinput ne reconnaît pas le périphérique comme une souris.
        let mut axes = AttributeSet::<RelativeAxisCode>::new();
        for a in [
            RelativeAxisCode::REL_X,
            RelativeAxisCode::REL_Y,
            RelativeAxisCode::REL_WHEEL,
            RelativeAxisCode::REL_HWHEEL,
            RelativeAxisCode::REL_WHEEL_HI_RES,
            RelativeAxisCode::REL_HWHEEL_HI_RES,
        ] {
            axes.insert(a);
        }
        let mouse = VirtualDevice::builder()?
            .name(MOUSE_NAME)
            .input_id(id)
            .with_keys(&buttons)?
            .with_relative_axes(&axes)?
            .build()?;
        Ok(Self { keyboard, mouse })
    }
}

impl InputSink for VirtualInput {
    fn key(&mut self, key: KeyCode, pressed: bool) -> io::Result<()> {
        let ev = InputEvent::new(EventType::KEY.0, key.code(), i32::from(pressed));
        self.keyboard.emit(&[ev])
    }

    fn button(&mut self, button: MouseButton, pressed: bool) -> io::Result<()> {
        match mouse_output(button) {
            None => Ok(()),
            Some(MouseOutput::Button(code)) => {
                let ev = InputEvent::new(EventType::KEY.0, code, i32::from(pressed));
                self.mouse.emit(&[ev])
            }
            Some(MouseOutput::Wheel { axis, hi_res, dir }) if pressed => {
                // Un cran = 1 en basse résolution, 120 en haute résolution (même trame).
                let rel = EventType::RELATIVE.0;
                self.mouse.emit(&[
                    InputEvent::new(rel, axis.0, dir),
                    InputEvent::new(rel, hi_res.0, dir * 120),
                ])
            }
            Some(MouseOutput::Wheel { .. }) => Ok(()),
        }
    }
}

/// Ce qu'émet un [`MouseButton`] sur la souris virtuelle.
#[derive(Debug, PartialEq, Eq)]
enum MouseOutput {
    Button(u16),
    Wheel {
        axis: RelativeAxisCode,
        hi_res: RelativeAxisCode,
        dir: i32,
    },
}

fn mouse_output(button: MouseButton) -> Option<MouseOutput> {
    let vertical = |dir| MouseOutput::Wheel {
        axis: RelativeAxisCode::REL_WHEEL,
        hi_res: RelativeAxisCode::REL_WHEEL_HI_RES,
        dir,
    };
    let horizontal = |dir| MouseOutput::Wheel {
        axis: RelativeAxisCode::REL_HWHEEL,
        hi_res: RelativeAxisCode::REL_HWHEEL_HI_RES,
        dir,
    };
    Some(match button {
        MouseButton::Left => MouseOutput::Button(EvKey::BTN_LEFT.0),
        MouseButton::Right => MouseOutput::Button(EvKey::BTN_RIGHT.0),
        MouseButton::Middle => MouseOutput::Button(EvKey::BTN_MIDDLE.0),
        MouseButton::Back => MouseOutput::Button(EvKey::BTN_SIDE.0),
        MouseButton::Forward => MouseOutput::Button(EvKey::BTN_EXTRA.0),
        MouseButton::WheelUp => vertical(1),
        MouseButton::WheelDown => vertical(-1),
        MouseButton::WheelRight => horizontal(1),
        MouseButton::WheelLeft => horizontal(-1),
        // `MouseButton` est non exhaustif : un bouton futur sans sortie connue ne fait rien.
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_buttons_map_to_evdev_codes() {
        assert_eq!(
            mouse_output(MouseButton::Left),
            Some(MouseOutput::Button(0x110))
        );
        assert_eq!(
            mouse_output(MouseButton::Back),
            Some(MouseOutput::Button(0x113))
        );
        assert_eq!(
            mouse_output(MouseButton::Forward),
            Some(MouseOutput::Button(0x114))
        );
        assert!(MOUSE_BUTTONS.contains(&EvKey::BTN_EXTRA.0));
        assert_eq!(
            mouse_output(MouseButton::WheelDown),
            Some(MouseOutput::Wheel {
                axis: RelativeAxisCode::REL_WHEEL,
                hi_res: RelativeAxisCode::REL_WHEEL_HI_RES,
                dir: -1
            })
        );
    }

    /// Crée les périphériques virtuels pour de vrai (droits sur `/dev/uinput` requis).
    #[test]
    #[ignore = "crée des périphériques uinput"]
    fn creates_virtual_devices() {
        let mut v = VirtualInput::new().unwrap();
        // Shift appuyé puis relâché : sans effet visible.
        let shift = "KEY_LEFTSHIFT".parse().unwrap();
        v.key(shift, true).unwrap();
        v.key(shift, false).unwrap();
    }
}

//! Éclairage : couleurs fixes du Loadout (section `[rgb]`), en valeurs actives (D62).
//!
//! Les couleurs (`07 22`) ne s'affichent qu'en mode logiciel des boutons (`07 04 02`, posé
//! par [`RemapApplier`](crate::apply::RemapApplier) pour tout Loadout avec `[rgb]`), qui fige
//! l'effet du profil. `07 05 02` éteint les LED : jamais envoyé (D76). Seul le retour au mode
//! matériel des boutons (`07 04 01`) rend l'éclairage du profil : c'est [`RemapApplier`](crate::apply::RemapApplier) qui l'envoie quand
//! [`Rgb::needs_profile`] le demande, puis appelle [`Rgb::hardware_reset`].
//!
//! Couleurs enregistrées dans la mémoire de la souris : [`read_stored`], [`save_stored`]
//! (4 zones, pas d'indicateur DPI).

use addr_core::{Color, Lighting, RgbSettings, Zone};
use addr_device::nxp::{self, Rgb as DeviceRgb, Transport, led};

/// Couleurs affichées par ADDR, dans l'ordre de [`Zone::ALL`].
type Frame = Vec<(Zone, Color)>;

/// État de l'éclairage piloté par le démon pour une souris.
#[derive(Debug, Default)]
pub struct Rgb {
    /// Couleurs affichées par ADDR ; `None` : éclairage du profil de la souris.
    shown: Option<Frame>,
}

impl Rgb {
    /// Le mode matériel des boutons vient de rendre l'éclairage du profil.
    pub fn hardware_reset(&mut self) {
        self.shown = None;
    }

    /// Vrai si ADDR a pris la main sur l'éclairage.
    pub fn modified(&self) -> bool {
        self.shown.is_some()
    }

    /// Vrai s'il faut rendre l'éclairage du profil avant d'appliquer `wanted` : section
    /// vide, ou indicateur DPI qui doit à nouveau suivre le palier (une couleur écrite
    /// y reste jusqu'au retour au profil).
    pub fn needs_profile(&self, wanted: Option<&RgbSettings>) -> bool {
        let Some(shown) = &self.shown else {
            return false;
        };
        let frame = frame_of(wanted);
        frame.is_empty() || (has_dpi(shown) && !has_dpi(&frame))
    }

    /// Affiche les couleurs de `wanted` si elles diffèrent de celles affichées. La souris
    /// doit être en mode logiciel des boutons. Sans effet pour une section vide (voir [`needs_profile`](Self::needs_profile)).
    pub fn apply<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        wanted: Option<&RgbSettings>,
    ) -> Result<bool, nxp::Error> {
        let frame = frame_of(wanted);
        if frame.is_empty() || self.shown.as_ref() == Some(&frame) {
            return Ok(false);
        }
        // En cas d'échec, l'état est inconnu : tout sera réécrit la prochaine fois.
        self.shown = Some(Vec::new());
        let zones: Vec<(u8, DeviceRgb)> = frame
            .iter()
            .filter_map(|&(z, c)| Some((led_of(z)?, DeviceRgb(c.r, c.g, c.b))))
            .collect();
        nxp::set_colors(t, &zones)?;
        self.shown = Some(frame);
        Ok(true)
    }
}

/// Zones des couleurs enregistrées, dans l'ordre du protocole (`0e 13 1N`, N = 0–3).
const STORED: [Zone; nxp::HW_COLOR_ZONES as usize] =
    [Zone::Front, Zone::Logo, Zone::Wheel, Zone::Side];

/// Lit les couleurs enregistrées dans la souris (indicateur DPI absent : il suit le palier).
pub fn read_stored<T: Transport + ?Sized>(t: &mut T) -> Result<RgbSettings, nxp::Error> {
    let colors = nxp::read_colors(t, nxp::Storage::Stored)?;
    Ok(RgbSettings::fixed(
        STORED
            .into_iter()
            .zip(colors)
            .map(|(z, DeviceRgb(r, g, b))| (z, Color::new(r, g, b))),
    ))
}

/// Enregistre les couleurs de `rgb` dans la mémoire de la souris (zone absente : éteinte ;
/// l'indicateur DPI n'est pas enregistrable).
pub fn save_stored<T: Transport + ?Sized>(t: &mut T, rgb: &RgbSettings) -> Result<(), nxp::Error> {
    let colors = STORED.map(|z| {
        let c = rgb
            .zones
            .get(&z)
            .map_or(Lighting::Off.color(), |l| l.color());
        DeviceRgb(c.r, c.g, c.b)
    });
    nxp::save_colors(t, &colors)
}

fn frame_of(wanted: Option<&RgbSettings>) -> Frame {
    wanted.map(RgbSettings::frame).unwrap_or_default()
}

fn has_dpi(frame: &[(Zone, Color)]) -> bool {
    frame.iter().any(|(z, _)| *z == Zone::Dpi)
}

/// Numéro de la zone dans le protocole (`07 22`) ; `None` pour une zone que cette souris
/// n'a pas (`Zone` est extensible).
fn led_of(zone: Zone) -> Option<u8> {
    Some(match zone {
        Zone::Front => led::FRONT,
        Zone::Logo => led::LOGO,
        Zone::Dpi => led::DPI,
        Zone::Wheel => led::WHEEL,
        Zone::Side => led::SIDE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use addr_core::Lighting;
    use addr_device::nxp::{Packet, Transport};

    use super::*;

    #[derive(Default)]
    struct Mock {
        sent: Vec<Packet>,
    }

    impl Transport for Mock {
        fn send(&mut self, packet: &Packet) -> Result<(), nxp::Error> {
            self.sent.push(*packet);
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, nxp::Error> {
            Ok(None)
        }
    }

    fn settings(zones: &[(Zone, Lighting)]) -> RgbSettings {
        RgbSettings {
            zones: zones.iter().copied().collect(),
        }
    }

    const RED: Lighting = Lighting::fixed(Color::new(255, 0, 0));

    #[test]
    fn writes_only_when_something_changes() {
        let mut rgb = Rgb::default();
        let mut m = Mock::default();
        assert!(!rgb.apply(&mut m, None).unwrap());
        assert!(!rgb.needs_profile(None));
        let s = settings(&[(Zone::Logo, RED)]);
        assert!(rgb.apply(&mut m, Some(&s)).unwrap());
        // 4 zones (indicateur DPI non réglé : laissé au palier), jamais `07 05` qui éteint
        // les LED.
        assert!(m.sent.iter().all(|p| p[1] != 0x05));
        assert_eq!(&m.sent[0][..4], &[0x07, 0x22, 0x04, 0x01]);
        assert_eq!(&m.sent[0][4..8], &[led::FRONT, 0, 0, 0]);
        assert!(
            m.sent[0][..24]
                .windows(4)
                .any(|w| w == [led::LOGO, 255, 0, 0])
        );
        // Même Loadout : rien n'est envoyé.
        assert!(!rgb.apply(&mut m, Some(&s)).unwrap());
        // Autre couleur : un seul paquet.
        let s2 = settings(&[(Zone::Logo, Lighting::Off)]);
        assert!(rgb.apply(&mut m, Some(&s2)).unwrap());
        assert_eq!(m.sent.len(), 2);
        assert_eq!(m.sent[1][1], 0x22);
        // Intensité : couleur assombrie, envoyée en direct.
        let dim = RED.with_brightness(addr_core::Brightness::new(50).unwrap());
        let s3 = settings(&[(Zone::Logo, dim.unwrap())]);
        assert!(rgb.apply(&mut m, Some(&s3)).unwrap());
        assert!(
            m.sent[2][..24]
                .windows(4)
                .any(|w| w == [led::LOGO, 128, 0, 0])
        );
    }

    #[test]
    fn stored_colors_use_the_protocol_order() {
        let mut m = Mock::default();
        let s = settings(&[(Zone::Side, RED), (Zone::Dpi, RED)]);
        save_stored(&mut m, &s).unwrap();
        assert_eq!(m.sent.len(), 4);
        // Avant, logo, molette éteints ; côté rouge (4e paquet) ; indicateur DPI ignoré.
        assert_eq!(&m.sent[0][..7], &[0x07, 0x13, 0x10, 0x01, 0, 0, 0]);
        assert_eq!(&m.sent[3][..7], &[0x07, 0x13, 0x13, 0x01, 255, 0, 0]);
    }

    /// Faux transport qui répond aux lectures : couleur de la zone N = (N, N+1, N+2).
    #[derive(Default)]
    struct Echo {
        sent: Vec<Packet>,
        reply: Option<Packet>,
    }

    impl Transport for Echo {
        fn send(&mut self, p: &Packet) -> Result<(), nxp::Error> {
            self.sent.push(*p);
            let mut r = *p;
            let n = p[2] & 0x0f;
            r[4..7].copy_from_slice(&[n, n + 1, n + 2]);
            self.reply = (p[0] == nxp::CMD_GET).then_some(r);
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, nxp::Error> {
            Ok(self.reply.take())
        }
    }

    /// Golden : zones lues et écrites dans l'ordre du protocole, octets exacts.
    #[test]
    fn golden_stored_lighting() {
        let mut t = Echo::default();
        let read = read_stored(&mut t).unwrap();
        let want = settings(&[
            (Zone::Front, Lighting::fixed(Color::new(0, 1, 2))),
            (Zone::Logo, Lighting::fixed(Color::new(1, 2, 3))),
            (Zone::Wheel, Lighting::fixed(Color::new(2, 3, 4))),
            (Zone::Side, Lighting::fixed(Color::new(3, 4, 5))),
        ]);
        assert_eq!(read, want);
        let heads: Vec<[u8; 4]> = t.sent.iter().map(|p| [p[0], p[1], p[2], p[3]]).collect();
        assert_eq!(
            heads,
            [
                [0x0e, 0x13, 0x10, 1],
                [0x0e, 0x13, 0x11, 1],
                [0x0e, 0x13, 0x12, 1],
                [0x0e, 0x13, 0x13, 1]
            ]
        );
        let mut t = Echo::default();
        let mut rgb = want.clone();
        rgb.zones.insert(Zone::Dpi, RED);
        rgb.zones.remove(&Zone::Wheel);
        save_stored(&mut t, &rgb).unwrap();
        let sent: Vec<&[u8]> = t.sent.iter().map(|p| &p[..8]).collect();
        assert_eq!(
            sent,
            [
                &[0x07, 0x13, 0x10, 1, 0, 1, 2, 0][..],
                &[0x07, 0x13, 0x11, 1, 1, 2, 3, 0],
                &[0x07, 0x13, 0x12, 1, 0, 0, 0, 0],
                &[0x07, 0x13, 0x13, 1, 3, 4, 5, 0],
            ]
        );
        assert!(t.sent.iter().all(|p| p[8..].iter().all(|&b| b == 0)));
    }

    #[test]
    fn asks_for_the_profile_lighting_back() {
        let mut rgb = Rgb::default();
        let mut m = Mock::default();
        let with_dpi = settings(&[(Zone::Dpi, RED)]);
        rgb.apply(&mut m, Some(&with_dpi)).unwrap();
        assert!(rgb.needs_profile(None));
        assert!(rgb.needs_profile(Some(&RgbSettings::default())));
        // L'indicateur DPI doit reprendre la couleur du palier.
        assert!(rgb.needs_profile(Some(&settings(&[(Zone::Logo, RED)]))));
        assert!(!rgb.needs_profile(Some(&with_dpi)));
        rgb.hardware_reset();
        assert!(!rgb.modified());
        // Après le retour au profil, les couleurs sont réécrites.
        let n = m.sent.len();
        assert!(rgb.apply(&mut m, Some(&with_dpi)).unwrap());
        assert_eq!(m.sent.len(), n + 1);
    }
}

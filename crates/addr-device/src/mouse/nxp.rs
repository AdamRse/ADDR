//! [`Mouse`] sur le protocole NXP (Scimitar RGB Elite 1b8b).

use addr_core::{Color, Lighting, RgbSettings, Zone};

use super::{DpiReading, Mouse};
use crate::nxp::{self, Error, Rgb, Storage, Transport};

/// Souris NXP sur un canal de commande (hidraw réel ou simulation).
pub struct Nxp<T>(pub T);

/// Zones des couleurs enregistrables, dans l'ordre du protocole (`0e 13 1N`, N = 0–3).
pub const STORED_ZONES: [Zone; nxp::HW_COLOR_ZONES as usize] =
    [Zone::Front, Zone::Logo, Zone::Wheel, Zone::Side];

impl<T: Transport> Mouse for Nxp<T> {
    fn poll_interval_ms(&mut self) -> Result<u8, Error> {
        Ok(nxp::read_firmware(&mut self.0)?.poll_interval_ms)
    }

    fn set_poll_interval(&mut self, ms: u8) -> Result<bool, Error> {
        nxp::set_poll_interval(&mut self.0, ms)?;
        Ok(true)
    }

    fn dpi(&mut self) -> Result<DpiReading, Error> {
        Ok(DpiReading::Stages(nxp::read_dpi(
            &mut self.0,
            Storage::Current,
        )?))
    }

    fn colors(&mut self, storage: Storage) -> Result<Vec<(Zone, Rgb)>, Error> {
        let colors = nxp::read_colors(&mut self.0, storage)?;
        Ok(STORED_ZONES.into_iter().zip(colors).collect())
    }

    fn stored_lighting(&mut self) -> Result<RgbSettings, Error> {
        stored_lighting(&mut self.0)
    }

    fn save_lighting(&mut self, rgb: &RgbSettings) -> Result<(), Error> {
        save_lighting(&mut self.0, rgb)
    }

    fn probe(&mut self) -> Vec<String> {
        probe(&mut self.0)
    }
}

/// Lit les couleurs enregistrées dans la souris (indicateur DPI absent : il suit le palier).
pub fn stored_lighting<T: Transport + ?Sized>(t: &mut T) -> Result<RgbSettings, Error> {
    let colors = nxp::read_colors(t, Storage::Stored)?;
    Ok(RgbSettings::fixed(
        STORED_ZONES
            .into_iter()
            .zip(colors)
            .map(|(z, Rgb(r, g, b))| (z, Color::new(r, g, b))),
    ))
}

/// Enregistre les couleurs de `rgb` dans la mémoire de la souris (zone absente : éteinte ;
/// l'indicateur DPI n'est pas enregistrable).
pub fn save_lighting<T: Transport + ?Sized>(t: &mut T, rgb: &RgbSettings) -> Result<(), Error> {
    let colors = STORED_ZONES.map(|z| {
        let c = rgb
            .zones
            .get(&z)
            .map_or(Lighting::Off.color(), |l| l.color());
        Rgb(c.r, c.g, c.b)
    });
    nxp::save_colors(t, &colors)
}

/// Lectures de diagnostic : firmware, polling, profil, DPI et couleurs (actifs et mémoire).
fn probe<T: Transport + ?Sized>(t: &mut T) -> Vec<String> {
    let mut out = Vec::new();
    match nxp::read_firmware(t) {
        Ok(fw) => {
            out.push(format!(
                "  Firmware   : {} · bootloader {} · type 0x{:02x}",
                fw.firmware_string(),
                nxp::bcd_version(fw.bootloader),
                fw.device_type
            ));
            match fw.poll_rate_hz() {
                Some(hz) => out.push(format!("  Polling    : {hz} Hz")),
                None => out.push(format!(
                    "  Polling    : inconnu (0x{:02x})",
                    fw.poll_interval_ms
                )),
            }
        }
        Err(e) => {
            out.push(format!("  Firmware   : {e}"));
            return out;
        }
    }
    let mut name = |e| nxp::read_profile_name(t, e).unwrap_or_else(|e| e.to_string());
    let profile = name(nxp::ProfileEntry::Profile);
    let mode = name(nxp::ProfileEntry::Mode);
    out.push(format!("  Profil stocké : « {profile} » · mode « {mode} »"));
    for (label, storage) in [("actifs", Storage::Current), ("mémoire", Storage::Stored)] {
        match nxp::read_dpi(t, storage) {
            Ok(d) => {
                out.push(format!(
                    "  DPI ({label}) : palier courant {} · paliers actifs 0b{:06b} · lift {} · angle snap {}",
                    d.current,
                    d.enabled_mask,
                    d.lift,
                    if d.snap { "oui" } else { "non" }
                ));
                for (i, s) in d.stages.iter().enumerate() {
                    let on = d.enabled_mask & (1 << i) != 0;
                    let name = if i == 0 {
                        "sniper".to_owned()
                    } else {
                        format!("palier {i}")
                    };
                    out.push(format!(
                        "      {name:<8} {:>5} x {:<5} {} {}",
                        s.x,
                        s.y,
                        s.color,
                        if on { "" } else { "(désactivé)" }
                    ));
                }
            }
            Err(e) => out.push(format!("  DPI ({label}) : {e}")),
        }
    }
    for (label, storage) in [
        ("affichées", Storage::Current),
        ("mémoire", Storage::Stored),
    ] {
        match nxp::read_colors(t, storage) {
            Ok(colors) => {
                let names = ["avant", "logo", "molette", "côté"];
                let list: Vec<String> = names
                    .iter()
                    .zip(&colors)
                    .map(|(n, c)| format!("{n} {c}"))
                    .collect();
                out.push(format!("  Couleurs ({label}) : {}", list.join(" · ")));
            }
            Err(e) => out.push(format!("  Couleurs ({label}) : {e}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use addr_core::Lighting;

    use super::*;
    use crate::nxp::Packet;

    fn settings(zones: &[(Zone, Lighting)]) -> RgbSettings {
        RgbSettings {
            zones: zones.iter().copied().collect(),
        }
    }

    const RED: Lighting = Lighting::fixed(Color::new(255, 0, 0));

    #[test]
    fn stored_colors_use_the_protocol_order() {
        let mut m = Echo::default();
        let s = settings(&[(Zone::Side, RED), (Zone::Dpi, RED)]);
        save_lighting(&mut m, &s).unwrap();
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
        let read = stored_lighting(&mut t).unwrap();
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
        save_lighting(&mut t, &rgb).unwrap();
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
}

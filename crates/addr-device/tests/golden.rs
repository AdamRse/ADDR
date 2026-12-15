//! Tests « golden » : octets exacts envoyés à la souris par chaque opération commune
//! (polling, DPI, couleurs, sauvegarde des couleurs). Un refactor ne doit rien y changer.
//! Faux transports qui enregistrent les paquets et répondent à chaque requête.

// Fichier de tests : les aides hors `#[test]` peuvent paniquer.
#![allow(missing_docs, clippy::unwrap_used)]

use std::time::Duration;

use addr_device::nxp::{self, Error, Storage};
use addr_device::{bragi, nxp::Rgb};

/// Faux transport NXP : répond à chaque requête en répétant son en-tête, données
/// déterministes (octet i = i + sous-champ).
#[derive(Default)]
pub struct FakeNxp {
    pub sent: Vec<Vec<u8>>,
    reply: Option<nxp::Packet>,
}

impl nxp::Transport for FakeNxp {
    fn send(&mut self, p: &nxp::Packet) -> Result<(), Error> {
        self.sent.push(p.to_vec());
        let mut r = [0u8; nxp::PACKET_LEN];
        r[..4].copy_from_slice(&p[..4]);
        for (i, b) in r.iter_mut().enumerate().skip(4) {
            *b = (i as u8).wrapping_add(p[2]);
        }
        self.reply = (p[0] == nxp::CMD_GET).then_some(r);
        Ok(())
    }
    fn recv(&mut self, _: Duration) -> Result<Option<nxp::Packet>, Error> {
        Ok(self.reply.take())
    }
}

/// Faux transport Bragi : statut 0, valeur = numéro de propriété (+1 pour le polling).
#[derive(Default)]
pub struct FakeBragi {
    pub sent: Vec<Vec<u8>>,
    reply: Option<bragi::Packet>,
}

impl bragi::Transport for FakeBragi {
    fn send(&mut self, p: &bragi::Packet) -> Result<(), Error> {
        self.sent.push(p.to_vec());
        let mut r = [0u8; bragi::PACKET_LEN];
        r[..2].copy_from_slice(&p[..2]);
        r[3] = if p[2] == bragi::prop::POLL_RATE {
            2
        } else {
            p[2]
        };
        self.reply = Some(r);
        Ok(())
    }
    fn recv(&mut self, _: Duration) -> Result<Option<bragi::Packet>, Error> {
        Ok(self.reply.take())
    }
}

/// Paquets sans leurs zéros finaux, en hexadécimal (lisible et comparable).
pub fn hex(sent: &[Vec<u8>]) -> Vec<String> {
    sent.iter()
        .map(|p| {
            let end = p.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
            p[..end]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[test]
fn nxp_polling() {
    let mut t = FakeNxp::default();
    nxp::set_poll_interval(&mut t, 2).unwrap();
    assert_eq!(nxp::read_firmware(&mut t).unwrap().poll_interval_ms, 16);
    assert_eq!(hex(&t.sent), ["07 0a 00 00 02", "0e 01"]);
}

#[test]
fn nxp_dpi_read() {
    let mut t = FakeNxp::default();
    nxp::read_dpi(&mut t, Storage::Current).unwrap();
    insta(&hex(&t.sent), "nxp_dpi_read");
}

#[test]
fn nxp_colors() {
    let mut t = FakeNxp::default();
    nxp::read_colors(&mut t, Storage::Current).unwrap();
    nxp::read_colors(&mut t, Storage::Stored).unwrap();
    nxp::save_colors(
        &mut t,
        &[Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9), Rgb(10, 11, 12)],
    )
    .unwrap();
    insta(&hex(&t.sent), "nxp_colors");
}

#[test]
fn nxp_probe_reads() {
    let mut t = FakeNxp::default();
    nxp::read_firmware(&mut t).unwrap();
    let _ = nxp::read_profile_name(&mut t, nxp::ProfileEntry::Profile);
    let _ = nxp::read_profile_name(&mut t, nxp::ProfileEntry::Mode);
    for storage in [Storage::Current, Storage::Stored] {
        nxp::read_dpi(&mut t, storage).unwrap();
    }
    for storage in [Storage::Current, Storage::Stored] {
        nxp::read_colors(&mut t, storage).unwrap();
    }
    insta(&hex(&t.sent), "nxp_probe_reads");
}

#[test]
fn bragi_polling() {
    let mut t = FakeBragi::default();
    bragi::set_poll_interval(&mut t, 2).unwrap();
    assert_eq!(bragi::read_info(&mut t).unwrap().poll_interval_ms, 4);
    insta(&hex(&t.sent), "bragi_polling");
}

#[test]
fn bragi_dpi_and_probe_reads() {
    let mut t = FakeBragi::default();
    let _ = bragi::read_info(&mut t);
    let _ = bragi::read_mode(&mut t);
    let _ = bragi::read_dpi(&mut t);
    let _ = bragi::read_angle_snap(&mut t);
    insta(&hex(&t.sent), "bragi_dpi_and_probe_reads");
}

/// Compare à la référence `tests/golden/<name>.txt` (une ligne par paquet) ; l'écrit si
/// elle manque (`GOLDEN_WRITE=1` pour la créer, jamais en CI).
pub fn insta(lines: &[String], name: &str) {
    let path = format!("{}/tests/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    let got = lines.join("\n") + "\n";
    if std::env::var_os("GOLDEN_WRITE").is_some() {
        std::fs::write(&path, &got).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{path} absent"));
    assert_eq!(got, want, "{name}");
}

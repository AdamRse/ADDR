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

// ---------------------------------------------------------------------------------------
// Mêmes opérations par le trait `Mouse` : octets identiques aux appels directs ci-dessus
// (séquences de l'ancien code de la CLI et du démon).

use addr_core::{Color, Lighting, RgbSettings, Zone};
use addr_device::{Bragi, DpiReading, Mouse, Nxp};

#[test]
fn trait_nxp_polling() {
    let mut m = Nxp(FakeNxp::default());
    assert!(m.set_poll_interval(2).unwrap());
    assert_eq!(m.poll_interval_ms().unwrap(), 16);
    assert_eq!(hex(&m.0.sent), ["07 0a 00 00 02", "0e 01"]);
}

#[test]
fn trait_nxp_dpi() {
    let mut m = Nxp(FakeNxp::default());
    assert!(matches!(m.dpi().unwrap(), DpiReading::Stages(_)));
    insta(&hex(&m.0.sent), "nxp_dpi_read");
}

#[test]
fn trait_nxp_colors() {
    let mut m = Nxp(FakeNxp::default());
    let shown = m.colors(Storage::Current).unwrap();
    assert_eq!(shown[0].0, Zone::Front);
    m.colors(Storage::Stored).unwrap();
    let rgb = RgbSettings::fixed([
        (Zone::Front, Color::new(1, 2, 3)),
        (Zone::Logo, Color::new(4, 5, 6)),
        (Zone::Wheel, Color::new(7, 8, 9)),
        (Zone::Side, Color::new(10, 11, 12)),
        (Zone::Dpi, Color::new(255, 0, 0)),
    ]);
    m.save_lighting(&rgb).unwrap();
    insta(&hex(&m.0.sent), "nxp_colors");
}

#[test]
fn trait_nxp_stored_lighting() {
    let mut m = Nxp(FakeNxp::default());
    let rgb = m.stored_lighting().unwrap();
    // Réponse du faux transport : octets 4-6 = 4 + N, 5 + N, 6 + N (N = sous-champ 0x1N).
    let c = |n: u8| Lighting::fixed(Color::new(4 + n, 5 + n, 6 + n));
    let want = [
        (Zone::Front, c(0x10)),
        (Zone::Logo, c(0x11)),
        (Zone::Wheel, c(0x12)),
        (Zone::Side, c(0x13)),
    ];
    assert_eq!(rgb.zones, want.into_iter().collect());
    assert_eq!(
        hex(&m.0.sent),
        ["0e 13 10 01", "0e 13 11 01", "0e 13 12 01", "0e 13 13 01"]
    );
}

#[test]
fn trait_nxp_probe() {
    let mut m = Nxp(FakeNxp::default());
    assert!(!m.probe().is_empty());
    insta(&hex(&m.0.sent), "nxp_probe_reads");
}

#[test]
fn trait_bragi_polling() {
    let mut m = Bragi(FakeBragi::default());
    assert!(!m.set_poll_interval(2).unwrap());
    assert_eq!(m.poll_interval_ms().unwrap(), 4);
    insta(&hex(&m.0.sent), "bragi_polling");
}

#[test]
fn trait_bragi_dpi() {
    // Ancienne séquence de `addr dpi` : DPI, angle snap, mode.
    let mut t = FakeBragi::default();
    bragi::read_dpi(&mut t).unwrap();
    bragi::read_angle_snap(&mut t).unwrap();
    bragi::read_mode(&mut t).unwrap();
    let mut m = Bragi(FakeBragi::default());
    m.dpi().unwrap();
    assert_eq!(hex(&m.0.sent), hex(&t.sent));
}

#[test]
fn trait_bragi_probe_and_unsupported() {
    let mut m = Bragi(FakeBragi::default());
    m.probe();
    insta(&hex(&m.0.sent), "bragi_dpi_and_probe_reads");
    m.0.sent.clear();
    assert!(matches!(
        m.colors(Storage::Current),
        Err(Error::Unsupported)
    ));
    assert!(matches!(m.stored_lighting(), Err(Error::Unsupported)));
    assert!(matches!(
        m.save_lighting(&RgbSettings::default()),
        Err(Error::Unsupported)
    ));
    assert!(
        m.0.sent.is_empty(),
        "aucun paquet pour une capacité absente"
    );
}

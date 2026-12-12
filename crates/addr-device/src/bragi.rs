//! Protocole « Bragi » des périphériques Corsair récents (Scimitar RGB Elite 1be3,
//! firmware 1.2.x). Voir `protocol.md`, section Bragi.
//!
//! Requête : 128 octets écrits sur l'interface 1 (`08 cmd …`). Réponse : 128 octets lus sur
//! la même interface, `00 cmd status valeur…` (`status` 0 = succès). Toutes les commandes
//! répondent, écritures comprises.
//!
//! Les propriétés écrites ici (mode, DPI, snap, couleurs) sont **volatiles** : le mode
//! matériel (`set_mode(Hardware)`) rend les réglages enregistrés dans la souris.

use std::time::Duration;

use crate::nxp::{Error, Rgb};

/// Taille d'un paquet (sans l'octet d'identifiant de rapport).
pub const PACKET_LEN: usize = 128;

/// Un paquet brut.
pub type Packet = [u8; PACKET_LEN];

/// Premier octet de toute requête.
const MAGIC: u8 = 0x08;

/// Délai d'attente maximal d'une réponse.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_millis(1000);

/// Commandes (octet 1).
pub mod cmd {
    /// Écrire une propriété.
    pub const SET: u8 = 0x01;
    /// Lire une propriété.
    pub const GET: u8 = 0x02;
    /// Fermer un handle.
    pub const CLOSE_HANDLE: u8 = 0x05;
    /// Écrire des données dans un handle ouvert.
    pub const WRITE_DATA: u8 = 0x06;
    /// Ouvrir un handle sur une ressource.
    pub const OPEN_HANDLE: u8 = 0x0d;
}

/// Propriétés (octet 2 de `GET`/`SET`) vérifiées sur la souris.
pub mod prop {
    /// Polling rate : 1 = 8 ms, 2 = 4 ms, 3 = 2 ms, 4 = 1 ms.
    pub const POLL_RATE: u8 = 0x01;
    /// Mode : 1 matériel, 2 logiciel.
    pub const MODE: u8 = 0x03;
    /// Correction d'angle (0/1).
    pub const ANGLE_SNAP: u8 = 0x07;
    /// Identifiant fabricant USB.
    pub const VID: u8 = 0x11;
    /// Identifiant produit USB.
    pub const PID: u8 = 0x12;
    /// Version du firmware (`majeur, mineur, correctif`).
    pub const APP_VERSION: u8 = 0x13;
    /// Version du bootloader.
    pub const BOOTLOADER_VERSION: u8 = 0x14;
    /// Masque des paliers DPI du profil enregistré (lecture).
    pub const DPI_MASK: u8 = 0x1f;
    /// DPI horizontal courant.
    pub const DPI_X: u8 = 0x21;
    /// DPI vertical courant.
    pub const DPI_Y: u8 = 0x22;
    /// Polling rate maximal accepté (même codage que [`POLL_RATE`]).
    pub const MAX_POLL_RATE: u8 = 0x96;
}

/// Code d'erreur « propriété non prise en charge ».
pub const ERROR_NOT_SUPPORTED: u8 = 0x05;

/// Handle utilisé pour l'éclairage.
const LIGHTING_HANDLE: u8 = 0x00;
/// Ressource « éclairage RGB » (données `R…R G…G B…B`).
const RES_LIGHTING: u8 = 0x01;
/// Handle « déjà ouvert » : refermer puis rouvrir.
const ERROR_HANDLE_BUSY: u8 = 0x03;

/// Canal d'échange de paquets avec la souris (hidraw réel ou simulation pour les tests).
pub trait Transport {
    /// Envoie un paquet.
    fn send(&mut self, packet: &Packet) -> Result<(), Error>;
    /// Attend un paquet entrant pendant `timeout` au plus. `None` si rien n'arrive.
    fn recv(&mut self, timeout: Duration) -> Result<Option<Packet>, Error>;
}

/// Envoie une requête et attend sa réponse (même commande en octet 1). Renvoie la réponse
/// si son statut est 0, sinon [`Error::Refused`].
pub fn query<T: Transport + ?Sized>(t: &mut T, request: &[u8]) -> Result<Packet, Error> {
    let mut p = [0u8; PACKET_LEN];
    let n = request.len().min(PACKET_LEN);
    p[..n].copy_from_slice(&request[..n]);
    let header = [p[0], p[1], p[2]];
    t.send(&p)?;
    let deadline = std::time::Instant::now() + RESPONSE_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(Error::Timeout([p[0], p[1], p[2], p[3]]));
        }
        match t.recv(left)? {
            Some(r) if r[1] == p[1] => {
                return match r[2] {
                    0 => Ok(r),
                    code => Err(Error::Refused {
                        request: header,
                        code,
                    }),
                };
            }
            Some(_) => continue,
            None => return Err(Error::Timeout([p[0], p[1], p[2], p[3]])),
        }
    }
}

/// Lit une propriété (valeur sur 3 octets, little-endian).
pub fn get<T: Transport + ?Sized>(t: &mut T, property: u8) -> Result<u32, Error> {
    let r = query(t, &[MAGIC, cmd::GET, property])?;
    Ok(u32::from_le_bytes([r[3], r[4], r[5], 0]))
}

/// Écrit une propriété (privé : seules les fonctions `set_*` vérifiées l'utilisent, D18).
fn set<T: Transport + ?Sized>(t: &mut T, property: u8, value: u16) -> Result<(), Error> {
    let [lo, hi] = value.to_le_bytes();
    query(t, &[MAGIC, cmd::SET, property, 0, lo, hi]).map(|_| ())
}

/// Version `majeur.mineur.correctif` lue dans une propriété de version.
pub fn version_string(v: u32) -> String {
    let [major, minor, patch, _] = v.to_le_bytes();
    format!("{major}.{minor}.{patch}")
}

/// Identification de la souris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// Version du firmware.
    pub firmware: String,
    /// Version du bootloader.
    pub bootloader: String,
    /// Identifiant produit USB.
    pub product_id: u16,
    /// Intervalle de polling en ms.
    pub poll_interval_ms: u8,
}

impl Info {
    /// Polling rate en Hz.
    pub fn poll_rate_hz(&self) -> Option<u32> {
        (self.poll_interval_ms > 0).then(|| 1000 / u32::from(self.poll_interval_ms))
    }
}

/// Lit l'identification de la souris (lectures seules).
pub fn read_info<T: Transport + ?Sized>(t: &mut T) -> Result<Info, Error> {
    let code = get(t, prop::POLL_RATE)?;
    Ok(Info {
        firmware: version_string(get(t, prop::APP_VERSION)?),
        bootloader: version_string(get(t, prop::BOOTLOADER_VERSION)?),
        product_id: u16::try_from(get(t, prop::PID)?).unwrap_or_default(),
        poll_interval_ms: poll_code_to_ms(code).unwrap_or(0),
    })
}

/// Intervalle (ms) correspondant à un code de polling rate.
pub fn poll_code_to_ms(code: u32) -> Option<u8> {
    match code {
        1 => Some(8),
        2 => Some(4),
        3 => Some(2),
        4 => Some(1),
        _ => None,
    }
}

/// Code de polling rate correspondant à un intervalle (1, 2, 4 ou 8 ms).
pub fn poll_ms_to_code(ms: u8) -> Option<u16> {
    match ms {
        8 => Some(1),
        4 => Some(2),
        2 => Some(3),
        1 => Some(4),
        _ => None,
    }
}

/// Mode de la souris.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Réglages et éclairage du profil enregistré ; boutons DPI gérés par la souris ;
    /// latéraux sur le nœud « Keyboard ».
    Hardware = 1,
    /// DPI, snap et éclairage fixés par l'hôte (volatiles) ; DPI± et latéraux seulement dans
    /// le rapport de boutons de l'interface 2. Pointeur, clics et molette inchangés.
    Software = 2,
}

/// Lit le mode courant.
pub fn read_mode<T: Transport + ?Sized>(t: &mut T) -> Result<Mode, Error> {
    match get(t, prop::MODE)? {
        2 => Ok(Mode::Software),
        _ => Ok(Mode::Hardware),
    }
}

/// Change de mode. Le retour au mode matériel rend le DPI et l'éclairage du profil.
pub fn set_mode<T: Transport + ?Sized>(t: &mut T, mode: Mode) -> Result<(), Error> {
    set(t, prop::MODE, mode as u16)
}

/// Lit le DPI courant `(x, y)`.
pub fn read_dpi<T: Transport + ?Sized>(t: &mut T) -> Result<(u16, u16), Error> {
    let x = get(t, prop::DPI_X)?;
    let y = get(t, prop::DPI_Y)?;
    let to16 = |v: u32| u16::try_from(v).unwrap_or(u16::MAX);
    Ok((to16(x), to16(y)))
}

/// Fixe le DPI courant (mode logiciel ; volatile).
pub fn set_dpi<T: Transport + ?Sized>(t: &mut T, x: u16, y: u16) -> Result<(), Error> {
    if x == 0 || y == 0 {
        return Err(Error::Invalid(format!("DPI {x}×{y}")));
    }
    set(t, prop::DPI_X, x)?;
    set(t, prop::DPI_Y, y)
}

/// Lit la correction d'angle.
pub fn read_angle_snap<T: Transport + ?Sized>(t: &mut T) -> Result<bool, Error> {
    Ok(get(t, prop::ANGLE_SNAP)? != 0)
}

/// Active ou désactive la correction d'angle (mode logiciel ; volatile).
pub fn set_angle_snap<T: Transport + ?Sized>(t: &mut T, on: bool) -> Result<(), Error> {
    set(t, prop::ANGLE_SNAP, u16::from(on))
}

/// Change le polling rate (1, 2, 4 ou 8 ms).
pub fn set_poll_interval<T: Transport + ?Sized>(t: &mut T, ms: u8) -> Result<(), Error> {
    let code = poll_ms_to_code(ms).ok_or_else(|| Error::Invalid(format!("polling {ms} ms")))?;
    set(t, prop::POLL_RATE, code)
}

/// Zones lumineuses, dans l'ordre des données d'éclairage (vérifié, cf. `protocol.md`).
pub mod led {
    /// Logo (paume).
    pub const LOGO: usize = 0;
    /// Molette.
    pub const WHEEL: usize = 1;
    /// Bande avant.
    pub const FRONT: usize = 2;
    /// Bloc des boutons latéraux.
    pub const SIDE: usize = 3;
    /// Indicateur DPI.
    pub const DPI: usize = 4;
    /// Nombre de zones.
    pub const COUNT: usize = 5;
}

/// Ouvre le handle d'éclairage (mode logiciel). À refermer par [`close_lighting`].
pub fn open_lighting<T: Transport + ?Sized>(t: &mut T) -> Result<(), Error> {
    let open = [MAGIC, cmd::OPEN_HANDLE, LIGHTING_HANDLE, RES_LIGHTING, 0];
    match query(t, &open) {
        Err(Error::Refused {
            code: ERROR_HANDLE_BUSY,
            ..
        }) => {
            close_lighting(t)?;
            query(t, &open).map(|_| ())
        }
        r => r.map(|_| ()),
    }
}

/// Referme le handle d'éclairage.
pub fn close_lighting<T: Transport + ?Sized>(t: &mut T) -> Result<(), Error> {
    query(t, &[MAGIC, cmd::CLOSE_HANDLE, 1, LIGHTING_HANDLE]).map(|_| ())
}

/// Écrit les couleurs des 5 zones (ordre [`led`]) dans le handle d'éclairage ouvert.
pub fn write_colors<T: Transport + ?Sized>(
    t: &mut T,
    zones: &[Rgb; led::COUNT],
) -> Result<(), Error> {
    query(t, &colors_packet(zones)).map(|_| ())
}

/// Paquet d'écriture des couleurs : `08 06 handle len(u32 LE) R×5 G×5 B×5`.
fn colors_packet(zones: &[Rgb; led::COUNT]) -> Vec<u8> {
    let len = u32::try_from(led::COUNT * 3).unwrap_or_default();
    let mut p = vec![MAGIC, cmd::WRITE_DATA, LIGHTING_HANDLE];
    p.extend_from_slice(&len.to_le_bytes());
    p.extend(zones.iter().map(|c| c.0));
    p.extend(zones.iter().map(|c| c.1));
    p.extend(zones.iter().map(|c| c.2));
    p
}

/// Bits du rapport de boutons de l'interface 2 (mode logiciel) : `00 02 b0 b1 b2`.
pub mod button_bit {
    /// Clic gauche.
    pub const LEFT: u8 = 0;
    /// Clic droit.
    pub const RIGHT: u8 = 1;
    /// Clic molette.
    pub const MIDDLE: u8 = 2;
    /// DPI arrière.
    pub const DPI_DOWN: u8 = 3;
    /// DPI avant.
    pub const DPI_UP: u8 = 4;
    /// Bouton latéral 1 (les suivants : +1, jusqu'au 12).
    pub const SIDE_1: u8 = 5;
}

/// Nombre de bits utiles du rapport de boutons.
const BUTTON_BITS: u8 = button_bit::SIDE_1 + 12;

/// Boutons enfoncés d'un rapport de l'interface 2, convertis dans la numérotation
/// [`crate::nxp::button_bit`] commune au démon. `None` pour un autre rapport.
pub fn buttons(report: &[u8]) -> Option<u32> {
    use crate::nxp::button_bit as nxp;
    let [0x00, 0x02, a, b, c, ..] = report else {
        return None;
    };
    let raw = u32::from_le_bytes([*a, *b, *c, 0]);
    let mut out = 0u32;
    for bit in 0..BUTTON_BITS {
        if raw & (1 << bit) == 0 {
            continue;
        }
        let to = match bit {
            button_bit::LEFT => nxp::LEFT,
            button_bit::RIGHT => nxp::RIGHT,
            button_bit::MIDDLE => nxp::MIDDLE,
            button_bit::DPI_DOWN => nxp::DPI_DOWN,
            button_bit::DPI_UP => nxp::DPI_UP,
            side => nxp::SIDE_1 + (side - button_bit::SIDE_1),
        };
        out |= 1 << to;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nxp::button_bit as nb;
    use std::collections::VecDeque;

    /// Souris simulée : enregistre les requêtes, répond avec les paquets fournis.
    #[derive(Default)]
    struct Fake {
        sent: Vec<Packet>,
        replies: VecDeque<Packet>,
    }

    fn reply(cmd: u8, status: u8, value: &[u8]) -> Packet {
        let mut p = [0u8; PACKET_LEN];
        p[1] = cmd;
        p[2] = status;
        p[3..3 + value.len()].copy_from_slice(value);
        p
    }

    impl Transport for Fake {
        fn send(&mut self, packet: &Packet) -> Result<(), Error> {
            self.sent.push(*packet);
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, Error> {
            Ok(self.replies.pop_front())
        }
    }

    #[test]
    fn get_reads_little_endian_value() {
        // Relevé : DPI X = 400 → `00 02 00 90 01`.
        let mut t = Fake::default();
        t.replies.push_back(reply(cmd::GET, 0, &[0x90, 0x01]));
        assert_eq!(get(&mut t, prop::DPI_X).unwrap(), 400);
        assert_eq!(t.sent[0][..3], [0x08, 0x02, 0x21]);
    }

    #[test]
    fn refused_property_is_an_error() {
        let mut t = Fake::default();
        t.replies
            .push_back(reply(cmd::GET, ERROR_NOT_SUPPORTED, &[]));
        assert!(matches!(
            get(&mut t, 0x1e),
            Err(Error::Refused { code: 5, .. })
        ));
    }

    #[test]
    fn unrelated_packets_are_skipped() {
        let mut t = Fake::default();
        t.replies.push_back(reply(cmd::SET, 0, &[]));
        t.replies.push_back(reply(cmd::GET, 0, &[2]));
        assert_eq!(read_mode(&mut t).unwrap(), Mode::Software);
    }

    #[test]
    fn set_dpi_writes_x_then_y() {
        let mut t = Fake::default();
        t.replies
            .extend([reply(cmd::SET, 0, &[]), reply(cmd::SET, 0, &[])]);
        set_dpi(&mut t, 800, 1600).unwrap();
        assert_eq!(t.sent[0][..6], [0x08, 0x01, 0x21, 0x00, 0x20, 0x03]);
        assert_eq!(t.sent[1][..6], [0x08, 0x01, 0x22, 0x00, 0x40, 0x06]);
        assert!(set_dpi(&mut t, 0, 400).is_err());
    }

    #[test]
    fn version_and_poll_codes() {
        // Relevé : firmware `01 02 15` = 1.2.21.
        assert_eq!(version_string(0x15_02_01), "1.2.21");
        assert_eq!(poll_code_to_ms(4), Some(1));
        assert_eq!(poll_ms_to_code(8), Some(1));
        assert_eq!(poll_ms_to_code(3), None);
    }

    #[test]
    fn colors_are_planar() {
        let zones = [
            Rgb(1, 2, 3),
            Rgb(4, 5, 6),
            Rgb(7, 8, 9),
            Rgb(10, 11, 12),
            Rgb(13, 14, 15),
        ];
        let p = colors_packet(&zones);
        assert_eq!(p[..7], [0x08, 0x06, 0x00, 15, 0, 0, 0]);
        assert_eq!(p[7..], [1, 4, 7, 10, 13, 2, 5, 8, 11, 14, 3, 6, 9, 12, 15]);
    }

    #[test]
    fn busy_lighting_handle_is_reopened() {
        let mut t = Fake::default();
        t.replies.extend([
            reply(cmd::OPEN_HANDLE, ERROR_HANDLE_BUSY, &[]),
            reply(cmd::CLOSE_HANDLE, 0, &[]),
            reply(cmd::OPEN_HANDLE, 0, &[]),
        ]);
        open_lighting(&mut t).unwrap();
        assert_eq!(t.sent.len(), 3);
        assert_eq!(t.sent[1][..4], [0x08, 0x05, 0x01, 0x00]);
    }

    #[test]
    fn button_report_uses_common_numbering() {
        // Relevés : DPI avant `10`, DPI arrière `08`, latéral 1 `20`, latéral 12 `00 00 01`.
        assert_eq!(buttons(&[0, 2, 0x10, 0, 0]), Some(1 << nb::DPI_UP));
        assert_eq!(buttons(&[0, 2, 0x08, 0, 0]), Some(1 << nb::DPI_DOWN));
        assert_eq!(buttons(&[0, 2, 0x20, 0, 0]), Some(1 << nb::SIDE_1));
        assert_eq!(buttons(&[0, 2, 0, 0, 1]), Some(1 << (nb::SIDE_1 + 11)));
        assert_eq!(buttons(&[0, 2, 0x04, 0, 0]), Some(1 << nb::MIDDLE));
        assert_eq!(buttons(&[0, 2, 0, 0, 0]), Some(0));
        assert_eq!(buttons(&[0, 1, 0x10]), None);
    }
}

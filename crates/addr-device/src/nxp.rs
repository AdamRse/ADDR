//! Protocole « NXP » des périphériques Corsair (Scimitar RGB Elite 1b8b, firmware 3.x).
//!
//! Paquets de 64 octets envoyés sur l'interface de commande (hidraw, interface 1).
//! La réponse à une lecture reprend les 4 premiers octets de la requête.
//! Voir `.ai/protocol.md`.
//!
//! Lectures : [`query`] (`CMD_GET`). Écritures (`CMD_SET`) : **uniquement** les fonctions
//! `set_*` de ce module, chacune vérifiée sur la souris et documentée dans `protocol.md` (D18).
//! Seule [`save_colors`] écrit dans la mémoire interne (le polling rate tient aussi après
//! une reconnexion : voir [`set_poll_interval`]).

use std::time::Duration;

/// Taille de tous les paquets (requêtes et réponses).
pub const PACKET_LEN: usize = 64;

/// Un paquet brut.
pub type Packet = [u8; PACKET_LEN];

/// Commande « lire un champ ».
pub const CMD_GET: u8 = 0x0E;

/// Commande « écrire un champ » (jamais exposée telle quelle : voir les fonctions `set_*`).
const CMD_SET: u8 = 0x07;

/// Champs connus.
pub mod field {
    /// Mode des boutons spéciaux (écriture seule).
    pub const BUTTON_MODE: u8 = 0x04;
    /// Routage des boutons : HID ou rapport Corsair (écriture seule).
    pub const BUTTON_ROUTING: u8 = 0x40;
    /// Identification du firmware.
    pub const IDENT: u8 = 0x01;
    /// Intervalle d'interrogation USB (écriture seule ; la souris se reconnecte).
    pub const POLL_INTERVAL: u8 = 0x0A;
    /// Sous-commandes souris (DPI, couleurs stockées…).
    pub const MOUSE: u8 = 0x13;
    /// Identifiant (GUID) du profil stocké.
    pub const PROFILE_ID: u8 = 0x15;
    /// Nom du profil stocké (UTF-16LE).
    pub const PROFILE_NAME: u8 = 0x16;
    /// Couleurs actives des zones (écriture seule, volatile).
    pub const COLORS: u8 = 0x22;
}

/// Entrée du profil stocké lue par `PROFILE_NAME` (octet 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileEntry {
    /// Le profil.
    Profile = 0,
    /// Le mode (sous-profil) du profil.
    Mode = 1,
}

/// Sous-commandes de `field::MOUSE`.
pub mod mouse {
    /// Palier DPI courant.
    pub const DPI_CURRENT: u8 = 0x02;
    /// Hauteur de décollage (lift-off).
    pub const LIFT: u8 = 0x03;
    /// Correction d'angle (angle snapping).
    pub const SNAP: u8 = 0x04;
    /// Masque des paliers DPI activés.
    pub const DPI_MASK: u8 = 0x05;
    /// Couleur de la zone 0 (zones suivantes : +1), active ou stockée selon l'octet 3.
    /// Ordre : avant, logo, molette, côté (l'indicateur DPI n'est pas lisible).
    pub const HW_COLOR: u8 = 0x10;
    /// Palier DPI 0 (sniper) ; paliers suivants : +1.
    pub const DPI_STAGE: u8 = 0xD0;
}

/// Mémoire ciblée par une lecture `field::MOUSE` (octet 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// Valeur active (volatile).
    Current = 0,
    /// Valeur enregistrée dans la mémoire interne.
    Stored = 1,
}

/// Nombre de paliers DPI (0 = sniper, 1 à 5 = paliers normaux).
pub const DPI_STAGES: u8 = 6;

/// Nombre de zones de couleur lisibles (avant, logo, molette, côté).
pub const HW_COLOR_ZONES: u8 = 4;

/// Numéros des zones lumineuses dans [`set_colors`] (vérifiés, cf. `protocol.md`).
pub mod led {
    /// Bande avant.
    pub const FRONT: u8 = 1;
    /// Logo.
    pub const LOGO: u8 = 2;
    /// Indicateur DPI.
    pub const DPI: u8 = 3;
    /// Molette.
    pub const WHEEL: u8 = 4;
    /// Bloc des boutons latéraux.
    pub const SIDE: u8 = 5;
    /// Nombre de zones.
    pub const COUNT: u8 = 5;
}

/// Délai d'attente maximal d'une réponse.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_millis(1000);

/// Canal d'échange de paquets avec la souris (hidraw réel ou simulation pour les tests).
pub trait Transport {
    /// Envoie un paquet.
    fn send(&mut self, packet: &Packet) -> Result<(), Error>;
    /// Attend un paquet entrant pendant `timeout` au plus. `None` si rien n'arrive.
    fn recv(&mut self, timeout: Duration) -> Result<Option<Packet>, Error>;
}

/// Erreurs du protocole.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Erreur d'entrée/sortie sur le nœud hidraw.
    #[error("erreur HID : {0}")]
    Io(String),
    /// Pas de réponse dans le délai.
    #[error("pas de réponse de la souris à la requête {0:02x?}")]
    Timeout([u8; 4]),
    /// Valeur refusée avant tout envoi.
    #[error("valeur invalide : {0}")]
    Invalid(String),
    /// Capacité absente sur ce modèle (aucun paquet envoyé).
    #[error("non pris en charge par ce modèle")]
    Unsupported,
    /// Interfaces de commande introuvables dans sysfs.
    #[error("interfaces de commande de la souris introuvables")]
    MissingInterface,
    /// Requête refusée par la souris (code d'erreur du protocole Bragi).
    #[error("requête {request:02x?} refusée par la souris (code {code:#04x})")]
    Refused {
        /// Début de la requête.
        request: [u8; 3],
        /// Code d'erreur renvoyé (`0x05` : non pris en charge).
        code: u8,
    },
}

/// Construit une requête de lecture.
pub fn get_request(field: u8, sub: u8, arg: u8) -> Packet {
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_GET;
    p[1] = field;
    p[2] = sub;
    p[3] = arg;
    p
}

/// Envoie une requête de lecture et attend la réponse correspondante.
///
/// Les paquets entrants qui ne correspondent pas (rapports de boutons, réponses
/// en retard) sont ignorés jusqu'au délai maximal.
pub fn query<T: Transport + ?Sized>(t: &mut T, request: &Packet) -> Result<Packet, Error> {
    let header = [request[0], request[1], request[2], request[3]];
    t.send(request)?;
    let deadline = std::time::Instant::now() + RESPONSE_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(Error::Timeout(header));
        }
        match t.recv(left)? {
            Some(p) if matches_header(&header, &p) => return Ok(p),
            Some(_) => continue,
            None => return Err(Error::Timeout(header)),
        }
    }
}

/// La réponse à `IDENT` ne répète que les 2 premiers octets ; les autres répètent 4 octets.
fn matches_header(header: &[u8; 4], p: &Packet) -> bool {
    if header[1] == field::IDENT {
        p[0] == header[0] && p[1] == header[1]
    } else {
        p[..4] == header[..]
    }
}

/// Identification du firmware (`field::IDENT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareInfo {
    /// Version du firmware, BCD (0x0320 = 3.20).
    pub firmware: u16,
    /// Version du bootloader, BCD.
    pub bootloader: u16,
    /// Identifiant fabricant annoncé.
    pub vendor_id: u16,
    /// Identifiant produit annoncé.
    pub product_id: u16,
    /// Intervalle d'interrogation USB en ms (1 = 1000 Hz).
    pub poll_interval_ms: u8,
    /// Type de périphérique (0xC0 clavier, 0xC1 souris, 0xC2 tapis selon OpenRGB) [hypothèse].
    pub device_type: u8,
}

impl FirmwareInfo {
    /// Décode la réponse à `IDENT`.
    pub fn parse(p: &Packet) -> Self {
        let le = |i: usize| u16::from_le_bytes([p[i], p[i + 1]]);
        Self {
            firmware: le(8),
            bootloader: le(10),
            vendor_id: le(12),
            product_id: le(14),
            poll_interval_ms: p[16],
            device_type: p[20],
        }
    }

    /// Version lisible (`3.20`).
    pub fn firmware_string(&self) -> String {
        bcd_version(self.firmware)
    }

    /// Fréquence d'interrogation en Hz, si l'intervalle est connu.
    pub fn poll_rate_hz(&self) -> Option<u32> {
        match self.poll_interval_ms {
            1 | 2 | 4 | 8 => Some(1000 / u32::from(self.poll_interval_ms)),
            _ => None,
        }
    }
}

/// Formate une version BCD `0xMMmm` en `M.mm`.
pub fn bcd_version(v: u16) -> String {
    format!("{:x}.{:02x}", v >> 8, v & 0xFF)
}

/// Couleur RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl std::fmt::Display for Rgb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// Un palier DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DpiStage {
    /// DPI horizontal.
    pub x: u16,
    /// DPI vertical.
    pub y: u16,
    /// Couleur de l'indicateur DPI pour ce palier.
    pub color: Rgb,
}

impl DpiStage {
    /// Décode la réponse à `MOUSE / DPI_STAGE+n`.
    pub fn parse(p: &Packet) -> Self {
        Self {
            x: u16::from_le_bytes([p[5], p[6]]),
            y: u16::from_le_bytes([p[7], p[8]]),
            color: Rgb(p[9], p[10], p[11]),
        }
    }
}

/// Réglages DPI et capteur lus dans la souris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpiSettings {
    /// Masque des paliers activés (bit n = palier n).
    pub enabled_mask: u8,
    /// Palier courant.
    pub current: u8,
    /// Hauteur de décollage (valeur brute).
    pub lift: u8,
    /// Correction d'angle activée.
    pub snap: bool,
    /// Paliers 0 (sniper) à 5.
    pub stages: Vec<DpiStage>,
}

/// Lit l'identification du firmware.
pub fn read_firmware<T: Transport + ?Sized>(t: &mut T) -> Result<FirmwareInfo, Error> {
    let p = query(t, &get_request(field::IDENT, 0, 0))?;
    Ok(FirmwareInfo::parse(&p))
}

/// Lit les réglages DPI de la mémoire indiquée.
pub fn read_dpi<T: Transport + ?Sized>(t: &mut T, storage: Storage) -> Result<DpiSettings, Error> {
    let s = storage as u8;
    let byte4 = |t: &mut T, sub: u8| -> Result<u8, Error> {
        Ok(query(t, &get_request(field::MOUSE, sub, s))?[4])
    };
    let enabled_mask = byte4(t, mouse::DPI_MASK)?;
    let current = byte4(t, mouse::DPI_CURRENT)?;
    let lift = byte4(t, mouse::LIFT)?;
    let snap = byte4(t, mouse::SNAP)? != 0;
    let stages = (0..DPI_STAGES)
        .map(|i| {
            query(t, &get_request(field::MOUSE, mouse::DPI_STAGE + i, s))
                .map(|p| DpiStage::parse(&p))
        })
        .collect::<Result<_, _>>()?;
    Ok(DpiSettings {
        enabled_mask,
        current,
        lift,
        snap,
        stages,
    })
}

/// Lit un octet de réglage souris (`mouse::DPI_CURRENT`, `DPI_MASK`, `LIFT`, `SNAP`).
pub fn read_mouse_byte<T: Transport + ?Sized>(
    t: &mut T,
    sub: u8,
    storage: Storage,
) -> Result<u8, Error> {
    Ok(query(t, &get_request(field::MOUSE, sub, storage as u8))?[4])
}

/// Lit un palier DPI (0 = sniper).
pub fn read_dpi_stage<T: Transport + ?Sized>(
    t: &mut T,
    stage: u8,
    storage: Storage,
) -> Result<DpiStage, Error> {
    check_stage(stage)?;
    let p = query(
        t,
        &get_request(field::MOUSE, mouse::DPI_STAGE + stage, storage as u8),
    )?;
    Ok(DpiStage::parse(&p))
}

/// Change le palier DPI courant (**valeur active** : la mémoire interne n'est pas modifiée,
/// la souris revient à son palier enregistré au rebranchement).
/// Paquet : `07 13 02 00 n`. Aucune réponse attendue.
pub fn set_current_dpi_stage<T: Transport + ?Sized>(t: &mut T, stage: u8) -> Result<(), Error> {
    check_stage(stage)?;
    t.send(&set_request(
        field::MOUSE,
        mouse::DPI_CURRENT,
        Storage::Current,
        &[stage],
    ))
}

/// Change la valeur **active** d'un palier DPI (même remarque : rien n'est enregistré).
/// Paquet : `07 13 dN 00 F XL XH YL YH R G B`, F = 1 si X ≠ Y. Aucune réponse attendue.
pub fn set_current_dpi_stage_value<T: Transport + ?Sized>(
    t: &mut T,
    stage: u8,
    value: &DpiStage,
) -> Result<(), Error> {
    check_stage(stage)?;
    if !(100..=18_000).contains(&value.x) || !(100..=18_000).contains(&value.y) {
        return Err(Error::Invalid(format!("DPI {}×{}", value.x, value.y)));
    }
    let [xl, xh] = value.x.to_le_bytes();
    let [yl, yh] = value.y.to_le_bytes();
    let Rgb(r, g, b) = value.color;
    let independent = u8::from(value.x != value.y);
    t.send(&set_request(
        field::MOUSE,
        mouse::DPI_STAGE + stage,
        Storage::Current,
        &[independent, xl, xh, yl, yh, r, g, b],
    ))
}

/// Hauteur de décollage minimale (valeur brute).
pub const LIFT_MIN: u8 = 1;
/// Hauteur de décollage maximale (valeur brute).
pub const LIFT_MAX: u8 = 5;

/// Change le masque **actif** des paliers DPI 1 à 5 (bit n = palier n ; le bit 0, sniper,
/// est conservé tel quel). Paquet : `07 13 05 00 MM`. Aucune réponse.
pub fn set_current_dpi_mask<T: Transport + ?Sized>(t: &mut T, mask: u8) -> Result<(), Error> {
    if mask >> DPI_STAGES != 0 || mask & 0b11_1110 == 0 {
        return Err(Error::Invalid(format!("masque de paliers {mask:#04x}")));
    }
    t.send(&set_request(
        field::MOUSE,
        mouse::DPI_MASK,
        Storage::Current,
        &[mask],
    ))
}

/// Change la hauteur de décollage **active** (1 à 5). Paquet : `07 13 03 00 v`. Aucune réponse.
pub fn set_current_lift<T: Transport + ?Sized>(t: &mut T, lift: u8) -> Result<(), Error> {
    if !(LIFT_MIN..=LIFT_MAX).contains(&lift) {
        return Err(Error::Invalid(format!("lift {lift}")));
    }
    t.send(&set_request(
        field::MOUSE,
        mouse::LIFT,
        Storage::Current,
        &[lift],
    ))
}

/// Active ou non la correction d'angle (valeur **active**). Paquet : `07 13 04 00 v 05`
/// (octet `05` repris de ckb-next). Aucune réponse.
pub fn set_current_angle_snap<T: Transport + ?Sized>(t: &mut T, on: bool) -> Result<(), Error> {
    t.send(&set_request(
        field::MOUSE,
        mouse::SNAP,
        Storage::Current,
        &[u8::from(on), 0x05],
    ))
}

/// Intervalles d'interrogation USB acceptés (ms) : 1000, 500, 250 et 125 Hz.
pub const POLL_INTERVALS_MS: [u8; 4] = [1, 2, 4, 8];

/// Change l'intervalle d'interrogation USB. Paquet : `07 0a 00 00 ms`. Aucune réponse :
/// **la souris se déconnecte puis se reconnecte** (~1 s sans pointeur) avec le nouvel
/// intervalle, qui tient après la reconnexion (D47).
pub fn set_poll_interval<T: Transport + ?Sized>(t: &mut T, ms: u8) -> Result<(), Error> {
    if !POLL_INTERVALS_MS.contains(&ms) {
        return Err(Error::Invalid(format!("intervalle de polling {ms} ms")));
    }
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_SET;
    p[1] = field::POLL_INTERVAL;
    p[4] = ms;
    t.send(&p)
}

/// Qui traite les boutons DPI± et où vont les boutons non HID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonMode {
    /// Par défaut : le firmware gère DPI±, les latéraux émettent `KEY_1`…`KEY_EQUAL`.
    Hardware = 0x01,
    /// Le firmware ignore DPI±, qui arrivent avec les latéraux dans le rapport Corsair
    /// (`0x03`) de l'interface 0. Volatile : un rebranchement revient au mode matériel.
    Software = 0x02,
}

/// Change le mode des boutons. Paquet : `07 04 MM`. Aucune réponse.
/// Attention : `Hardware` remet **tous** les réglages actifs (paliers, valeurs, masque, lift,
/// snap) à ceux de la souris, même si elle y était déjà ; `Software` les conserve.
pub fn set_button_mode<T: Transport + ?Sized>(t: &mut T, mode: ButtonMode) -> Result<(), Error> {
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_SET;
    p[1] = field::BUTTON_MODE;
    p[2] = mode as u8;
    t.send(&p)
}

/// Destination d'un bouton en mode logiciel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Rapport HID standard (`BTN_*` sur le nœud du pointeur).
    Hid = 0x80,
    /// Rapport Corsair `0x03` (invisible pour le système, lu par ADDR).
    Corsair = 0x40,
}

/// Nombre de boutons du tableau de routage.
pub const ROUTED_BUTTONS: usize = 20;

/// Bits du rapport Corsair (et index − 1 du tableau de routage), ordre de ckb-next vérifié.
pub mod button_bit {
    /// Clic gauche.
    pub const LEFT: u8 = 0;
    /// Clic droit.
    pub const RIGHT: u8 = 1;
    /// Clic molette.
    pub const MIDDLE: u8 = 2;
    /// Précédent.
    pub const BACK: u8 = 3;
    /// Suivant.
    pub const FORWARD: u8 = 4;
    /// DPI +.
    pub const DPI_UP: u8 = 5;
    /// DPI −.
    pub const DPI_DOWN: u8 = 6;
    /// Bouton latéral 1 (les suivants : +1, jusqu'au 12).
    pub const SIDE_1: u8 = 8;
}

/// Routage par défaut observé : clics, précédent/suivant en HID, le reste en Corsair.
pub fn default_routing() -> [Route; ROUTED_BUTTONS] {
    let mut r = [Route::Corsair; ROUTED_BUTTONS];
    for b in [
        button_bit::LEFT,
        button_bit::RIGHT,
        button_bit::MIDDLE,
        button_bit::BACK,
        button_bit::FORWARD,
    ] {
        r[usize::from(b)] = Route::Hid;
    }
    r
}

/// Écrit le tableau de routage (mode logiciel). Paquet : `07 40 14 00` puis 20 paires
/// `(index 1…20, route)`. Les clics gauche et droit sont **toujours** envoyés en HID,
/// quel que soit `routes` : le pointeur reste utilisable.
pub fn set_button_routing<T: Transport + ?Sized>(
    t: &mut T,
    routes: &[Route; ROUTED_BUTTONS],
) -> Result<(), Error> {
    let mut data = [0u8; 2 * ROUTED_BUTTONS + 1];
    for (i, route) in routes.iter().enumerate() {
        let protected = i == usize::from(button_bit::LEFT) || i == usize::from(button_bit::RIGHT);
        data[2 * i + 1] = u8::try_from(i + 1).unwrap_or(u8::MAX);
        data[2 * i + 2] = if protected { Route::Hid } else { *route } as u8;
    }
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_SET;
    p[1] = field::BUTTON_ROUTING;
    p[2] = ROUTED_BUTTONS as u8;
    p[3..3 + data.len()].copy_from_slice(&data);
    t.send(&p)
}

/// Identifiant du rapport Corsair des boutons (interface 0, mode logiciel).
pub const REPORT_CORSAIR_BUTTONS: u8 = 0x03;

/// Boutons enfoncés d'un rapport Corsair : bit n = [`button_bit`] n. `None` pour un autre
/// rapport.
pub fn corsair_buttons(report: &[u8]) -> Option<u32> {
    match report {
        [REPORT_CORSAIR_BUTTONS, a, b, c, ..] => {
            Some(u32::from_le_bytes([*a, *b, *c, 0]) & ((1 << ROUTED_BUTTONS) - 1))
        }
        _ => None,
    }
}

fn check_stage(stage: u8) -> Result<(), Error> {
    if stage < DPI_STAGES {
        Ok(())
    } else {
        Err(Error::Invalid(format!("palier DPI {stage}")))
    }
}

/// Paquet d'écriture `07 field sub storage data…` (privé : seules les fonctions `set_*`
/// vérifiées l'utilisent).
fn set_request(field: u8, sub: u8, storage: Storage, data: &[u8]) -> Packet {
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_SET;
    p[1] = field;
    p[2] = sub;
    p[3] = storage as u8;
    p[4..4 + data.len()].copy_from_slice(data);
    p
}

/// Lit les couleurs stockées des zones (hors indicateur DPI).
pub fn read_hw_colors<T: Transport + ?Sized>(t: &mut T) -> Result<Vec<Rgb>, Error> {
    read_colors(t, Storage::Stored)
}

/// Lit les couleurs des zones avant, logo, molette et côté. `Current` = couleurs affichées
/// (elles changent sans cesse pendant un effet animé du profil).
pub fn read_colors<T: Transport + ?Sized>(t: &mut T, storage: Storage) -> Result<Vec<Rgb>, Error> {
    (0..HW_COLOR_ZONES)
        .map(|i| {
            let p = query(
                t,
                &get_request(field::MOUSE, mouse::HW_COLOR + i, storage as u8),
            )?;
            Ok(Rgb(p[4], p[5], p[6]))
        })
        .collect()
}

/// Affiche des couleurs (valeurs actives, volatiles). Paquet :
/// `07 22 n 01` + n × `(zone, R, G, B)` ; zones de [`led`]. Ne s'affiche qu'en mode
/// logiciel des boutons ([`ButtonMode::Software`]) ; en mode matériel,
/// un effet animé du profil écrase aussitôt les zones qu'il anime.
pub fn set_colors<T: Transport + ?Sized>(t: &mut T, zones: &[(u8, Rgb)]) -> Result<(), Error> {
    if zones.is_empty()
        || zones.len() > usize::from(led::COUNT)
        || zones.iter().any(|(z, _)| !(1..=led::COUNT).contains(z))
    {
        return Err(Error::Invalid(format!("zones de couleur : {zones:?}")));
    }
    let mut p = [0u8; PACKET_LEN];
    p[0] = CMD_SET;
    p[1] = field::COLORS;
    // `zones.len()` ≤ 5 : vérifié ci-dessus.
    p[2] = zones.len() as u8;
    p[3] = 0x01;
    for (i, (zone, Rgb(r, g, b))) in zones.iter().enumerate() {
        p[4 + i * 4..8 + i * 4].copy_from_slice(&[*zone, *r, *g, *b]);
    }
    t.send(&p)
}

/// Délai entre deux écritures en mémoire interne (repris de ckb-next : la souris peut être
/// débordée sans lui).
pub const STORED_WRITE_DELAY: Duration = Duration::from_millis(10);

/// Enregistre les couleurs des zones avant, logo, molette et côté (dans cet ordre) dans la
/// **mémoire interne** : la souris les garde sans le démon. Paquets `07 13 1N 01 R G B`
/// (ckb-next `savergb_mouse`), espacés de [`STORED_WRITE_DELAY`]. L'indicateur DPI n'a pas
/// de couleur enregistrée propre.
pub fn save_colors<T: Transport + ?Sized>(
    t: &mut T,
    colors: &[Rgb; HW_COLOR_ZONES as usize],
) -> Result<(), Error> {
    for (i, Rgb(r, g, b)) in (0u8..).zip(colors) {
        if i > 0 {
            std::thread::sleep(STORED_WRITE_DELAY);
        }
        t.send(&set_request(
            field::MOUSE,
            mouse::HW_COLOR + i,
            Storage::Stored,
            &[*r, *g, *b],
        ))?;
    }
    Ok(())
}

/// Lit le nom du profil ou du mode stocké dans la souris.
pub fn read_profile_name<T: Transport + ?Sized>(
    t: &mut T,
    entry: ProfileEntry,
) -> Result<String, Error> {
    let p = query(t, &get_request(field::PROFILE_NAME, 0x01, entry as u8))?;
    Ok(decode_utf16_name(&p[4..]))
}

/// Décode un nom UTF-16LE terminé par un zéro.
pub fn decode_utf16_name(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Souris simulée : répond à chaque requête par une réponse préparée.
    #[derive(Default)]
    struct Mock {
        sent: Vec<Packet>,
        replies: VecDeque<Option<Packet>>,
    }

    impl Transport for Mock {
        fn send(&mut self, packet: &Packet) -> Result<(), Error> {
            self.sent.push(*packet);
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, Error> {
            Ok(self.replies.pop_front().flatten())
        }
    }

    fn packet(bytes: &[u8]) -> Packet {
        let mut p = [0u8; PACKET_LEN];
        p[..bytes.len()].copy_from_slice(bytes);
        p
    }

    #[test]
    fn stored_colors_are_written_zone_by_zone() {
        let mut m = Mock::default();
        let c = [Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9), Rgb(10, 11, 12)];
        save_colors(&mut m, &c).unwrap();
        assert_eq!(m.sent.len(), 4);
        assert_eq!(&m.sent[0][..7], &[0x07, 0x13, 0x10, 0x01, 1, 2, 3]);
        assert_eq!(&m.sent[3][..7], &[0x07, 0x13, 0x13, 0x01, 10, 11, 12]);
    }

    #[test]
    fn dpi_writes_target_the_active_value_only() {
        let mut m = Mock {
            sent: Vec::new(),
            replies: VecDeque::new(),
        };
        set_current_dpi_stage(&mut m, 3).unwrap();
        let v = DpiStage {
            x: 800,
            y: 1600,
            color: Rgb(1, 2, 3),
        };
        set_current_dpi_stage_value(&mut m, 0, &v).unwrap();
        assert_eq!(&m.sent[0][..6], &[0x07, 0x13, 0x02, 0x00, 0x03, 0x00]);
        assert_eq!(
            &m.sent[1][..13],
            &[
                0x07, 0x13, 0xD0, 0x00, 0x01, 0x20, 0x03, 0x40, 0x06, 1, 2, 3, 0
            ]
        );
        // Refus sans rien envoyer.
        assert!(set_current_dpi_stage(&mut m, 6).is_err());
        let bad = DpiStage { x: 50, ..v };
        assert!(set_current_dpi_stage_value(&mut m, 1, &bad).is_err());
        assert_eq!(m.sent.len(), 2);
    }

    #[test]
    fn lighting_packets() {
        let mut m = Mock {
            sent: Vec::new(),
            replies: VecDeque::new(),
        };
        set_colors(
            &mut m,
            &[(led::FRONT, Rgb(1, 2, 3)), (led::SIDE, Rgb(4, 5, 6))],
        )
        .unwrap();
        assert_eq!(
            &m.sent[0][..13],
            &[0x07, 0x22, 0x02, 0x01, 1, 1, 2, 3, 5, 4, 5, 6, 0]
        );
        // Refus sans rien envoyer : liste vide, zone 0 ou inconnue, trop de zones.
        assert!(set_colors(&mut m, &[]).is_err());
        assert!(set_colors(&mut m, &[(0, Rgb(0, 0, 0))]).is_err());
        assert!(set_colors(&mut m, &[(6, Rgb(0, 0, 0))]).is_err());
        assert!(set_colors(&mut m, &[(1, Rgb(0, 0, 0)); 6]).is_err());
        assert_eq!(m.sent.len(), 1);
    }

    #[test]
    fn sensor_and_polling_packets() {
        let mut m = Mock {
            sent: Vec::new(),
            replies: VecDeque::new(),
        };
        set_current_dpi_mask(&mut m, 0b00_1110).unwrap();
        set_current_lift(&mut m, 2).unwrap();
        set_current_angle_snap(&mut m, true).unwrap();
        set_poll_interval(&mut m, 2).unwrap();
        assert_eq!(&m.sent[0][..6], &[0x07, 0x13, 0x05, 0x00, 0x0E, 0x00]);
        assert_eq!(&m.sent[1][..6], &[0x07, 0x13, 0x03, 0x00, 0x02, 0x00]);
        assert_eq!(&m.sent[2][..7], &[0x07, 0x13, 0x04, 0x00, 0x01, 0x05, 0x00]);
        assert_eq!(&m.sent[3][..6], &[0x07, 0x0A, 0x00, 0x00, 0x02, 0x00]);
        // Refus sans rien envoyer : aucun palier normal, bit hors plage, lift, intervalle.
        assert!(set_current_dpi_mask(&mut m, 0b00_0001).is_err());
        assert!(set_current_dpi_mask(&mut m, 0b100_0010).is_err());
        assert!(set_current_lift(&mut m, 0).is_err());
        assert!(set_current_lift(&mut m, 6).is_err());
        assert!(set_poll_interval(&mut m, 3).is_err());
        assert_eq!(m.sent.len(), 4);
    }

    #[test]
    fn button_mode_and_routing_packets() {
        let mut m = Mock {
            sent: Vec::new(),
            replies: VecDeque::new(),
        };
        set_button_mode(&mut m, ButtonMode::Software).unwrap();
        assert_eq!(&m.sent[0][..4], &[0x07, 0x04, 0x02, 0x00]);
        // Tout en Corsair demandé : les clics gauche et droit restent en HID.
        set_button_routing(&mut m, &[Route::Corsair; ROUTED_BUTTONS]).unwrap();
        let p = m.sent[1];
        assert_eq!(&p[..10], &[0x07, 0x40, 20, 0x00, 1, 0x80, 2, 0x80, 3, 0x40]);
        assert_eq!(&p[42..46], &[20, 0x40, 0, 0]);
        let d = default_routing();
        assert_eq!(d[usize::from(button_bit::MIDDLE)], Route::Hid);
        assert_eq!(d[usize::from(button_bit::DPI_UP)], Route::Corsair);
    }

    #[test]
    fn parses_corsair_button_reports() {
        // Relevés sur la souris : DPI+ (0x20), latéral 1 (octet 2, bit 0), clic molette (0x04).
        assert_eq!(corsair_buttons(&packet(&[0x03, 0x20])), Some(1 << 5));
        assert_eq!(corsair_buttons(&packet(&[0x03, 0x00, 0x01])), Some(1 << 8));
        assert_eq!(corsair_buttons(&packet(&[0x03, 0x04])), Some(1 << 2));
        assert_eq!(
            corsair_buttons(&packet(&[0x03, 0, 0, 0xFF])),
            Some(0x0F_0000)
        );
        assert_eq!(corsair_buttons(&packet(&[0x01, 0x20])), None);
        assert_eq!(corsair_buttons(&[0x03]), None);
    }

    #[test]
    fn get_request_layout() {
        let p = get_request(field::MOUSE, mouse::DPI_STAGE + 2, 1);
        assert_eq!(&p[..5], &[0x0E, 0x13, 0xD2, 0x01, 0x00]);
        assert!(p[4..].iter().all(|b| *b == 0));
    }

    #[test]
    fn parses_firmware_ident() {
        let p = packet(&[
            0x0E, 0x01, 0, 0, 0, 0, 0, 0, 0x20, 0x03, 0x05, 0x00, 0x1C, 0x1B, 0x8B, 0x1B, 0x01, 0,
            0, 0, 0xC1,
        ]);
        let fw = FirmwareInfo::parse(&p);
        assert_eq!(fw.firmware_string(), "3.20");
        assert_eq!(bcd_version(fw.bootloader), "0.05");
        assert_eq!((fw.vendor_id, fw.product_id), (0x1b1c, 0x1b8b));
        assert_eq!(fw.poll_rate_hz(), Some(1000));
        assert_eq!(fw.device_type, 0xC1);
    }

    #[test]
    fn parses_dpi_stage() {
        let p = packet(&[
            0x0E, 0x13, 0xD1, 0x01, 0x00, 0x20, 0x03, 0x20, 0x03, 0xFF, 0x00, 0x10,
        ]);
        assert_eq!(
            DpiStage::parse(&p),
            DpiStage {
                x: 800,
                y: 800,
                color: Rgb(0xFF, 0x00, 0x10)
            }
        );
    }

    #[test]
    fn query_skips_unrelated_packets() {
        let req = get_request(field::MOUSE, mouse::LIFT, 1);
        let mut m = Mock {
            sent: vec![],
            replies: VecDeque::from([
                Some(packet(&[0x03, 0x00])),                   // rapport de boutons
                Some(packet(&[0x0E, 0x13, 0x02, 0x01, 0x09])), // autre réponse
                Some(packet(&[0x0E, 0x13, 0x03, 0x01, 0x02])),
            ]),
        };
        let p = query(&mut m, &req).unwrap();
        assert_eq!(p[4], 0x02);
        assert_eq!(m.sent, vec![req]);
    }

    #[test]
    fn decodes_profile_name() {
        let p = packet(&[
            0x0E, 0x16, 0x01, 0x01, b'D', 0, b'e', 0, b'f', 0, 0, 0, b'x', 0,
        ]);
        assert_eq!(decode_utf16_name(&p[4..]), "Def");
        assert_eq!(decode_utf16_name(&[0, 0]), "");
    }

    #[test]
    fn query_times_out() {
        let mut m = Mock {
            sent: vec![],
            replies: VecDeque::from([None]),
        };
        let err = query(&mut m, &get_request(field::IDENT, 0, 0)).unwrap_err();
        assert!(matches!(err, Error::Timeout([0x0E, 0x01, 0, 0])));
    }

    #[test]
    fn only_read_requests_are_ever_sent() {
        // Garde-fou : la lecture complète n'envoie que des CMD_GET.
        let mut replies = VecDeque::new();
        for sub in [
            mouse::DPI_MASK,
            mouse::DPI_CURRENT,
            mouse::LIFT,
            mouse::SNAP,
        ] {
            replies.push_back(Some(packet(&[0x0E, 0x13, sub, 0x01, 0x01])));
        }
        for i in 0..DPI_STAGES {
            replies.push_back(Some(packet(&[0x0E, 0x13, mouse::DPI_STAGE + i, 0x01])));
        }
        let mut m = Mock {
            sent: vec![],
            replies,
        };
        let dpi = read_dpi(&mut m, Storage::Stored).unwrap();
        assert_eq!(dpi.stages.len(), 6);
        assert!(dpi.snap);
        assert!(m.sent.iter().all(|p| p[0] == CMD_GET));
    }
}

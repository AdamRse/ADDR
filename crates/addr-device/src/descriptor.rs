//! Décodage minimal des descripteurs de rapports HID.
//!
//! On n'interprète que ce qui sert à identifier le rôle d'une interface :
//! page d'usage de chaque collection « application », identifiants de rapports
//! et taille de chaque rapport (entrée, sortie, feature).

/// Direction d'un rapport HID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportKind {
    /// Rapport émis par la souris vers l'ordinateur.
    Input,
    /// Rapport envoyé par l'ordinateur à la souris.
    Output,
    /// Rapport de configuration (lu/écrit à la demande).
    Feature,
}

/// Un rapport HID décrit dans le descripteur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Identifiant du rapport (`None` si l'interface n'utilise pas d'identifiants).
    pub id: Option<u8>,
    /// Direction.
    pub kind: ReportKind,
    /// Page d'usage de la collection application qui contient le rapport.
    pub usage_page: u16,
    /// Usage de la collection application.
    pub usage: u16,
    /// Taille des données en octets (sans l'octet d'identifiant).
    pub size: usize,
}

impl Report {
    /// Vrai si la page d'usage est propriétaire (0xFF00–0xFFFF).
    pub fn is_vendor(&self) -> bool {
        self.usage_page >= 0xFF00
    }
}

/// Pages d'usage HID utiles.
pub mod usage_page {
    /// Generic Desktop (souris, clavier…).
    pub const GENERIC_DESKTOP: u16 = 0x01;
    /// Keyboard/Keypad.
    pub const KEYBOARD: u16 = 0x07;
    /// Boutons.
    pub const BUTTON: u16 = 0x09;
    /// Consumer (touches multimédia).
    pub const CONSUMER: u16 = 0x0C;
}

/// Erreur de décodage d'un descripteur.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DescriptorError {
    /// Le descripteur se termine au milieu d'un élément.
    #[error("descripteur HID tronqué à l'octet {0}")]
    Truncated(usize),
}

/// État « global » du parseur HID (pile non gérée : inutile pour nos souris).
#[derive(Default, Clone, Copy)]
struct Globals {
    usage_page: u16,
    report_id: Option<u8>,
    report_size: u32,
    report_count: u32,
}

/// Décode un descripteur et retourne la liste des rapports, fusionnés par
/// (identifiant, direction), avec leur taille totale en octets.
pub fn parse(desc: &[u8]) -> Result<Vec<Report>, DescriptorError> {
    let mut g = Globals::default();
    let mut local_usage: Option<u32> = None;
    let mut depth = 0u32;
    let mut app = (0u16, 0u16);
    // (id, kind, page, usage, bits)
    let mut acc: Vec<(Option<u8>, ReportKind, u16, u16, u32)> = Vec::new();

    let mut i = 0;
    while i < desc.len() {
        let prefix = desc[i];
        if prefix == 0xFE {
            // Élément long : rare, on le saute.
            let len = *desc.get(i + 1).ok_or(DescriptorError::Truncated(i))? as usize;
            i += 3 + len;
            continue;
        }
        let size = match prefix & 0x03 {
            3 => 4,
            n => n as usize,
        };
        let end = i + 1 + size;
        let data = desc.get(i + 1..end).ok_or(DescriptorError::Truncated(i))?;
        let value = data
            .iter()
            .rev()
            .fold(0u32, |acc, b| (acc << 8) | u32::from(*b));
        let tag = prefix & 0xFC;
        match tag {
            // Main : Input, Output, Feature
            0x80 | 0x90 | 0xB0 => {
                let kind = match tag {
                    0x80 => ReportKind::Input,
                    0x90 => ReportKind::Output,
                    _ => ReportKind::Feature,
                };
                let bits = g.report_size * g.report_count;
                match acc.iter_mut().find(|r| r.0 == g.report_id && r.1 == kind) {
                    Some(r) => r.4 += bits,
                    None => acc.push((g.report_id, kind, app.0, app.1, bits)),
                }
            }
            // Main : Collection
            0xA0 => {
                if depth == 0 {
                    // Collection application : usage page + usage courants.
                    app = (g.usage_page, local_usage.map_or(0, |u| (u & 0xFFFF) as u16));
                }
                depth += 1;
            }
            // Main : End Collection
            0xC0 => depth = depth.saturating_sub(1),
            // Global
            0x04 => g.usage_page = value as u16,
            0x74 => g.report_size = value,
            0x84 => g.report_id = Some(value as u8),
            0x94 => g.report_count = value,
            // Local : Usage
            0x08 => local_usage = Some(value),
            _ => {}
        }
        // Les éléments locaux sont réinitialisés après chaque élément Main.
        if prefix & 0x0C == 0x00 {
            local_usage = None;
        }
        i = end;
    }

    Ok(acc
        .into_iter()
        .map(|(id, kind, usage_page, usage, bits)| Report {
            id,
            kind,
            usage_page,
            usage,
            size: bits.div_ceil(8) as usize,
        })
        .collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Interface 0 de la Scimitar RGB Elite (fw 3.20), lue dans sysfs.
    pub(crate) const SCIMITAR_IF0: &[u8] = &[
        0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19,
        0x01, 0x29, 0x20, 0x15, 0x00, 0x25, 0x01, 0x95, 0x20, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01,
        0x09, 0x30, 0x09, 0x31, 0x16, 0x01, 0x80, 0x26, 0xff, 0x7f, 0x75, 0x10, 0x95, 0x02, 0x81,
        0x06, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xc0, 0xc0,
        0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x02, 0x05, 0x0c, 0x19, 0x00, 0x2a, 0x3c, 0x02,
        0x15, 0x00, 0x26, 0xff, 0x0f, 0x75, 0x10, 0x95, 0x02, 0x81, 0x00, 0xc0, 0x06, 0xc1, 0xff,
        0x09, 0x02, 0xa1, 0x01, 0x85, 0x03, 0x15, 0x00, 0x26, 0xff, 0x00, 0x09, 0x02, 0x95, 0x3f,
        0x75, 0x08, 0x81, 0x02, 0xc0, 0x06, 0xc2, 0xff, 0x09, 0x03, 0xa1, 0x01, 0x85, 0x0e, 0x15,
        0x00, 0x26, 0xff, 0x00, 0x95, 0x3f, 0x75, 0x08, 0x09, 0x03, 0x81, 0x02, 0xc0, 0x05, 0x01,
        0x09, 0x06, 0xa1, 0x01, 0x85, 0x10, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25,
        0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x19, 0x00, 0x29, 0x97, 0x15, 0x00, 0x25, 0x01,
        0x75, 0x01, 0x95, 0x98, 0x81, 0x02, 0xc0,
    ];

    /// Interface 1 de la Scimitar RGB Elite (fw 3.20), lue dans sysfs.
    pub(crate) const SCIMITAR_IF1: &[u8] = &[
        0x06, 0xc2, 0xff, 0x09, 0x04, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x95, 0x40, 0x75,
        0x08, 0x09, 0x02, 0xb1, 0x02, 0x09, 0x02, 0x81, 0x02, 0x09, 0x04, 0x91, 0x02, 0xc0,
    ];

    #[test]
    fn interface0_reports() {
        let r = parse(SCIMITAR_IF0).unwrap();
        let summary: Vec<_> = r
            .iter()
            .map(|r| (r.id, r.kind, r.usage_page, r.usage, r.size))
            .collect();
        assert_eq!(
            summary,
            vec![
                // Souris : 32 boutons (4 o) + X/Y 16 bits (4 o) + molette (1 o).
                (Some(1), ReportKind::Input, 0x01, 0x02, 9),
                (Some(2), ReportKind::Input, 0x0C, 0x01, 4),
                (Some(3), ReportKind::Input, 0xFFC1, 0x02, 63),
                (Some(0x0E), ReportKind::Input, 0xFFC2, 0x03, 63),
                // Clavier NKRO : 8 modificateurs + 152 touches = 20 o.
                (Some(0x10), ReportKind::Input, 0x01, 0x06, 20),
            ]
        );
    }

    #[test]
    fn interface1_is_vendor_command_channel() {
        let r = parse(SCIMITAR_IF1).unwrap();
        assert_eq!(r.len(), 3);
        assert!(
            r.iter()
                .all(|r| r.id.is_none() && r.is_vendor() && r.size == 64)
        );
        assert!(r.iter().any(|r| r.kind == ReportKind::Output));
    }

    /// Interfaces 1 et 2 de la Scimitar RGB Elite 1be3 (Bragi), relevées sur la souris.
    const BRAGI_IF1: &[u8] = &[
        0x06, 0x42, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95,
        0x80, 0x09, 0x01, 0x81, 0x02, 0x95, 0x80, 0x09, 0x01, 0x91, 0x02, 0xc0,
    ];
    const BRAGI_IF2: &[u8] = &[
        0x06, 0x42, 0xff, 0x09, 0x02, 0xa1, 0x01, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95,
        0x40, 0x09, 0x02, 0x81, 0x02, 0xc0,
    ];

    #[test]
    fn bragi_interfaces_are_vendor_without_id() {
        let cmd = parse(BRAGI_IF1).unwrap();
        assert!(
            cmd.iter()
                .all(|r| r.id.is_none() && r.is_vendor() && r.size == 128)
        );
        assert!(cmd.iter().any(|r| r.kind == ReportKind::Output));
        let buttons = parse(BRAGI_IF2).unwrap();
        assert_eq!(buttons.len(), 1);
        assert_eq!((buttons[0].kind, buttons[0].size), (ReportKind::Input, 64));
    }

    #[test]
    fn truncated_descriptor_is_an_error() {
        assert_eq!(parse(&[0x05]), Err(DescriptorError::Truncated(0)));
    }
}

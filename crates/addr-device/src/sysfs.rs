//! Détection des souris via sysfs (`/sys/class/hidraw`).
//!
//! Lecture directe de quelques fichiers texte : pas d'énumération USB,
//! pas d'ouverture de périphérique, pas de droits particuliers.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::descriptor::{self, Report};

/// Racine sysfs par défaut.
pub const SYSFS_ROOT: &str = "/sys";

/// Identité HID lue dans un fichier `uevent`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HidUevent {
    /// Type de bus (3 = USB).
    pub bus: u16,
    /// Identifiant fabricant USB.
    pub vendor_id: u16,
    /// Identifiant produit USB.
    pub product_id: u16,
    /// Nom annoncé par le périphérique.
    pub name: String,
    /// Chemin physique (port USB + interface).
    pub phys: String,
    /// Identifiant unique (numéro de série).
    pub uniq: String,
    /// Pilote noyau lié (`hid-generic`…).
    pub driver: String,
}

/// Lit le contenu d'un fichier `uevent` HID. Retourne `None` si `HID_ID` est absent ou invalide.
pub fn parse_uevent(text: &str) -> Option<HidUevent> {
    let mut ev = HidUevent::default();
    let mut has_id = false;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "HID_ID" => {
                // Format : BBBB:VVVVVVVV:PPPPPPPP (hexadécimal).
                let mut parts = value.split(':');
                let bus = u16::from_str_radix(parts.next()?, 16).ok()?;
                let vid = u32::from_str_radix(parts.next()?, 16).ok()?;
                let pid = u32::from_str_radix(parts.next()?, 16).ok()?;
                ev.bus = bus;
                ev.vendor_id = u16::try_from(vid).ok()?;
                ev.product_id = u16::try_from(pid).ok()?;
                has_id = true;
            }
            "HID_NAME" => ev.name = value.to_owned(),
            "HID_PHYS" => ev.phys = value.to_owned(),
            "HID_UNIQ" => ev.uniq = value.to_owned(),
            "DRIVER" => ev.driver = value.to_owned(),
            _ => {}
        }
    }
    has_id.then_some(ev)
}

/// Un nœud `/dev/hidrawN` appartenant à la souris.
#[derive(Debug, Clone)]
pub struct HidrawNode {
    /// Nom du nœud (`hidraw1`).
    pub name: String,
    /// Chemin du périphérique (`/dev/hidraw1`).
    pub dev_path: PathBuf,
    /// Numéro d'interface USB (`bInterfaceNumber`).
    pub interface: Option<u8>,
    /// Identité HID.
    pub uevent: HidUevent,
    /// Rapports décrits par le descripteur HID.
    pub reports: Vec<Report>,
    /// Nœuds evdev (`/dev/input/eventN`) créés par le noyau pour cette interface.
    pub event_nodes: Vec<EventNode>,
}

/// Un nœud evdev associé à une interface HID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventNode {
    /// Chemin du périphérique (`/dev/input/event5`).
    pub dev_path: PathBuf,
    /// Nom donné par le noyau (« … Keyboard », « … Consumer Control »).
    pub name: String,
}

/// Informations USB communes aux interfaces d'une souris.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsbInfo {
    /// Fabricant.
    pub manufacturer: String,
    /// Produit.
    pub product: String,
    /// Numéro de série.
    pub serial: String,
    /// Version matérielle `bcdDevice` (ex. `0320` = firmware 3.20 sur cette souris).
    pub bcd_device: String,
    /// Vitesse du lien en Mb/s.
    pub speed: String,
    /// Bus USB et numéro de périphérique (`001:004`).
    pub bus_dev: String,
}

/// Une souris détectée, avec toutes ses interfaces hidraw.
#[derive(Debug, Clone)]
pub struct DetectedDevice {
    /// Modèle reconnu.
    pub model: crate::Model,
    /// Infos USB.
    pub usb: UsbInfo,
    /// Nœuds hidraw, triés par numéro d'interface.
    pub hidraw: Vec<HidrawNode>,
}

impl DetectedDevice {
    /// Interface où arrivent les réponses aux commandes : rapport `0x0E` de l'interface 0
    /// (NXP) ou interface de commande elle-même (Bragi).
    pub fn reply_node(&self) -> Option<&HidrawNode> {
        match self.model.protocol {
            crate::Protocol::Nxp => self.response_node(crate::nxp::CMD_GET),
            crate::Protocol::Bragi => self.command_node(),
        }
    }

    /// Interface des boutons en mode logiciel : rapport Corsair `0x03` de l'interface 0
    /// (NXP), ou interface propriétaire d'entrée seule (Bragi, interface 2).
    pub fn buttons_node(&self) -> Option<&HidrawNode> {
        match self.model.protocol {
            crate::Protocol::Nxp => self.response_node(crate::nxp::CMD_GET),
            crate::Protocol::Bragi => self.hidraw.iter().find(|n| {
                n.reports
                    .iter()
                    .all(|r| r.kind == descriptor::ReportKind::Input && r.is_vendor())
                    && !n.reports.is_empty()
            }),
        }
    }

    /// Rôle d'un nœud hidraw de la souris, pour le diagnostic (`addr probe`).
    pub fn node_role(&self, node: &HidrawNode) -> &'static str {
        let is = |other: Option<&HidrawNode>| other.is_some_and(|o| o.name == node.name);
        match self.model.protocol {
            _ if is(self.command_node()) => "envoi des commandes",
            crate::Protocol::Bragi if is(self.buttons_node()) => "boutons (mode logiciel)",
            crate::Protocol::Bragi => "entrées",
            crate::Protocol::Nxp => "entrées + réponses",
        }
    }

    /// Interface de commande : rapports propriétaires de 64 octets, sans identifiant, avec une sortie.
    pub fn command_node(&self) -> Option<&HidrawNode> {
        self.hidraw.iter().find(|n| {
            n.reports.iter().any(|r| {
                r.kind == descriptor::ReportKind::Output && r.is_vendor() && r.id.is_none()
            })
        })
    }

    /// Interface qui reçoit les réponses : rapport d'entrée propriétaire d'identifiant
    /// `report_id` (0x0E = `CMD_GET` sur le protocole NXP, sur l'interface 0).
    pub fn response_node(&self, report_id: u8) -> Option<&HidrawNode> {
        self.hidraw.iter().find(|n| {
            n.reports.iter().any(|r| {
                r.kind == descriptor::ReportKind::Input && r.is_vendor() && r.id == Some(report_id)
            })
        })
    }

    /// Tous les nœuds evdev de la souris.
    pub fn event_nodes(&self) -> impl Iterator<Item = &EventNode> {
        self.hidraw.iter().flat_map(|n| n.event_nodes.iter())
    }

    /// Nœud evdev « … Keyboard » : celui des boutons latéraux (`KEY_1`…`KEY_EQUAL`),
    /// distinct du pointeur, que le remap logiciel pourra grab.
    pub fn keyboard_node(&self) -> Option<&EventNode> {
        self.event_nodes().find(|e| e.name.ends_with("Keyboard"))
    }
}

impl EventNode {
    /// Nom noyau du nœud (`event28`), utilisé par udev.
    pub fn sysname(&self) -> Option<&str> {
        self.dev_path.file_name().and_then(|f| f.to_str())
    }
}

/// Cherche les souris `vendor_id:product_id` sous `root` (normalement `/sys`).
/// Les nœuds hidraw sont regroupés par périphérique USB (une entrée par souris branchée).
pub fn find(root: &Path, vendor_id: u16, product_id: u16) -> io::Result<Vec<DetectedDevice>> {
    let Some(model) = crate::model(vendor_id, product_id) else {
        return Ok(Vec::new());
    };
    let class = root.join("class/hidraw");
    let entries = match fs::read_dir(&class) {
        Ok(e) => e,
        // Pas de hidraw du tout : aucune souris.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };

    // (chemin du périphérique USB, nœud)
    let mut found: Vec<(PathBuf, HidrawNode)> = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let dev_dir = entry.path().join("device");
        let Ok(text) = fs::read_to_string(dev_dir.join("uevent")) else {
            continue;
        };
        let Some(uevent) = parse_uevent(&text) else {
            continue;
        };
        if uevent.vendor_id != vendor_id || uevent.product_id != product_id {
            continue;
        }
        // device -> .../1-6.1:1.0/0003:1B1C:1B8B.0006 ; parent = interface USB.
        let hid_dir = fs::canonicalize(&dev_dir)?;
        let iface_dir = hid_dir.parent().map(Path::to_path_buf).unwrap_or_default();
        let usb_dir = iface_dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let interface = read_trim(&iface_dir.join("bInterfaceNumber"))
            .and_then(|s| u8::from_str_radix(&s, 16).ok());
        let reports = fs::read(dev_dir.join("report_descriptor"))
            .ok()
            .and_then(|d| descriptor::parse(&d).ok())
            .unwrap_or_default();
        let event_nodes = event_nodes(&hid_dir.join("input"));
        found.push((
            usb_dir,
            HidrawNode {
                dev_path: PathBuf::from("/dev").join(&name),
                name,
                interface,
                uevent,
                reports,
                event_nodes,
            },
        ));
    }

    let mut devices: Vec<(PathBuf, DetectedDevice)> = Vec::new();
    for (usb_dir, node) in found {
        match devices.iter_mut().find(|(d, _)| *d == usb_dir) {
            Some((_, dev)) => dev.hidraw.push(node),
            None => {
                let usb = usb_info(&usb_dir);
                devices.push((
                    usb_dir,
                    DetectedDevice {
                        model: *model,
                        usb,
                        hidraw: vec![node],
                    },
                ));
            }
        }
    }
    let mut devices: Vec<DetectedDevice> = devices.into_iter().map(|(_, d)| d).collect();
    for d in &mut devices {
        d.hidraw.sort_by_key(|n| n.interface);
    }
    Ok(devices)
}

/// Liste les nœuds `eventN` sous `<hid>/input/inputM/`.
fn event_nodes(input_dir: &Path) -> Vec<EventNode> {
    let Ok(inputs) = fs::read_dir(input_dir) else {
        return Vec::new();
    };
    let mut nodes = Vec::new();
    for input in inputs.flatten() {
        let name = read_trim(&input.path().join("name")).unwrap_or_default();
        let Ok(children) = fs::read_dir(input.path()) else {
            continue;
        };
        for child in children.flatten() {
            let child_name = child.file_name().to_string_lossy().into_owned();
            if child_name.starts_with("event") {
                nodes.push(EventNode {
                    dev_path: PathBuf::from("/dev/input").join(&child_name),
                    name: name.clone(),
                });
            }
        }
    }
    // Tri numérique (event5 avant event27).
    nodes.sort_by_key(|n| {
        n.dev_path
            .file_name()
            .and_then(|f| f.to_str())
            .and_then(|f| f.trim_start_matches("event").parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    });
    nodes
}

fn usb_info(usb_dir: &Path) -> UsbInfo {
    let get = |f: &str| read_trim(&usb_dir.join(f)).unwrap_or_default();
    let bus = get("busnum");
    let dev = get("devnum");
    UsbInfo {
        manufacturer: get("manufacturer"),
        product: get("product"),
        serial: get("serial"),
        bcd_device: get("bcdDevice"),
        speed: get("speed"),
        bus_dev: match (bus.parse::<u16>(), dev.parse::<u16>()) {
            (Ok(b), Ok(d)) => format!("{b:03}:{d:03}"),
            _ => String::new(),
        },
    }
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const UEVENT: &str = "DRIVER=hid-generic\n\
        HID_ID=0003:00001B1C:00001B8B\n\
        HID_NAME=Corsair CORSAIR SCIMITAR RGB ELITE Gaming Mouse\n\
        HID_PHYS=usb-0000:00:14.0-6.1/input1\n\
        HID_UNIQ=1802B030AFADA0A2626D46A6F5001C00\n\
        MODALIAS=hid:b0003g0001v00001B1Cp00001B8B\n";

    #[test]
    fn parses_hid_uevent() {
        let ev = parse_uevent(UEVENT).unwrap();
        assert_eq!(ev.bus, 3);
        assert_eq!(ev.vendor_id, 0x1b1c);
        assert_eq!(ev.product_id, 0x1b8b);
        assert_eq!(ev.driver, "hid-generic");
        assert!(ev.phys.ends_with("/input1"));
    }

    #[test]
    fn uevent_without_hid_id_is_ignored() {
        assert_eq!(parse_uevent("DRIVER=foo\nHID_NAME=bar\n"), None);
        assert_eq!(parse_uevent("HID_ID=zz:1:2\n"), None);
    }

    /// Construit un faux sysfs avec la structure réelle de la Scimitar Elite.
    fn fake_sysfs() -> PathBuf {
        let root = std::env::temp_dir().join(format!("addr-sysfs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let usb = root.join("devices/usb1/1-6");
        for (n, iface, desc) in [
            (0u8, "1-6:1.0", crate::descriptor::tests::SCIMITAR_IF0),
            (1u8, "1-6:1.1", crate::descriptor::tests::SCIMITAR_IF1),
        ] {
            let iface_dir = usb.join(iface);
            let hid = iface_dir.join(format!("0003:1B1C:1B8B.000{n}"));
            fs::create_dir_all(&hid).unwrap();
            fs::write(iface_dir.join("bInterfaceNumber"), format!("0{n}\n")).unwrap();
            fs::write(hid.join("uevent"), UEVENT).unwrap();
            fs::write(hid.join("report_descriptor"), desc).unwrap();
            if n == 0 {
                for (input, event, name) in [
                    ("input30", "event5", "Mouse"),
                    ("input34", "event28", "Mouse Keyboard"),
                ] {
                    let d = hid.join("input").join(input);
                    fs::create_dir_all(d.join(event)).unwrap();
                    fs::write(d.join("name"), format!("{name}\n")).unwrap();
                }
            }
            let class = root.join(format!("class/hidraw/hidraw{n}"));
            fs::create_dir_all(&class).unwrap();
            std::os::unix::fs::symlink(&hid, class.join("device")).unwrap();
        }
        fs::write(usb.join("product"), "SCIMITAR\n").unwrap();
        fs::write(usb.join("bcdDevice"), "0320\n").unwrap();
        fs::write(usb.join("busnum"), "1\n").unwrap();
        fs::write(usb.join("devnum"), "4\n").unwrap();
        root
    }

    #[test]
    fn finds_device_in_fake_sysfs() {
        let root = fake_sysfs();
        let devices = find(&root, 0x1b1c, 0x1b8b).unwrap();
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.usb.bcd_device, "0320");
        assert_eq!(d.usb.bus_dev, "001:004");
        assert_eq!(d.hidraw.len(), 2);
        assert_eq!(d.hidraw[0].interface, Some(0));
        let cmd = d.command_node().unwrap();
        assert_eq!(cmd.dev_path, PathBuf::from("/dev/hidraw1"));
        let resp = d.response_node(0x0E).unwrap();
        assert_eq!(resp.dev_path, PathBuf::from("/dev/hidraw0"));
        let events: Vec<_> = d.event_nodes().map(|e| e.dev_path.clone()).collect();
        assert_eq!(
            events,
            vec![
                PathBuf::from("/dev/input/event5"),
                PathBuf::from("/dev/input/event28")
            ]
        );
        let kbd = d.keyboard_node().unwrap();
        assert_eq!(kbd.dev_path, PathBuf::from("/dev/input/event28"));
        assert_eq!(kbd.sysname(), Some("event28"));
        assert!(find(&root, 0x1b1c, 0x0000).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_sysfs_means_no_device() {
        let devices = find(Path::new("/nonexistent-addr"), 0x1b1c, 0x1b8b).unwrap();
        assert!(devices.is_empty());
    }
}

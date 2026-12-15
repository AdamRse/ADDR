//! Transport hidraw réel, via `hidapi` (backend Linux natif, sans libusb).
//!
//! Ouverture directe par chemin (`/dev/hidrawN`) : aucune énumération.
//! Sur la Scimitar Elite, les commandes partent sur l'interface 1 et les réponses
//! reviennent sur l'interface 0 (rapport d'entrée 0x0E), mêlées aux rapports souris.

use std::path::Path;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::bragi;
use crate::mouse::Drain;
use crate::nxp::{self, Error, PACKET_LEN, Packet, Transport};
use crate::sysfs::DetectedDevice;

/// Nombre maximal de paquets jetés à l'ouverture (borne la purge si la souris bouge).
const DRAIN_MAX: usize = 256;

/// Canal de commande ouvert (une interface d'envoi, une interface de réponse).
pub struct HidrawTransport {
    out: HidDevice,
    inp: HidDevice,
}

impl HidrawTransport {
    /// Ouvre les nœuds hidraw d'envoi et de réponse (droits fournis par la règle udev `uaccess`).
    pub fn open(command: &Path, response: &Path) -> Result<Self, Error> {
        // On connaît déjà les chemins (sysfs) : pas d'énumération des périphériques HID.
        HidApi::disable_device_discovery();
        let api = HidApi::new().map_err(io)?;
        let out = open_path(&api, command)?;
        let inp = open_path(&api, response)?;
        let t = Self { out, inp };
        t.drain()?;
        Ok(t)
    }

    /// Ouvre le canal de commande d'une souris NXP détectée.
    pub fn open_device(device: &DetectedDevice) -> Result<Self, Error> {
        let (Some(cmd), Some(resp)) = (device.command_node(), device.response_node(nxp::CMD_GET))
        else {
            return Err(Error::MissingInterface);
        };
        Self::open(&cmd.dev_path, &resp.dev_path)
    }

    /// Vide les paquets en attente sans bloquer (à faire avant de réutiliser un canal
    /// resté ouvert : les rapports souris s'y accumulent).
    pub fn drain(&self) -> Result<(), Error> {
        let mut buf = [0u8; PACKET_LEN];
        for _ in 0..DRAIN_MAX {
            if self.inp.read_timeout(&mut buf, 0).map_err(io)? == 0 {
                break;
            }
        }
        Ok(())
    }
}

fn open_path(api: &HidApi, path: &Path) -> Result<HidDevice, Error> {
    let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|e| Error::Io(e.to_string()))?;
    api.open_path(&c_path).map_err(|e| {
        Error::Io(format!(
            "{} : {e} (règle udev installée ? voir README)",
            path.display()
        ))
    })
}

impl Transport for HidrawTransport {
    fn send(&mut self, packet: &Packet) -> Result<(), Error> {
        // Octet 0 = identifiant de rapport ; l'interface de commande n'en utilise pas → 0.
        let mut buf = [0u8; PACKET_LEN + 1];
        buf[1..].copy_from_slice(packet);
        self.out.write(&buf).map_err(io)?;
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Packet>, Error> {
        // Les rapports numérotés arrivent avec leur identifiant en octet 0 (0x0E pour une réponse).
        let mut buf = [0u8; PACKET_LEN];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        let n = self.inp.read_timeout(&mut buf, ms).map_err(io)?;
        // 0 octet = délai écoulé. Un paquet court est complété par des zéros.
        Ok((n > 0).then_some(buf))
    }
}

impl Drain for HidrawTransport {
    fn drain(&mut self) -> Result<(), Error> {
        HidrawTransport::drain(self)
    }
}

impl Drain for BragiHidraw {
    fn drain(&mut self) -> Result<(), Error> {
        BragiHidraw::drain(self)
    }
}

fn io(e: hidapi::HidError) -> Error {
    Error::Io(e.to_string())
}

/// Canal de commande Bragi : envoi et réponse sur la même interface (interface 1).
pub struct BragiHidraw {
    dev: HidDevice,
}

impl BragiHidraw {
    /// Ouvre le nœud hidraw de commande (droits fournis par la règle udev `uaccess`).
    pub fn open(command: &Path) -> Result<Self, Error> {
        HidApi::disable_device_discovery();
        let api = HidApi::new().map_err(io)?;
        let t = Self {
            dev: open_path(&api, command)?,
        };
        t.drain()?;
        Ok(t)
    }

    /// Ouvre le canal de commande d'une souris Bragi détectée.
    pub fn open_device(device: &DetectedDevice) -> Result<Self, Error> {
        let cmd = device.command_node().ok_or(Error::MissingInterface)?;
        Self::open(&cmd.dev_path)
    }

    /// Vide les paquets en attente sans bloquer (à faire avant de réutiliser le canal).
    pub fn drain(&self) -> Result<(), Error> {
        let mut buf = [0u8; bragi::PACKET_LEN];
        for _ in 0..DRAIN_MAX {
            if self.dev.read_timeout(&mut buf, 0).map_err(io)? == 0 {
                break;
            }
        }
        Ok(())
    }
}

impl bragi::Transport for BragiHidraw {
    fn send(&mut self, packet: &bragi::Packet) -> Result<(), Error> {
        // Octet 0 = identifiant de rapport (aucun sur cette interface).
        let mut buf = [0u8; bragi::PACKET_LEN + 1];
        buf[1..].copy_from_slice(packet);
        self.dev.write(&buf).map_err(io)?;
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<bragi::Packet>, Error> {
        let mut buf = [0u8; bragi::PACKET_LEN];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        let n = self.dev.read_timeout(&mut buf, ms).map_err(io)?;
        Ok((n > 0).then_some(buf))
    }
}

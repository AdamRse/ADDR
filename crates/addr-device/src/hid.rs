//! Transport hidraw réel, via `hidapi` (backend Linux natif, sans libusb).
//!
//! Ouverture directe par chemin (`/dev/hidrawN`) : aucune énumération.

use std::path::Path;
use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::nxp::{Error, PACKET_LEN, Packet, Transport};

/// Interface de commande ouverte.
pub struct HidrawTransport {
    dev: HidDevice,
}

impl HidrawTransport {
    /// Ouvre le nœud hidraw donné (droits fournis par la règle udev `uaccess`).
    pub fn open(path: &Path) -> Result<Self, Error> {
        // On connaît déjà le chemin (sysfs) : pas d'énumération des périphériques HID.
        HidApi::disable_device_discovery();
        let api = HidApi::new().map_err(io)?;
        let c_path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|e| Error::Io(e.to_string()))?;
        let dev = api.open_path(&c_path).map_err(|e| {
            Error::Io(format!(
                "{} : {e} (règle udev installée ? voir README)",
                path.display()
            ))
        })?;
        let mut t = Self { dev };
        t.drain()?;
        Ok(t)
    }

    /// Vide les paquets en attente (réponses anciennes) sans bloquer.
    fn drain(&mut self) -> Result<(), Error> {
        let mut buf = [0u8; PACKET_LEN];
        while self.dev.read_timeout(&mut buf, 0).map_err(io)? > 0 {}
        Ok(())
    }
}

impl Transport for HidrawTransport {
    fn send(&mut self, packet: &Packet) -> Result<(), Error> {
        // Octet 0 = identifiant de rapport ; l'interface n'en utilise pas → 0.
        let mut buf = [0u8; PACKET_LEN + 1];
        buf[1..].copy_from_slice(packet);
        self.dev.write(&buf).map_err(io)?;
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Packet>, Error> {
        let mut buf = [0u8; PACKET_LEN];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        let n = self.dev.read_timeout(&mut buf, ms).map_err(io)?;
        // 0 octet = délai écoulé. Un paquet court est complété par des zéros.
        Ok((n > 0).then_some(buf))
    }
}

fn io(e: hidapi::HidError) -> Error {
    Error::Io(e.to_string())
}

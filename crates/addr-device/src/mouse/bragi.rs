//! [`Mouse`] sur le protocole Bragi (Scimitar RGB Elite 1be3).

use addr_core::{RgbSettings, Zone};

use super::{DpiReading, Mouse};
use crate::bragi::{self, Transport};
use crate::nxp::{Error, Rgb, Storage};

/// Souris Bragi sur un canal de commande (hidraw réel ou simulation).
pub struct Bragi<T>(pub T);

impl<T: Transport> Mouse for Bragi<T> {
    fn poll_interval_ms(&mut self) -> Result<u8, Error> {
        Ok(bragi::read_info(&mut self.0)?.poll_interval_ms)
    }

    fn set_poll_interval(&mut self, ms: u8) -> Result<bool, Error> {
        bragi::set_poll_interval(&mut self.0, ms)?;
        Ok(false)
    }

    fn dpi(&mut self) -> Result<DpiReading, Error> {
        let (x, y) = bragi::read_dpi(&mut self.0)?;
        let angle_snap = bragi::read_angle_snap(&mut self.0)?;
        let software = bragi::read_mode(&mut self.0)? == bragi::Mode::Software;
        Ok(DpiReading::Current {
            x,
            y,
            angle_snap,
            software,
        })
    }

    /// Couleurs illisibles sur ce modèle.
    fn colors(&mut self, _: Storage) -> Result<Vec<(Zone, Rgb)>, Error> {
        Err(Error::Unsupported)
    }

    /// Couleurs enregistrées illisibles sur ce modèle.
    fn stored_lighting(&mut self) -> Result<RgbSettings, Error> {
        Err(Error::Unsupported)
    }

    /// Couleurs non enregistrables sur ce modèle.
    fn save_lighting(&mut self, _: &RgbSettings) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    fn probe(&mut self) -> Vec<String> {
        probe(&mut self.0)
    }
}

/// Lectures seules de diagnostic.
fn probe<T: Transport + ?Sized>(t: &mut T) -> Vec<String> {
    let mut out = Vec::new();
    match bragi::read_info(t) {
        Ok(info) => {
            out.push(format!(
                "  Firmware   : {} · bootloader {} (protocole Bragi)",
                info.firmware, info.bootloader
            ));
            match info.poll_rate_hz() {
                Some(hz) => out.push(format!("  Polling    : {hz} Hz")),
                None => out.push("  Polling    : inconnu".to_owned()),
            }
        }
        Err(e) => {
            out.push(format!("  Firmware   : {e}"));
            return out;
        }
    }
    let mode = match bragi::read_mode(t) {
        Ok(bragi::Mode::Hardware) => "matériel (profil de la souris)".to_owned(),
        Ok(bragi::Mode::Software) => "logiciel (piloté par ADDR)".to_owned(),
        Err(e) => e.to_string(),
    };
    out.push(format!("  Mode       : {mode}"));
    match bragi::read_dpi(t) {
        Ok((x, y)) => out.push(format!(
            "  DPI        : {x} x {y} (courant ; paliers non lisibles)"
        )),
        Err(e) => out.push(format!("  DPI        : {e}")),
    }
    match bragi::read_angle_snap(t) {
        Ok(s) => out.push(format!("  Angle snap : {}", if s { "oui" } else { "non" })),
        Err(e) => out.push(format!("  Angle snap : {e}")),
    }
    out
}

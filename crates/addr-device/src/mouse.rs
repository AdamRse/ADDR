//! Trait [`Mouse`] : capacités de commande communes aux modèles (polling, DPI, couleurs),
//! utilisées par la CLI et le démon sans `match` sur le modèle. Capacité absente :
//! [`Error::Unsupported`], sans rien envoyer.

pub mod bragi;
pub mod nxp;

use addr_core::{RgbSettings, Zone};

use crate::Protocol;
use crate::hid::{BragiHidraw, HidrawTransport};
use crate::nxp::{DpiSettings, Error, Rgb, Storage};
use crate::sysfs::DetectedDevice;

pub use bragi::Bragi;
pub use nxp::Nxp;

/// Canal qu'on peut vider des paquets en attente sans bloquer (avant de le réutiliser).
pub trait Drain {
    /// Jette les paquets reçus et non lus.
    fn drain(&mut self) -> Result<(), Error>;
}

/// DPI lu dans la souris.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpiReading {
    /// Paliers lisibles, valeurs actives (protocole NXP).
    Stages(DpiSettings),
    /// DPI courant seulement : les paliers ne sont pas lisibles (protocole Bragi).
    Current {
        /// DPI horizontal.
        x: u16,
        /// DPI vertical.
        y: u16,
        /// Correction d'angle activée.
        angle_snap: bool,
        /// Mode logiciel (piloté par ADDR) plutôt que profil de la souris.
        software: bool,
    },
}

/// Capacités de commande d'une souris, indépendantes du mode des boutons.
pub trait Mouse {
    /// Intervalle d'interrogation USB actuel (ms ; 0 ou valeur hors norme si inconnu).
    fn poll_interval_ms(&mut self) -> Result<u8, Error>;

    /// Change l'intervalle d'interrogation (1, 2, 4 ou 8 ms). Renvoie vrai si la souris se
    /// reconnecte pour l'appliquer (~1 s sans pointeur).
    fn set_poll_interval(&mut self, ms: u8) -> Result<bool, Error>;

    /// DPI actifs.
    fn dpi(&mut self) -> Result<DpiReading, Error>;

    /// Couleurs des zones enregistrables (hors indicateur DPI), affichées (`Current`) ou
    /// enregistrées (`Stored`).
    fn colors(&mut self, storage: Storage) -> Result<Vec<(Zone, Rgb)>, Error>;

    /// Couleurs enregistrées dans la souris (indicateur DPI absent : il suit le palier).
    fn stored_lighting(&mut self) -> Result<RgbSettings, Error>;

    /// Enregistre les couleurs de `rgb` dans la mémoire de la souris (zone absente :
    /// éteinte ; l'indicateur DPI n'est pas enregistrable).
    fn save_lighting(&mut self, rgb: &RgbSettings) -> Result<(), Error>;

    /// Lectures de diagnostic (`addr probe`), une ligne de texte par information.
    fn probe(&mut self) -> Vec<String>;
}

/// Ouvre le canal de commande de la souris détectée. **Seul** endroit qui choisit selon
/// le protocole du modèle.
pub fn open(device: &DetectedDevice) -> Result<Box<dyn Mouse>, Error> {
    Ok(match device.model.protocol {
        Protocol::Nxp => Box::new(Nxp(HidrawTransport::open_device(device)?)),
        Protocol::Bragi => Box::new(Bragi(BragiHidraw::open_device(device)?)),
    })
}

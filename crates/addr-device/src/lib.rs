//! Accès matériel aux souris : registre des modèles ([`MODELS`]), protocoles (`nxp`,
//! `bragi`) et trait [`Mouse`] des capacités communes. Le choix selon le modèle se fait
//! ici seulement ([`open`]).

pub mod bragi;
pub mod descriptor;
pub mod hid;
pub mod mouse;
pub mod nxp;
pub mod sysfs;

use addr_core::Button;

pub use mouse::{Bragi, DpiReading, Drain, Mouse, Nxp, open};

/// Protocole de commande d'un modèle (cf. `protocol.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Paquets de 64 octets, réponses sur l'interface 0 (Scimitar RGB Elite 1b8b).
    Nxp,
    /// Paquets de 128 octets, envoi et réponse sur l'interface 1 (Scimitar RGB Elite 1be3).
    Bragi,
}

/// Un modèle de souris pris en charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Nom commercial.
    pub name: &'static str,
    /// Identifiant fabricant USB.
    pub vendor_id: u16,
    /// Identifiant produit USB.
    pub product_id: u16,
    /// Protocole de commande.
    pub protocol: Protocol,
    /// Boutons que ce modèle ne permet pas de remapper (en plus de ceux qui ne le sont sur
    /// aucun : clics gauche/droit, molette haut/bas).
    pub fixed_buttons: &'static [Button],
}

/// Corsair Scimitar RGB Elite (protocole NXP).
pub const SCIMITAR_RGB_ELITE: Model = Model {
    name: "Corsair Scimitar RGB Elite",
    vendor_id: 0x1b1c,
    product_id: 0x1b8b,
    protocol: Protocol::Nxp,
    fixed_buttons: &[],
};

/// Corsair Scimitar RGB Elite, révision récente (protocole Bragi). Même coque et mêmes
/// boutons que la 1b8b.
pub const SCIMITAR_RGB_ELITE_BRAGI: Model = Model {
    name: "Corsair Scimitar RGB Elite (1be3)",
    vendor_id: 0x1b1c,
    product_id: 0x1be3,
    protocol: Protocol::Bragi,
    // Le clic molette reste sur le pointeur (cf. `apply_bragi` du démon).
    fixed_buttons: &[Button::WheelClick],
};

/// Registre des modèles pris en charge. Ajouter une souris = ajouter une entrée (et, pour un
/// nouveau protocole, une implémentation de [`Mouse`] choisie dans [`open`]). Si
/// plusieurs souris sont branchées, la première de cette liste est utilisée.
pub const MODELS: &[Model] = &[SCIMITAR_RGB_ELITE, SCIMITAR_RGB_ELITE_BRAGI];

/// Modèle pris en charge correspondant à un identifiant USB.
pub fn model(vendor_id: u16, product_id: u16) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|m| m.vendor_id == vendor_id && m.product_id == product_id)
}

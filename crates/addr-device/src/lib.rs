//! Accès matériel aux souris (trait Device, implémentation Scimitar RGB Elite via HID).

pub mod descriptor;
pub mod hid;
pub mod nxp;
pub mod sysfs;

/// Un modèle de souris pris en charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Nom commercial.
    pub name: &'static str,
    /// Identifiant fabricant USB.
    pub vendor_id: u16,
    /// Identifiant produit USB.
    pub product_id: u16,
}

/// Corsair Scimitar RGB Elite (protocole NXP).
pub const SCIMITAR_RGB_ELITE: Model = Model {
    name: "Corsair Scimitar RGB Elite",
    vendor_id: 0x1b1c,
    product_id: 0x1b8b,
};

/// Registre des modèles pris en charge. Ajouter une souris = ajouter une entrée.
pub const MODELS: &[Model] = &[SCIMITAR_RGB_ELITE];

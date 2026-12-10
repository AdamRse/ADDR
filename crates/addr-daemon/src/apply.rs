//! Application d'un Loadout à la souris.
//!
//! [`Applier`] est le point d'accroche des étapes suivantes : remap (grab evdev + uinput,
//! étape 5), DPI (étape 6), RGB (étape 10). Le démon ne connaît que ce trait.

use addr_core::{Loadout, LoadoutId};
use addr_device::hid::HidrawTransport;
use addr_device::nxp;
use addr_device::sysfs::DetectedDevice;

/// Applique les Loadouts à une souris branchée.
///
/// Contrat : [`attach`](Applier::attach) puis un ou plusieurs [`apply`](Applier::apply), puis
/// [`detach`](Applier::detach). `detach` doit **tout** libérer (grab, mode logiciel) et ne
/// jamais échouer : il est appelé au débranchement et à l'arrêt du démon.
pub trait Applier: Send + Sync {
    /// La souris vient d'être branchée et ses nœuds sont prêts (droits posés par udev).
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()>;
    /// Applique un Loadout (déjà validé) à la souris attachée.
    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()>;
    /// La souris est partie ou le démon s'arrête : tout libérer.
    fn detach(&mut self);
}

/// Applicateur de l'étape 4 : vérifie l'accès à la souris (lecture du firmware, commande de
/// lecture seule) et journalise. Rien n'est encore envoyé : le remap arrive à l'étape 5.
#[derive(Default)]
pub struct DeviceApplier {
    attached: bool,
}

impl Applier for DeviceApplier {
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()> {
        self.attached = true;
        let (Some(cmd), Some(resp)) = (device.command_node(), device.response_node(nxp::CMD_GET))
        else {
            anyhow::bail!("interfaces de commande introuvables");
        };
        // Lecture bloquante, < 10 ms en pratique (timeout 1 s), une seule fois par branchement.
        let mut t = HidrawTransport::open(&cmd.dev_path, &resp.dev_path)?;
        let fw = nxp::read_firmware(&mut t)?;
        log::info!(
            "souris prête ({}, firmware {})",
            device.usb.bus_dev,
            fw.firmware_string()
        );
        Ok(())
    }

    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()> {
        log::info!(
            "Loadout « {} » ({id}) appliqué : {} binding(s), pris en charge à l'étape 5",
            loadout.name,
            loadout.bindings.len()
        );
        Ok(())
    }

    fn detach(&mut self) {
        if std::mem::take(&mut self.attached) {
            log::info!("souris libérée");
        }
    }
}

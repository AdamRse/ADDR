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
        // Simple vérification de l'accès : un échec (souris encore en démarrage, ckb-next
        // qui occupe l'interface…) est signalé sans empêcher d'appliquer le Loadout.
        match read_firmware(device) {
            Ok(fw) => log::info!("souris prête ({}, firmware {fw})", device.usb.bus_dev),
            Err(e) => log::warn!(
                "souris prête ({}), firmware illisible : {e:#}",
                device.usb.bus_dev
            ),
        }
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

/// Lit la version du firmware (commande de lecture seule). Bloquant : < 10 ms d'ordinaire,
/// ~0,5 s juste après un branchement (la souris démarre), 1 s au plus (timeout).
fn read_firmware(device: &DetectedDevice) -> anyhow::Result<String> {
    let (Some(cmd), Some(resp)) = (device.command_node(), device.response_node(nxp::CMD_GET))
    else {
        anyhow::bail!("interfaces de commande introuvables");
    };
    let mut t = HidrawTransport::open(&cmd.dev_path, &resp.dev_path)?;
    Ok(nxp::read_firmware(&mut t)?.firmware_string())
}

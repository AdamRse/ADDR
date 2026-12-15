//! Ouverture de la souris branchée (le choix du protocole est fait par `addr_device::open`).

use addr_device::{MODELS, Model, Mouse, sysfs};
use anyhow::Context;

/// Ouvre la première souris prise en charge (ordre de [`MODELS`], comme le démon), ou
/// `None` si aucune n'est branchée.
pub fn open() -> anyhow::Result<Option<(&'static Model, Box<dyn Mouse>)>> {
    let root = std::path::Path::new(sysfs::SYSFS_ROOT);
    for model in MODELS {
        let devices = sysfs::find(root, model.vendor_id, model.product_id)
            .context("lecture de /sys/class/hidraw")?;
        let Some(dev) = devices.first() else {
            continue;
        };
        return Ok(Some((model, addr_device::open(dev)?)));
    }
    Ok(None)
}

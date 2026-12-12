//! Ouverture de la souris branchée, selon son protocole.

use addr_device::hid::{BragiHidraw, HidrawTransport};
use addr_device::{MODELS, Model, Protocol, sysfs};
use anyhow::{Context, bail};

/// Canal de commande ouvert sur la souris branchée.
pub enum Mouse {
    /// Scimitar RGB Elite 1b8b.
    Nxp(HidrawTransport),
    /// Scimitar RGB Elite 1be3.
    Bragi(BragiHidraw),
}

/// Ouvre la première souris prise en charge (ordre de [`MODELS`], comme le démon), ou
/// `None` si aucune n'est branchée.
pub fn open() -> anyhow::Result<Option<(&'static Model, Mouse)>> {
    let root = std::path::Path::new(sysfs::SYSFS_ROOT);
    for model in MODELS {
        let devices = sysfs::find(root, model.vendor_id, model.product_id)
            .context("lecture de /sys/class/hidraw")?;
        let Some(dev) = devices.first() else {
            continue;
        };
        let (Some(cmd), Some(resp)) = (dev.command_node(), dev.reply_node()) else {
            bail!("interfaces de commande de la souris introuvables");
        };
        let mouse = match model.protocol {
            Protocol::Nxp => Mouse::Nxp(HidrawTransport::open(&cmd.dev_path, &resp.dev_path)?),
            Protocol::Bragi => Mouse::Bragi(BragiHidraw::open(&cmd.dev_path)?),
        };
        return Ok(Some((model, mouse)));
    }
    Ok(None)
}

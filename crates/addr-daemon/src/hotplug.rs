//! Branchement / débranchement : moniteur udev (socket netlink) intégré à tokio.
//!
//! Le démon dort sur la socket : le noyau le réveille seulement quand un périphérique
//! hidraw ou evdev apparaît ou disparaît. Aucune boucle de scrutation.

use std::io;

use addr_device::sysfs::{self, DetectedDevice};
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

/// Sous-systèmes surveillés : commandes (hidraw) et boutons (evdev).
const SUBSYSTEMS: [&str; 2] = ["hidraw", "input"];

/// Abonnement aux événements udev.
pub struct Hotplug {
    socket: AsyncFd<udev::MonitorSocket>,
}

impl Hotplug {
    /// S'abonne aux événements udev **traités** (règles appliquées, droits `uaccess` posés).
    /// À créer avant la première relecture pour ne manquer aucun branchement.
    pub fn new() -> io::Result<Self> {
        let mut builder = udev::MonitorBuilder::new()?;
        for s in SUBSYSTEMS {
            builder = builder.match_subsystem(s)?;
        }
        let monitor = builder.listen()?;
        // Dérogation à `unsafe_code = "deny"` (D14) : tokio exige que le descripteur reste
        // ouvert et identique tant que l'`AsyncFd` vit. C'est le cas : `MonitorSocket` possède
        // sa socket netlink jusqu'à sa destruction et `as_raw_fd` renvoie toujours la même.
        #[allow(unsafe_code)]
        // SAFETY: voir ci-dessus.
        let socket = unsafe { AsyncFd::register_with_interest(monitor, Interest::READABLE) }
            .map_err(io::Error::from)?;
        Ok(Self { socket })
    }

    /// Attend le prochain événement qui concerne potentiellement une souris, puis vide la file.
    pub async fn next(&mut self) -> io::Result<()> {
        loop {
            let mut guard = self.socket.readable().await?;
            let mut relevant = false;
            for event in guard.get_inner().iter() {
                let dev = event.device();
                let sysname = dev.sysname().to_string_lossy();
                // Evdev : seuls les nœuds `eventN` nous concernent (pas `inputN`, `mouseN`…).
                let input = dev.subsystem().is_some_and(|s| s == "input");
                if !input || sysname.starts_with("event") {
                    log::debug!("udev {:?} {sysname}", event.event_type());
                    relevant = true;
                }
            }
            // La socket est non bloquante : l'itérateur s'arrête quand elle est vide.
            guard.clear_ready();
            if relevant {
                return Ok(());
            }
        }
    }
}

/// Relit sysfs et renvoie la première souris prise en charge **prête** : interfaces de
/// commande et de réponse, nœud des boutons latéraux, tous initialisés par udev.
/// Une seule souris est pilotée : si plusieurs sont branchées, les autres sont signalées.
pub fn scan() -> Option<DetectedDevice> {
    let mut ready = addr_device::MODELS.iter().flat_map(|model| {
        sysfs::find(
            sysfs::SYSFS_ROOT.as_ref(),
            model.vendor_id,
            model.product_id,
        )
        .unwrap_or_else(|e| {
            log::warn!("lecture de sysfs : {e}");
            Vec::new()
        })
        .into_iter()
        .filter(is_ready)
    });
    let first = ready.next()?;
    for other in ready {
        log::warn!(
            "plusieurs souris branchées : seule {} ({}) est pilotée, {} ({}) est ignorée",
            first.model.name,
            first.usb.bus_dev,
            other.model.name,
            other.usb.bus_dev
        );
    }
    Some(first)
}

/// Tous les nœuds utiles existent et udev a fini de les traiter (sinon les droits ne sont
/// peut-être pas encore posés et l'ouverture échouerait).
fn is_ready(d: &DetectedDevice) -> bool {
    let (Some(cmd), Some(resp), Some(buttons), Some(kbd)) = (
        d.command_node(),
        d.reply_node(),
        d.buttons_node(),
        d.keyboard_node(),
    ) else {
        return false;
    };
    let Some(kbd_name) = kbd.sysname() else {
        return false;
    };
    initialized("hidraw", &cmd.name)
        && initialized("hidraw", &resp.name)
        && initialized("hidraw", &buttons.name)
        && initialized("input", kbd_name)
}

fn initialized(subsystem: &str, sysname: &str) -> bool {
    udev::Device::from_subsystem_sysname(subsystem.to_owned(), sysname.to_owned())
        .is_ok_and(|d| d.is_initialized())
}

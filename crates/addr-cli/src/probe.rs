//! `addr probe` : détection et lecture de l'état de la souris, sans rien modifier.

use std::path::{Path, PathBuf};
use std::time::Duration;

use addr_device::descriptor::ReportKind;
use addr_device::nxp;
use addr_device::sysfs::{self, DetectedDevice};
use addr_device::{MODELS, Model};
use anyhow::{Context, bail};

/// Options de `addr probe`.
#[derive(clap::Args)]
pub struct Args {
    /// N'interroge pas la souris (infos sysfs seulement).
    #[arg(long)]
    no_hid: bool,
    /// Écoute les boutons pendant N secondes (evdev, sans bloquer la souris).
    #[arg(long, value_name = "SECONDES", num_args = 0..=1, default_missing_value = "60")]
    events: Option<u64>,
}

/// Exécute `addr probe`.
pub fn run(args: &Args) -> anyhow::Result<()> {
    let root = Path::new(sysfs::SYSFS_ROOT);
    let mut found = Vec::new();
    for model in MODELS {
        for dev in sysfs::find(root, model.vendor_id, model.product_id)
            .context("lecture de /sys/class/hidraw")?
        {
            found.push((model, dev));
        }
    }
    if found.is_empty() {
        bail!("aucune souris prise en charge détectée (Scimitar RGB Elite 1b1c:1b8b ou 1b1c:1be3)");
    }

    for (model, dev) in &found {
        print_sysfs(model, dev);
        if !args.no_hid {
            print_hid(dev);
        }
    }

    if let Some(secs) = args.events {
        let nodes: Vec<PathBuf> = found
            .iter()
            .flat_map(|(_, d)| d.event_nodes().map(|n| n.dev_path.clone()))
            .collect();
        listen(&nodes, Duration::from_secs(secs))?;
    }
    Ok(())
}

fn print_sysfs(model: &Model, dev: &DetectedDevice) {
    let u = &dev.usb;
    println!(
        "{} ({:04x}:{:04x})",
        model.name, model.vendor_id, model.product_id
    );
    println!(
        "  USB        : bus {} · {} Mb/s · bcdDevice {}",
        u.bus_dev, u.speed, u.bcd_device
    );
    println!("  Produit    : {} {}", u.manufacturer, u.product);
    println!("  Série      : {}", u.serial);
    for n in &dev.hidraw {
        let role = dev.node_role(n);
        let iface = n.interface.map_or("?".to_owned(), |i| i.to_string());
        println!(
            "  {} : interface {iface} · {role} · pilote {}",
            n.dev_path.display(),
            n.uevent.driver
        );
        for r in &n.reports {
            let id = r.id.map_or("—".to_owned(), |i| format!("0x{i:02x}"));
            let kind = match r.kind {
                ReportKind::Input => "entrée",
                ReportKind::Output => "sortie",
                ReportKind::Feature => "feature",
            };
            println!(
                "      rapport {id:>4} {kind:<7} {:>2} o · page 0x{:04x} usage 0x{:02x}",
                r.size, r.usage_page, r.usage
            );
        }
        for e in &n.event_nodes {
            println!("      evdev {} « {} »", e.dev_path.display(), e.name);
        }
    }
}

fn print_hid(dev: &DetectedDevice) {
    let mut mouse = match addr_device::open(dev) {
        Ok(m) => m,
        Err(nxp::Error::MissingInterface) => {
            println!("  (interfaces de commande introuvables)");
            return;
        }
        Err(e) => {
            println!("  HID : {e}");
            return;
        }
    };
    for line in mouse.probe() {
        println!("{line}");
    }
}

fn listen(nodes: &[PathBuf], timeout: Duration) -> anyhow::Result<()> {
    println!(
        "\nÉcoute des boutons pendant {} s (Ctrl+C pour arrêter)…",
        timeout.as_secs()
    );
    addr_input::watch::watch_buttons(nodes, timeout, |ev| {
        let is_wheel = ev.code.starts_with("REL_");
        let state = match ev.value {
            _ if is_wheel => "cran",
            0 => "relâché",
            1 => "appuyé",
            _ => "répété",
        };
        if is_wheel || ev.value != 2 {
            println!(
                "  {:<20} {:<18} (code {:>3}) {state}",
                ev.node.display(),
                ev.code,
                ev.raw_code
            );
        }
    })
    .context("écoute evdev (règle udev installée ?)")?;
    println!("Fin de l'écoute.");
    Ok(())
}

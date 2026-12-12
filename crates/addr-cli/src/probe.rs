//! `addr probe` : détection et lecture de l'état de la souris, sans rien modifier.

use std::path::{Path, PathBuf};
use std::time::Duration;

use addr_device::descriptor::ReportKind;
use addr_device::nxp::{self, Storage};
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
    let cmd = dev.command_node().map(|n| n.name.as_str());
    for n in &dev.hidraw {
        let buttons = dev.buttons_node().map(|n| n.name.as_str());
        let role = match dev.model.protocol {
            _ if Some(n.name.as_str()) == cmd => "envoi des commandes",
            addr_device::Protocol::Bragi if Some(n.name.as_str()) == buttons => {
                "boutons (mode logiciel)"
            }
            addr_device::Protocol::Bragi => "entrées",
            addr_device::Protocol::Nxp => "entrées + réponses",
        };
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
    if dev.model.protocol == addr_device::Protocol::Bragi {
        print_bragi(dev);
        return;
    }
    let (Some(cmd), Some(resp)) = (dev.command_node(), dev.response_node(nxp::CMD_GET)) else {
        println!("  (interfaces de commande/réponse introuvables)");
        return;
    };
    let mut t = match addr_device::hid::HidrawTransport::open(&cmd.dev_path, &resp.dev_path) {
        Ok(t) => t,
        Err(e) => {
            println!("  HID : {e}");
            return;
        }
    };
    match nxp::read_firmware(&mut t) {
        Ok(fw) => {
            println!(
                "  Firmware   : {} · bootloader {} · type 0x{:02x}",
                fw.firmware_string(),
                nxp::bcd_version(fw.bootloader),
                fw.device_type
            );
            match fw.poll_rate_hz() {
                Some(hz) => println!("  Polling    : {hz} Hz"),
                None => println!("  Polling    : inconnu (0x{:02x})", fw.poll_interval_ms),
            }
        }
        Err(e) => {
            println!("  Firmware   : {e}");
            return;
        }
    }
    let name = |t: &mut _, e| nxp::read_profile_name(t, e).unwrap_or_else(|e| e.to_string());
    let profile = name(&mut t, nxp::ProfileEntry::Profile);
    let mode = name(&mut t, nxp::ProfileEntry::Mode);
    println!("  Profil stocké : « {profile} » · mode « {mode} »");
    for (label, storage) in [("actifs", Storage::Current), ("mémoire", Storage::Stored)] {
        match nxp::read_dpi(&mut t, storage) {
            Ok(d) => {
                println!(
                    "  DPI ({label}) : palier courant {} · paliers actifs 0b{:06b} · lift {} · angle snap {}",
                    d.current,
                    d.enabled_mask,
                    d.lift,
                    if d.snap { "oui" } else { "non" }
                );
                for (i, s) in d.stages.iter().enumerate() {
                    let on = d.enabled_mask & (1 << i) != 0;
                    let name = if i == 0 {
                        "sniper".to_owned()
                    } else {
                        format!("palier {i}")
                    };
                    println!(
                        "      {name:<8} {:>5} x {:<5} {} {}",
                        s.x,
                        s.y,
                        s.color,
                        if on { "" } else { "(désactivé)" }
                    );
                }
            }
            Err(e) => println!("  DPI ({label}) : {e}"),
        }
    }
    for (label, storage) in [
        ("affichées", Storage::Current),
        ("mémoire", Storage::Stored),
    ] {
        match nxp::read_colors(&mut t, storage) {
            Ok(colors) => {
                let names = ["avant", "logo", "molette", "côté"];
                let list: Vec<String> = names
                    .iter()
                    .zip(&colors)
                    .map(|(n, c)| format!("{n} {c}"))
                    .collect();
                println!("  Couleurs ({label}) : {}", list.join(" · "));
            }
            Err(e) => println!("  Couleurs ({label}) : {e}"),
        }
    }
}

/// Lectures seules d'une souris Bragi.
fn print_bragi(dev: &DetectedDevice) {
    use addr_device::bragi;
    let Some(cmd) = dev.command_node() else {
        println!("  (interface de commande introuvable)");
        return;
    };
    let mut t = match addr_device::hid::BragiHidraw::open(&cmd.dev_path) {
        Ok(t) => t,
        Err(e) => {
            println!("  HID : {e}");
            return;
        }
    };
    match bragi::read_info(&mut t) {
        Ok(info) => {
            println!(
                "  Firmware   : {} · bootloader {} (protocole Bragi)",
                info.firmware, info.bootloader
            );
            match info.poll_rate_hz() {
                Some(hz) => println!("  Polling    : {hz} Hz"),
                None => println!("  Polling    : inconnu"),
            }
        }
        Err(e) => {
            println!("  Firmware   : {e}");
            return;
        }
    }
    let mode = match bragi::read_mode(&mut t) {
        Ok(bragi::Mode::Hardware) => "matériel (profil de la souris)".to_owned(),
        Ok(bragi::Mode::Software) => "logiciel (piloté par ADDR)".to_owned(),
        Err(e) => e.to_string(),
    };
    println!("  Mode       : {mode}");
    match bragi::read_dpi(&mut t) {
        Ok((x, y)) => println!("  DPI        : {x} x {y} (courant ; paliers non lisibles)"),
        Err(e) => println!("  DPI        : {e}"),
    }
    match bragi::read_angle_snap(&mut t) {
        Ok(s) => println!("  Angle snap : {}", if s { "oui" } else { "non" }),
        Err(e) => println!("  Angle snap : {e}"),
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

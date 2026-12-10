//! Tests sur la vraie souris (lecture seule). Lancer : `cargo test -- --ignored`.
#![allow(clippy::unwrap_used, clippy::expect_used)] // fichier de tests : un échec doit paniquer.

use std::path::Path;

use addr_device::hid::HidrawTransport;
use addr_device::{SCIMITAR_RGB_ELITE as M, nxp, sysfs};

fn open() -> HidrawTransport {
    let devices = sysfs::find(Path::new(sysfs::SYSFS_ROOT), M.vendor_id, M.product_id).unwrap();
    let dev = devices.first().expect("souris non branchée");
    let cmd = dev.command_node().unwrap();
    let resp = dev.response_node(nxp::CMD_GET).unwrap();
    HidrawTransport::open(&cmd.dev_path, &resp.dev_path).unwrap()
}

#[test]
#[ignore = "nécessite la souris et la règle udev"]
fn reads_firmware_identity() {
    let mut t = open();
    let fw = nxp::read_firmware(&mut t).unwrap();
    assert_eq!((fw.vendor_id, fw.product_id), (M.vendor_id, M.product_id));
    assert!(fw.firmware >= 0x0300);
}

#[test]
#[ignore = "nécessite la souris et la règle udev"]
fn reads_dpi_and_colors() {
    let mut t = open();
    let dpi = nxp::read_dpi(&mut t, nxp::Storage::Current).unwrap();
    assert_eq!(dpi.stages.len(), usize::from(nxp::DPI_STAGES));
    assert!(dpi.current < nxp::DPI_STAGES);
    assert_eq!(nxp::read_hw_colors(&mut t).unwrap().len(), 4);
}

/// Laisse à la souris le temps d'appliquer une écriture (aucune réponse n'est envoyée).
fn settle() {
    std::thread::sleep(std::time::Duration::from_millis(50));
}

#[test]
#[ignore = "nécessite la souris et la règle udev (écrit puis restaure le palier DPI actif)"]
fn changes_active_dpi_stage_and_restores_it() {
    use nxp::{Storage, mouse};
    let mut t = open();
    let stored = nxp::read_dpi(&mut t, Storage::Stored).unwrap();
    let before = nxp::read_mouse_byte(&mut t, mouse::DPI_CURRENT, Storage::Current).unwrap();
    let mask = nxp::read_mouse_byte(&mut t, mouse::DPI_MASK, Storage::Current).unwrap();
    let target = (1..nxp::DPI_STAGES)
        .find(|s| mask & (1 << s) != 0 && *s != before)
        .expect("au moins deux paliers actifs");
    nxp::set_current_dpi_stage(&mut t, target).unwrap();
    settle();
    let now = nxp::read_mouse_byte(&mut t, mouse::DPI_CURRENT, Storage::Current).unwrap();
    nxp::set_current_dpi_stage(&mut t, before).unwrap();
    settle();
    assert_eq!(now, target);
    assert_eq!(
        nxp::read_mouse_byte(&mut t, mouse::DPI_CURRENT, Storage::Current).unwrap(),
        before
    );
    // La mémoire interne n'a pas bougé.
    assert_eq!(nxp::read_dpi(&mut t, Storage::Stored).unwrap(), stored);
}

#[test]
#[ignore = "nécessite la souris et la règle udev (écrit puis restaure une valeur DPI active)"]
fn changes_active_stage_value_and_restores_it() {
    use nxp::{Storage, mouse};
    let mut t = open();
    let stored = nxp::read_dpi(&mut t, Storage::Stored).unwrap();
    let current = nxp::read_mouse_byte(&mut t, mouse::DPI_CURRENT, Storage::Current).unwrap();
    // Paliers 1 à 5 seulement : la valeur du sniper (0) n'est pas modifiable en mode matériel.
    let stage = if current == 0 { 1 } else { current };
    let before = nxp::read_dpi_stage(&mut t, stage, Storage::Current).unwrap();
    let v = if before.x == 450 { 500 } else { 450 };
    let wanted = nxp::DpiStage {
        x: v,
        y: v,
        color: before.color,
    };
    nxp::set_current_dpi_stage_value(&mut t, stage, &wanted).unwrap();
    settle();
    let now = nxp::read_dpi_stage(&mut t, stage, Storage::Current).unwrap();
    nxp::set_current_dpi_stage_value(&mut t, stage, &before).unwrap();
    settle();
    assert_eq!(now, wanted);
    assert_eq!(
        nxp::read_dpi_stage(&mut t, stage, Storage::Current).unwrap(),
        before
    );
    assert_eq!(nxp::read_dpi(&mut t, Storage::Stored).unwrap(), stored);
}

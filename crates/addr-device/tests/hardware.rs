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

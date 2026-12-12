//! Tests sur la vraie souris (lectures, écritures actives restaurées). Lancer : `cargo test -- --ignored`.
#![allow(clippy::unwrap_used, clippy::expect_used)] // fichier de tests : un échec doit paniquer.

use std::path::Path;

use addr_device::hid::HidrawTransport;
use addr_device::{SCIMITAR_RGB_ELITE as M, nxp, sysfs};

/// Les tests partagent la souris : un seul à la fois (sinon les réponses se mélangent).
static MOUSE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn open() -> (std::sync::MutexGuard<'static, ()>, HidrawTransport) {
    let lock = MOUSE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let devices = sysfs::find(Path::new(sysfs::SYSFS_ROOT), M.vendor_id, M.product_id).unwrap();
    let dev = devices.first().expect("souris non branchée");
    let cmd = dev.command_node().unwrap();
    let resp = dev.response_node(nxp::CMD_GET).unwrap();
    (
        lock,
        HidrawTransport::open(&cmd.dev_path, &resp.dev_path).unwrap(),
    )
}

#[test]
#[ignore = "nécessite la souris et la règle udev"]
fn reads_firmware_identity() {
    let (_lock, mut t) = open();
    let fw = nxp::read_firmware(&mut t).unwrap();
    assert_eq!((fw.vendor_id, fw.product_id), (M.vendor_id, M.product_id));
    assert!(fw.firmware >= 0x0300);
}

#[test]
#[ignore = "nécessite la souris et la règle udev"]
fn reads_dpi_and_colors() {
    let (_lock, mut t) = open();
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
    let (_lock, mut t) = open();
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
    let (_lock, mut t) = open();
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

#[test]
#[ignore = "nécessite la souris et la règle udev (écrit puis restaure masque, lift et snap actifs)"]
fn changes_active_sensor_settings_and_restores_them() {
    use nxp::{Storage, mouse};
    let (_lock, mut t) = open();
    let stored = nxp::read_dpi(&mut t, Storage::Stored).unwrap();
    let before = nxp::read_dpi(&mut t, Storage::Current).unwrap();
    let mask = if before.enabled_mask & 0b11_1110 == 0b00_0110 {
        0b00_1110
    } else {
        0b00_0110
    };
    let lift = if before.lift == 2 { 3 } else { 2 };
    nxp::set_current_dpi_mask(&mut t, mask | (before.enabled_mask & 1)).unwrap();
    nxp::set_current_lift(&mut t, lift).unwrap();
    nxp::set_current_angle_snap(&mut t, !before.snap).unwrap();
    settle();
    let read =
        |t: &mut HidrawTransport, sub| nxp::read_mouse_byte(t, sub, Storage::Current).unwrap();
    let now = (
        read(&mut t, mouse::DPI_MASK) & 0b11_1110,
        read(&mut t, mouse::LIFT),
        read(&mut t, mouse::SNAP) != 0,
    );
    nxp::set_current_dpi_mask(&mut t, before.enabled_mask).unwrap();
    nxp::set_current_lift(&mut t, before.lift).unwrap();
    nxp::set_current_angle_snap(&mut t, before.snap).unwrap();
    settle();
    assert_eq!(now, (mask, lift, !before.snap));
    assert_eq!(nxp::read_dpi(&mut t, Storage::Current).unwrap(), before);
    assert_eq!(nxp::read_dpi(&mut t, Storage::Stored).unwrap(), stored);
}

#[test]
#[ignore = "nécessite la souris et la règle udev (affiche des couleurs puis rend l'éclairage d'origine)"]
fn shows_colors_and_gives_lighting_back() {
    use nxp::{ButtonMode, Rgb, Storage, led, mouse};
    let (_lock, mut t) = open();
    let stored = nxp::read_colors(&mut t, Storage::Stored).unwrap();
    let stage = nxp::read_mouse_byte(&mut t, mouse::DPI_CURRENT, Storage::Current).unwrap();
    // Les couleurs ne s'affichent qu'en mode logiciel des boutons (`07 05 02` éteint les LED).
    nxp::set_button_mode(&mut t, ButtonMode::Software).unwrap();
    let wanted = [
        (led::FRONT, Rgb(1, 2, 3)),
        (led::LOGO, Rgb(4, 5, 6)),
        (led::WHEEL, Rgb(7, 8, 9)),
        (led::SIDE, Rgb(10, 11, 12)),
    ];
    nxp::set_colors(&mut t, &wanted).unwrap();
    settle();
    // Ordre de lecture : avant, logo, molette, côté. Stable : l'effet du profil est figé.
    let expected: Vec<_> = wanted.iter().map(|(_, c)| *c).collect();
    assert_eq!(
        nxp::read_colors(&mut t, Storage::Current).unwrap(),
        expected
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        nxp::read_colors(&mut t, Storage::Current).unwrap(),
        expected
    );
    // Le mode matériel des boutons rend l'éclairage du profil (et remet les DPI actifs).
    nxp::set_button_mode(&mut t, ButtonMode::Hardware).unwrap();
    nxp::set_current_dpi_stage(&mut t, stage).unwrap();
    settle();
    assert_ne!(
        nxp::read_colors(&mut t, Storage::Current).unwrap(),
        expected
    );
    assert_eq!(nxp::read_colors(&mut t, Storage::Stored).unwrap(), stored);
}

#[test]
#[ignore = "nécessite la souris et la règle udev (écrit puis restaure les couleurs enregistrées en mémoire interne)"]
fn saves_stored_colors_and_restores_them() {
    use nxp::{Rgb, Storage};
    let (_lock, mut t) = open();
    let stored = nxp::read_colors(&mut t, Storage::Stored).unwrap();
    // Sauvegarde avant toute écriture en mémoire interne (AGENTS.md).
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/backup");
    std::fs::create_dir_all(&dir).unwrap();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let list: Vec<String> = stored.iter().map(ToString::to_string).collect();
    std::fs::write(
        dir.join(format!("scimitar-stored-colors-{stamp}.txt")),
        format!("avant logo molette côté : {}\n", list.join(" ")),
    )
    .unwrap();
    let current = nxp::read_colors(&mut t, Storage::Current).unwrap();
    let wanted = [Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9), Rgb(10, 11, 12)];
    nxp::save_colors(&mut t, &wanted).unwrap();
    settle();
    let read = nxp::read_colors(&mut t, Storage::Stored).unwrap();
    let back: [Rgb; 4] = stored.clone().try_into().unwrap();
    nxp::save_colors(&mut t, &back).unwrap();
    settle();
    assert_eq!(read, wanted.to_vec());
    assert_eq!(nxp::read_colors(&mut t, Storage::Stored).unwrap(), stored);
    // Informatif : les couleurs affichées ne changent pas forcément (effet du profil).
    eprintln!(
        "affichées avant {current:?}, après {:?}",
        nxp::read_colors(&mut t, Storage::Current).unwrap()
    );
}

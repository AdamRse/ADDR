//! Écoute passive des nœuds evdev d'une souris (diagnostic, sans grab).
//!
//! Un thread bloqué en lecture par nœud : aucun polling. Le pointeur n'est jamais
//! capturé, il reste utilisable pendant l'écoute.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use evdev::{Device, EventSummary, KeyCode, RelativeAxisCode};

/// Un événement de bouton observé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonEvent {
    /// Nœud d'origine (`/dev/input/event28`).
    pub node: PathBuf,
    /// Nom du code evdev (`KEY_1`, `BTN_SIDE`, `REL_WHEEL+`).
    pub code: String,
    /// Code numérique evdev.
    pub raw_code: u16,
    /// 1 = appui, 0 = relâchement, 2 = répétition ; pour la molette : sens.
    pub value: i32,
}

/// Erreurs d'écoute.
#[derive(Debug, thiserror::Error)]
pub enum WatchError {
    /// Ouverture d'un nœud impossible (droits manquants ?).
    #[error("{0} : {1}")]
    Open(PathBuf, std::io::Error),
}

/// Ouvre les nœuds puis appelle `on_event` pour chaque appui/relâchement ou cran de molette
/// jusqu'à `timeout`. Les mouvements du pointeur sont ignorés.
pub fn watch_buttons(
    nodes: &[PathBuf],
    timeout: Duration,
    mut on_event: impl FnMut(&ButtonEvent),
) -> Result<(), WatchError> {
    let devices = nodes
        .iter()
        .map(|p| {
            Device::open(p)
                .map(|d| (p.clone(), d))
                .map_err(|e| WatchError::Open(p.clone(), e))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let (tx, rx) = mpsc::channel();
    for (path, dev) in devices {
        let tx = tx.clone();
        // Thread détaché : il se termine avec le processus (lecture bloquante).
        std::thread::spawn(move || read_loop(&path, dev, &tx));
    }
    drop(tx);

    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(ev) => on_event(&ev),
            Err(_) => return Ok(()),
        }
    }
}

fn read_loop(path: &Path, mut dev: Device, tx: &mpsc::Sender<ButtonEvent>) {
    loop {
        let Ok(events) = dev.fetch_events() else {
            return;
        };
        for ev in events {
            let mapped = match ev.destructure() {
                EventSummary::Key(_, code, value) => Some((key_name(code), code.code(), value)),
                EventSummary::RelativeAxis(_, axis, value)
                    if axis == RelativeAxisCode::REL_WHEEL
                        || axis == RelativeAxisCode::REL_HWHEEL =>
                {
                    let dir = if value > 0 { "+" } else { "-" };
                    Some((format!("{axis:?}{dir}"), axis.0, value))
                }
                _ => None,
            };
            if let Some((code, raw_code, value)) = mapped {
                let sent = tx.send(ButtonEvent {
                    node: path.to_path_buf(),
                    code,
                    raw_code,
                    value,
                });
                if sent.is_err() {
                    return;
                }
            }
        }
    }
}

fn key_name(code: KeyCode) -> String {
    format!("{code:?}")
}

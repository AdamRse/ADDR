//! Surveillance des fichiers de configuration (inotify, D58) : une modification par la CLI
//! ou un éditeur de texte se voit tout de suite dans l'interface. Pur événement : le noyau
//! réveille le client, rien ne tourne au repos.

use std::ffi::OsStr;
use std::path::Path;

use inotify::{EventStream, Inotify, WatchMask};

/// Flux d'événements des dossiers surveillés.
pub type Events = EventStream<[u8; 4096]>;

/// Surveille `~/.config/addr` (config.toml) et le dossier des Loadouts.
pub fn watch(root: &Path, loadouts: &Path) -> std::io::Result<Events> {
    let inotify = Inotify::init()?;
    let mask = WatchMask::CLOSE_WRITE
        | WatchMask::MOVED_TO
        | WatchMask::MOVED_FROM
        | WatchMask::DELETE
        | WatchMask::DELETE_SELF;
    inotify.watches().add(root, mask)?;
    inotify.watches().add(loadouts, mask)?;
    inotify.into_event_stream([0; 4096])
}

/// Vrai si l'événement concerne un fichier utile : `*.toml` non caché (les écritures
/// atomiques passent par `.<nom>.tmp`, ignoré ; seul le renommage final compte).
pub fn is_relevant(name: Option<&OsStr>) -> bool {
    let Some(name) = name.and_then(OsStr::to_str) else {
        // Événement sur le dossier lui-même (supprimé…).
        return true;
    };
    name.ends_with(".toml") && !name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_visible_toml_files_count() {
        assert!(is_relevant(Some(OsStr::new("cs2.toml"))));
        assert!(is_relevant(Some(OsStr::new("config.toml"))));
        assert!(!is_relevant(Some(OsStr::new(".cs2.toml.tmp"))));
        assert!(!is_relevant(Some(OsStr::new("notes.txt"))));
        assert!(is_relevant(None));
    }
}

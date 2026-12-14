//! Dialogue de fichier natif (« Ouvrir » / « Enregistrer sous ») par le portail XDG
//! (`org.freedesktop.portal.FileChooser`) : Plasma affiche son propre dialogue. Simple appel
//! D-Bus avec zbus, sans dépendance de plus (D58).
//!
//! Le portail répond de façon asynchrone par le signal `Response` d'un objet « requête » dont
//! le chemin est prévisible : on s'y abonne **avant** l'appel pour ne pas rater la réponse.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use zbus::{OwnedObjectPath, OwnedVariant, Variant};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";

/// Nature du fichier choisi (filtres du dialogue).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// Loadout (à l'ouverture, aussi les exports ckb-next et iCue).
    Loadout,
    /// Sauvegarde complète.
    Backup,
    /// Image de profil (PNG, JPEG, BMP, WebP).
    Image,
}

/// Dialogue demandé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// Choisir un fichier existant.
    Open {
        /// Titre de la fenêtre.
        title: String,
        /// Fichiers proposés.
        kind: FileKind,
    },
    /// Choisir où enregistrer.
    Save {
        /// Titre de la fenêtre.
        title: String,
        /// Nom de fichier proposé.
        name: String,
        /// Fichiers proposés.
        kind: FileKind,
    },
}

/// Erreurs du portail.
#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    /// Portail absent ou appel refusé.
    #[error("portail de fichiers indisponible : {0}")]
    Dbus(#[from] zbus::Error),
    /// Réponse inattendue.
    #[error("réponse du portail illisible")]
    BadResponse,
    /// Fichier hors du système de fichiers local.
    #[error("fichier non local : {0}")]
    NotLocal(String),
}

/// Filtres du dialogue : pour un Loadout à ouvrir, aussi les exports ckb-next et iCue.
fn filters(kind: FileKind, open: bool) -> Vec<(String, Vec<(u32, String)>)> {
    let glob = |pattern: &str| (0u32, pattern.to_owned());
    if kind == FileKind::Backup {
        return vec![("Sauvegarde ADDR (*.toml)".to_owned(), vec![glob("*.toml")])];
    }
    if kind == FileKind::Image {
        let globs = [
            "*.png", "*.jpg", "*.jpeg", "*.bmp", "*.webp", "*.PNG", "*.JPG", "*.JPEG", "*.BMP",
            "*.WEBP",
        ];
        return vec![(
            "Image (*.png, *.jpg, *.jpeg, *.bmp, *.webp)".to_owned(),
            globs.iter().map(|g| glob(g)).collect(),
        )];
    }
    let mut filters = vec![(
        "Loadout ADDR (*.toml, *.zip)".to_owned(),
        vec![glob("*.toml"), glob("*.zip")],
    )];
    if open {
        filters.insert(
            0,
            (
                "Loadout ADDR, ckb-next, iCue (*.toml, *.zip, *.ckb, *.cueprofile)".to_owned(),
                vec![
                    glob("*.toml"),
                    glob("*.zip"),
                    glob("*.ckb"),
                    glob("*.cueprofile"),
                ],
            ),
        );
    }
    filters
}

/// Ouvre le dialogue et attend le choix. `Ok(None)` si l'utilisateur annule.
pub async fn choose(
    conn: &zbus::Connection,
    dialog: Dialog,
) -> Result<Option<PathBuf>, PortalError> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let token = format!(
        "addr{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let sender = conn
        .unique_name()
        .map(|n| request_sender(n.as_str()))
        .ok_or(PortalError::BadResponse)?;
    let request_path = format!("{PATH}/request/{sender}/{token}");
    let request = zbus::Proxy::new(conn, DESTINATION, request_path.as_str(), REQUEST).await?;
    let mut responses = request.receive_signal("Response").await?;

    let filters = match &dialog {
        Dialog::Open { kind, .. } => filters(*kind, true),
        Dialog::Save { kind, .. } => filters(*kind, false),
    };
    let mut options: HashMap<&str, Variant<'_>> = HashMap::new();
    options.insert("handle_token", Variant::from(token.as_str()));
    options.insert("modal", Variant::from(true));
    options.insert("filters", Variant::from(filters));
    let chooser = zbus::Proxy::new(conn, DESTINATION, PATH, FILE_CHOOSER).await?;
    let (method, title) = match &dialog {
        Dialog::Open { title, .. } => ("OpenFile", title.as_str()),
        Dialog::Save { title, name, .. } => {
            options.insert("current_name", Variant::from(name.as_str()));
            ("SaveFile", title.as_str())
        }
    };
    // Pas d'identifiant de fenêtre parente (non exporté par Slint) : chaîne vide.
    let _handle: OwnedObjectPath = chooser.call(method, &("", title, options)).await?;

    let message = crate::client::next(&mut responses)
        .await
        .ok_or(PortalError::BadResponse)?;
    let (code, results): (u32, HashMap<String, OwnedVariant>) = message
        .body()
        .deserialize()
        .map_err(|_| PortalError::BadResponse)?;
    if code != 0 {
        // 1 = annulé, 2 = autre (dialogue fermé…) : pas de fichier.
        return Ok(None);
    }
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .ok_or(PortalError::BadResponse)?;
    match uris.first() {
        Some(uri) => path_of_uri(uri).map(Some),
        None => Ok(None),
    }
}

/// Partie « émetteur » du chemin de requête : nom unique sans `:`, `.` remplacés par `_`.
fn request_sender(unique: &str) -> String {
    unique.trim_start_matches(':').replace('.', "_")
}

/// Chemin local d'une URI `file://` (caractères `%XX` décodés).
fn path_of_uri(uri: &str) -> Result<PathBuf, PortalError> {
    let raw = uri
        .strip_prefix("file://")
        .ok_or_else(|| PortalError::NotLocal(uri.to_owned()))?;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1), bytes.get(i + 2)) {
            (b'%', Some(&h), Some(&l)) if hex(h).is_some() && hex(l).is_some() => {
                let (h, l) = (hex(h).unwrap_or(0), hex(l).unwrap_or(0));
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_uris() {
        assert_eq!(
            path_of_uri("file:///home/a/Mes%20Loadouts/cs2.toml").unwrap(),
            PathBuf::from("/home/a/Mes Loadouts/cs2.toml")
        );
        assert_eq!(
            path_of_uri("file:///tmp/%C3%A9t%C3%A9.toml").unwrap(),
            PathBuf::from("/tmp/été.toml")
        );
        // « % » isolé : gardé tel quel.
        assert_eq!(path_of_uri("file:///a%2").unwrap(), PathBuf::from("/a%2"));
        assert!(path_of_uri("sftp://host/x.toml").is_err());
    }

    #[test]
    fn request_path_uses_escaped_sender() {
        assert_eq!(request_sender(":1.42"), "1_42");
    }
}

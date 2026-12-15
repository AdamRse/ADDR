//! Stockage des Loadouts : un fichier `<id>.toml` par Loadout dans `~/.config/addr/loadouts/`.
//!
//! Écritures atomiques (fichier temporaire puis renommage) : un fichier n'est jamais à moitié écrit.
//! Le Loadout « Défaut » (`default.toml`) est créé s'il manque et ne peut pas être supprimé.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::backup::BackupError;
use crate::format::{FormatError, MAX_FILE_SIZE};
use crate::id::{InvalidId, LoadoutId};
use crate::loadout::Loadout;
use crate::validate::ValidationErrors;

mod backup;
mod config;
mod import;
mod loadouts;

pub use backup::Restored;
#[cfg(feature = "foreign")]
pub use import::MAX_FOREIGN_SIZE;
pub use import::{ImportOptions, ImportReport, Imported};

/// Nom du Loadout « Défaut » à sa création.
pub const DEFAULT_NAME: &str = "Défaut";
/// Essais max. pour trouver un nom ou un identifiant libre.
const MAX_SUFFIX: u32 = 1_000;

/// Erreur de stockage.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    /// Dossier de configuration introuvable (`$HOME` absent).
    #[error("dossier de configuration introuvable ($HOME ou $XDG_CONFIG_HOME)")]
    NoConfigDir,
    /// Erreur d'entrée/sortie sur un fichier.
    #[error("{} : {error}", path.display())]
    Io {
        /// Fichier concerné.
        path: PathBuf,
        /// Erreur système (incluse dans le message, pas en `source`, pour ne pas l'afficher deux fois).
        error: io::Error,
    },
    /// Fichier illisible ou invalide.
    #[error("{origin} : {error}")]
    Format {
        /// Fichier ou source (« import »).
        origin: String,
        /// Détail (inclus dans le message).
        error: FormatError,
    },
    /// Loadout absent.
    #[error("Loadout « {0} » introuvable")]
    NotFound(LoadoutId),
    /// Un autre Loadout porte déjà ce nom.
    #[error("un Loadout s'appelle déjà « {0} »")]
    NameTaken(String),
    /// Tentative de suppression du Loadout « Défaut ».
    #[error("le Loadout « Défaut » ne peut pas être supprimé")]
    DefaultProtected,
    /// Identifiant mal formé (fichier mal nommé dans le dossier).
    #[error(transparent)]
    InvalidId(#[from] InvalidId),
    /// Règles du modèle non respectées.
    #[error(transparent)]
    Invalid(#[from] ValidationErrors),
    /// Le Loadout importé lance des commandes : import à confirmer (`allow_commands`).
    /// Contient les commandes, une par élément (« side_3 : obs --startreplaybuffer »).
    #[error("ce Loadout lance des commandes :\n  {}", .0.join("\n  "))]
    CommandsNeedConfirmation(Vec<String>),
    /// Aucun nom ou identifiant libre trouvé.
    #[error("impossible de trouver un nom libre pour « {0} »")]
    NoFreeName(String),
    /// Image de profil refusée (PNG attendu, taille bornée).
    #[error("image de profil invalide (PNG de {} Kio max. attendu)", crate::image::MAX_IMAGE_SIZE / 1024)]
    InvalidImage,
    /// Sauvegarde refusée.
    #[error(transparent)]
    Backup(#[from] BackupError),
    /// Fichier à importer non reconnu.
    #[error(
        "fichier non reconnu : archive ADDR (.addr), export ckb-next (.ckb) ou iCue (.cueprofile) attendu"
    )]
    Unrecognized,
    /// Export demandé sans aucun Loadout.
    #[error("aucun Loadout à exporter")]
    NothingToExport,
    /// Export ckb-next ou iCue illisible.
    #[cfg(feature = "foreign")]
    #[error(transparent)]
    Foreign(#[from] crate::foreign::ForeignError),
}

type Result<T> = std::result::Result<T, StoreError>;

/// Un fichier du dossier des Loadouts, lisible ou non.
#[derive(Debug)]
pub struct Entry {
    /// Nom du fichier sans `.toml`.
    pub id: String,
    /// Contenu, ou l'erreur qui empêche de le lire.
    pub loadout: Result<Loadout>,
}

/// Accès aux fichiers de configuration d'ADDR.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Ouvre `$XDG_CONFIG_HOME/addr` (par défaut `~/.config/addr`).
    pub fn open_default() -> Result<Self> {
        let dirs = directories::BaseDirs::new().ok_or(StoreError::NoConfigDir)?;
        Self::open(dirs.config_dir().join("addr"))
    }

    /// Ouvre (et crée si besoin) un dossier de configuration, et garantit le Loadout « Défaut ».
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let store = Self { root: root.into() };
        let dir = store.loadouts_dir();
        fs::create_dir_all(&dir).map_err(|error| StoreError::Io { path: dir, error })?;
        let default = LoadoutId::default_id();
        if !store.exists(&default) {
            store.write(&default, &Loadout::new(DEFAULT_NAME))?;
        }
        Ok(store)
    }

    /// Dossier racine (`~/.config/addr`).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Dossier des Loadouts.
    pub fn loadouts_dir(&self) -> PathBuf {
        self.root.join("loadouts")
    }

    /// Chemin du fichier d'un Loadout.
    pub fn path_of(&self, id: &LoadoutId) -> PathBuf {
        self.loadouts_dir().join(format!("{id}.toml"))
    }

    /// Enregistre un Loadout importé (validé), en gérant les conflits de nom.
    pub(crate) fn import_loadout(
        &self,
        mut loadout: Loadout,
        opts: &ImportOptions,
    ) -> Result<Imported> {
        loadout.validate().map_err(ValidationErrors)?;
        let commands: Vec<String> = loadout
            .commands()
            .map(|(b, c)| format!("{b} : {c}"))
            .collect();
        if !commands.is_empty() && !opts.allow_commands {
            return Err(StoreError::CommandsNeedConfirmation(commands));
        }
        let replace = opts.replace;
        let wanted = loadout.name.clone();

        if let Some(existing) = self.find_by_name(&wanted)? {
            if replace {
                self.write(&existing, &loadout)?;
                return Ok(Imported {
                    id: existing,
                    name: wanted,
                    renamed: false,
                    replaced: true,
                });
            }
            loadout.name = self.free_name(&wanted)?;
        }
        let id = self.insert(&loadout)?;
        Ok(Imported {
            id,
            renamed: loadout.name != wanted,
            name: loadout.name,
            replaced: false,
        })
    }
}

/// Lit un fichier texte en refusant ceux de plus de [`MAX_FILE_SIZE`] octets.
fn read_limited(path: &Path) -> Result<String> {
    read_text(path, MAX_FILE_SIZE)
}

/// Lit un fichier texte en refusant ceux de plus de `max` octets.
fn read_text(path: &Path, max: u64) -> Result<String> {
    let io_err = |error| StoreError::Io {
        path: path.to_owned(),
        error,
    };
    let mut text = String::new();
    fs::File::open(path)
        .map_err(io_err)?
        .take(max + 1)
        .read_to_string(&mut text)
        .map_err(io_err)?;
    if text.len() as u64 > max {
        return Err(StoreError::Format {
            origin: path.display().to_string(),
            error: FormatError::TooLarge,
        });
    }
    Ok(text)
}

/// Écrit dans `.<nom>.tmp` puis renomme : le fichier final est toujours complet.
pub(crate) fn write_atomic(path: &Path, text: impl AsRef<[u8]>) -> Result<()> {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    fs::write(&tmp, text).map_err(|error| StoreError::Io {
        path: tmp.clone(),
        error,
    })?;
    fs::rename(&tmp, path).map_err(|error| StoreError::Io {
        path: path.to_owned(),
        error,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Dossier temporaire supprimé à la fin du test.
    pub(crate) struct TempDir(pub(crate) PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("addr-core-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn store() -> (TempDir, Store) {
        let tmp = TempDir::new();
        let store = Store::open(&tmp.0).unwrap();
        (tmp, store)
    }

    /// Store dans un dossier temporaire (pour les tests des autres modules).
    pub(crate) fn temp_store() -> (TempDir, Store) {
        store()
    }

    pub(crate) fn id(s: &str) -> LoadoutId {
        s.parse().unwrap()
    }
}

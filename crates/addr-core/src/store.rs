//! Stockage des Loadouts : un fichier `<id>.toml` par Loadout dans `~/.config/addr/loadouts/`.
//!
//! Écritures atomiques (fichier temporaire puis renommage) : un fichier n'est jamais à moitié écrit.
//! Le Loadout « Défaut » (`default.toml`) est créé s'il manque et ne peut pas être supprimé.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::backup::{BACKUP_FORMAT, BACKUP_VERSION, BackupError, BackupFile, MAX_BACKUP_SIZE};
use crate::config::{CONFIG_SCHEMA_VERSION, Config, PollingRate};
use crate::format::{self, FormatError, MAX_FILE_SIZE};
use crate::id::{InvalidId, LoadoutId};
use crate::keyboard_layout::KeyboardLayout;
use crate::loadout::Loadout;
use crate::validate::{Limits, ValidationErrors};
use crate::window::WindowRules;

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

/// Options d'import.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Remplace le nom contenu dans le fichier.
    pub name: Option<String>,
    /// Écrase le Loadout de même nom au lieu de renommer l'import.
    pub replace: bool,
    /// Accepte un Loadout qui lance des commandes (action `Exec`) ; sinon l'import est refusé
    /// par [`StoreError::CommandsNeedConfirmation`], sans rien écrire.
    pub allow_commands: bool,
}

/// Résultat d'un import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// Identifiant attribué.
    pub id: LoadoutId,
    /// Nom final.
    pub name: String,
    /// `true` si le nom a été changé pour éviter un conflit.
    pub renamed: bool,
    /// `true` si un Loadout existant a été écrasé (`replace`).
    pub replaced: bool,
}

/// Résultat d'un import pouvant créer plusieurs Loadouts (exports ckb-next et iCue).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Loadouts créés ou remplacés, dans l'ordre du fichier.
    pub imported: Vec<Imported>,
    /// Éléments ignorés ou à vérifier (vide pour un fichier ADDR).
    pub warnings: Vec<String>,
    /// Logiciel d'origine (« ckb-next », « iCue ») ; `None` pour un fichier ADDR.
    pub source: Option<&'static str>,
}

/// Résultat d'une restauration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// Nombre de Loadouts restaurés.
    pub loadouts: usize,
    /// Copie de l'état d'avant la restauration (pour revenir en arrière).
    pub previous: PathBuf,
}

/// Taille maximale d'un export étranger (un profil iCue contient beaucoup d'éclairage).
#[cfg(feature = "foreign")]
pub const MAX_FOREIGN_SIZE: u64 = 16 * 1024 * 1024;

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

    /// `true` si le fichier du Loadout existe.
    pub fn exists(&self, id: &LoadoutId) -> bool {
        self.path_of(id).is_file()
    }

    /// Tous les fichiers `.toml` du dossier, triés par identifiant (ordre de `LoadoutNext`).
    pub fn list(&self) -> Result<Vec<Entry>> {
        let mut entries: Vec<Entry> = self
            .file_stems()?
            .into_iter()
            .map(|stem| {
                let loadout = stem
                    .parse::<LoadoutId>()
                    .map_err(StoreError::from)
                    .and_then(|id| self.load(&id));
                Entry { id: stem, loadout }
            })
            .collect();
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(entries)
    }

    /// Règles de fenêtre de tous les Loadouts lisibles (les fichiers invalides sont ignorés).
    pub fn window_rules(&self) -> Result<WindowRules> {
        let entries = self
            .list()?
            .into_iter()
            .filter_map(|e| {
                let id = e.id.parse::<LoadoutId>().ok()?;
                Some((id, e.loadout.ok()?.window_classes))
            })
            .collect();
        Ok(WindowRules::new(entries))
    }

    /// Identifiants valides, triés.
    pub fn ids(&self) -> Result<Vec<LoadoutId>> {
        let mut ids: Vec<LoadoutId> = self
            .file_stems()?
            .into_iter()
            .filter_map(|s| s.parse().ok())
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// Lit et valide un Loadout.
    pub fn load(&self, id: &LoadoutId) -> Result<Loadout> {
        let path = self.path_of(id);
        if !path.is_file() {
            return Err(StoreError::NotFound(id.clone()));
        }
        let text = read_limited(&path)?;
        format::parse(&text).map_err(|error| StoreError::Format {
            origin: path.display().to_string(),
            error,
        })
    }

    /// Enregistre un Loadout existant ou nouveau sous `id` (validation + nom unique).
    pub fn save(&self, id: &LoadoutId, loadout: &Loadout) -> Result<()> {
        loadout.validate().map_err(ValidationErrors)?;
        if let Some(other) = self.find_by_name(&loadout.name)?
            && &other != id
        {
            return Err(StoreError::NameTaken(loadout.name.clone()));
        }
        self.write(id, loadout)
    }

    /// Crée un Loadout vide et renvoie son identifiant.
    pub fn create(&self, name: &str) -> Result<LoadoutId> {
        self.insert(&Loadout::new(name))
    }

    /// Ajoute un nouveau Loadout (identifiant tiré du nom, dédoublonné).
    pub fn insert(&self, loadout: &Loadout) -> Result<LoadoutId> {
        loadout.validate().map_err(ValidationErrors)?;
        if self.find_by_name(&loadout.name)?.is_some() {
            return Err(StoreError::NameTaken(loadout.name.clone()));
        }
        let id = self.free_id(&loadout.name)?;
        self.write(&id, loadout)?;
        // Image laissée par un ancien Loadout du même identifiant : pas la sienne.
        self.remove_image(&id)?;
        Ok(id)
    }

    /// Copie un Loadout sous un nouveau nom.
    pub fn duplicate(&self, id: &LoadoutId, new_name: &str) -> Result<LoadoutId> {
        let mut copy = self.load(id)?;
        copy.name = new_name.to_owned();
        let new = self.insert(&copy)?;
        if let Some(png) = self.image(id)? {
            self.set_image(&new, Some(&png))?;
        }
        Ok(new)
    }

    /// Renomme un Loadout (son identifiant et son fichier ne changent pas).
    pub fn rename(&self, id: &LoadoutId, new_name: &str) -> Result<()> {
        let mut loadout = self.load(id)?;
        loadout.name = new_name.to_owned();
        self.save(id, &loadout)
    }

    /// Supprime un Loadout. « Défaut » est protégé ; si le Loadout était actif, « Défaut » le devient.
    pub fn remove(&self, id: &LoadoutId) -> Result<()> {
        if id.is_default() {
            return Err(StoreError::DefaultProtected);
        }
        let path = self.path_of(id);
        if !path.is_file() {
            return Err(StoreError::NotFound(id.clone()));
        }
        fs::remove_file(&path).map_err(|error| StoreError::Io { path, error })?;
        self.remove_image(id)?;
        if self.read_config()?.active_loadout.as_ref() == Some(id) {
            self.set_active(&LoadoutId::default_id())?;
        }
        Ok(())
    }

    /// Contenu d'export : fichier TOML autonome et canonique.
    pub fn export(&self, id: &LoadoutId) -> Result<String> {
        let loadout = self.load(id)?;
        format::to_toml(&loadout).map_err(|error| StoreError::Format {
            origin: id.to_string(),
            error,
        })
    }

    /// Importe un fichier (taille bornée), cf. [`Store::import_str`].
    pub fn import_file(&self, path: &Path, opts: &ImportOptions) -> Result<Imported> {
        let text = read_limited(path)?;
        self.import_str(&text, opts).map_err(|e| match e {
            StoreError::Format { error, .. } => StoreError::Format {
                origin: path.display().to_string(),
                error,
            },
            other => other,
        })
    }

    /// Importe un fichier ADDR (`.toml`) ou un export ckb-next (`.ckb`) / iCue (`.cueprofile`),
    /// reconnu d'après son contenu. Un export ckb-next peut créer plusieurs Loadouts ;
    /// `opts.name` ne s'applique alors qu'à un import d'un seul Loadout.
    #[cfg(feature = "foreign")]
    pub fn import_any_file(&self, path: &Path, opts: &ImportOptions) -> Result<ImportReport> {
        let io_err = |error| StoreError::Io {
            path: path.to_owned(),
            error,
        };
        let mut data = Vec::new();
        fs::File::open(path)
            .map_err(io_err)?
            .take(MAX_FOREIGN_SIZE + 1)
            .read_to_end(&mut data)
            .map_err(io_err)?;
        if let Some((text, picture)) = crate::archive::read(&data) {
            let mut warnings = Vec::new();
            let imported = self
                .import_archive(&text, picture.as_deref(), opts, &mut warnings)
                .map_err(|e| match e {
                    StoreError::Format { error, .. } => {
                        crate::archive::format_error(&path.display().to_string(), error)
                    }
                    other => other,
                })?;
            return Ok(ImportReport {
                imported: vec![imported],
                warnings,
                ..ImportReport::default()
            });
        }
        let Some(source) = crate::foreign::detect(&data) else {
            let imported = self.import_file(path, opts)?;
            return Ok(ImportReport {
                imported: vec![imported],
                ..ImportReport::default()
            });
        };
        if data.len() as u64 > MAX_FOREIGN_SIZE {
            return Err(StoreError::Format {
                origin: path.display().to_string(),
                error: FormatError::TooLarge,
            });
        }
        let conversion = crate::foreign::convert(source, &data)?;
        let single = conversion.loadouts.len() == 1;
        let mut report = ImportReport {
            warnings: conversion.warnings,
            source: Some(source.name()),
            ..ImportReport::default()
        };
        for mut loadout in conversion.loadouts {
            if let Some(name) = opts.name.as_ref().filter(|_| single) {
                loadout.name = name.clone();
            }
            report.imported.push(self.import_loadout(loadout, opts)?);
        }
        Ok(report)
    }

    /// Importe un Loadout. Fichier invalide : refusé sans rien écrire.
    /// Conflit de nom : « Nom (2) » (ou écrasement si `opts.replace`).
    pub fn import_str(&self, text: &str, opts: &ImportOptions) -> Result<Imported> {
        let mut loadout = format::parse(text).map_err(|error| StoreError::Format {
            origin: "import".to_owned(),
            error,
        })?;
        if let Some(name) = &opts.name {
            loadout.name = name.clone();
        }
        self.import_loadout(loadout, opts)
    }

    /// Enregistre un Loadout importé (validé), en gérant les conflits de nom.
    fn import_loadout(&self, mut loadout: Loadout, opts: &ImportOptions) -> Result<Imported> {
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

    /// Loadout actif (« Défaut » si aucun n'est choisi ou si celui choisi a disparu).
    pub fn active(&self) -> Result<LoadoutId> {
        Ok(self
            .read_config()?
            .active_loadout
            .filter(|id| self.exists(id))
            .unwrap_or_else(LoadoutId::default_id))
    }

    /// Choisit le Loadout actif (il doit exister).
    pub fn set_active(&self, id: &LoadoutId) -> Result<()> {
        if !self.exists(id) {
            return Err(StoreError::NotFound(id.clone()));
        }
        let mut config = self.read_config()?;
        config.active_loadout = Some(id.clone());
        self.write_config(config)
    }

    /// Fixe le layout clavier à la main, ou revient à la détection automatique (`None`).
    pub fn set_keyboard_layout(&self, layout: Option<KeyboardLayout>) -> Result<()> {
        self.update_config(|c| c.keyboard_layout = layout).map(drop)
    }

    /// Impose un polling rate à la souris, ou laisse le sien (`None`).
    pub fn set_polling_rate(&self, rate: Option<PollingRate>) -> Result<()> {
        self.update_config(|c| c.polling_rate = rate).map(drop)
    }

    /// Modifie `config.toml` (lecture, modification, écriture atomique) et renvoie le résultat.
    /// Les autres réglages sont conservés.
    pub fn update_config(&self, change: impl FnOnce(&mut Config)) -> Result<Config> {
        let mut config = self.read_config()?;
        change(&mut config);
        self.write_config(config.clone())?;
        Ok(config)
    }

    fn write_config(&self, mut config: Config) -> Result<()> {
        config.schema_version = CONFIG_SCHEMA_VERSION;
        let text = toml::to_string(&config).map_err(|e| StoreError::Format {
            origin: "config.toml".to_owned(),
            error: FormatError::Toml(e.to_string()),
        })?;
        write_atomic(&self.root.join("config.toml"), &text)
    }

    /// Lit `config.toml` (valeurs par défaut s'il n'existe pas).
    pub fn read_config(&self) -> Result<Config> {
        let path = self.root.join("config.toml");
        if !path.is_file() {
            return Ok(Config::default());
        }
        let text = read_limited(&path)?;
        toml::from_str(&text).map_err(|e| StoreError::Format {
            origin: path.display().to_string(),
            error: FormatError::Toml(e.to_string()),
        })
    }

    /// Dossier des copies automatiques (`~/.config/addr/backups`).
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// Sauvegarde complète (voir [`crate::backup`]) : réglages et Loadouts lisibles. Renvoie
    /// aussi les identifiants des fichiers illisibles, omis.
    pub fn backup(&self) -> Result<(String, Vec<String>)> {
        let mut file = BackupFile {
            format: BACKUP_FORMAT.to_owned(),
            version: BACKUP_VERSION,
            created_by: format!("ADDR {}", env!("CARGO_PKG_VERSION")),
            config: self.read_config()?,
            loadouts: Default::default(),
        };
        let mut skipped = Vec::new();
        for entry in self.list()? {
            let Ok(loadout) = entry.loadout else {
                skipped.push(entry.id);
                continue;
            };
            let table = format::to_toml(&loadout)
                .ok()
                .and_then(|text| toml::from_str::<toml::Table>(&text).ok());
            match table {
                Some(t) => {
                    file.loadouts.insert(entry.id, t);
                }
                None => skipped.push(entry.id),
            }
        }
        let text = toml::to_string(&file).map_err(|e| StoreError::Format {
            origin: "sauvegarde".to_owned(),
            error: FormatError::Toml(e.to_string()),
        })?;
        Ok((text, skipped))
    }

    /// Restaure une sauvegarde lue dans un fichier (taille bornée), cf. [`Store::restore`].
    pub fn restore_file(&self, path: &Path) -> Result<Restored> {
        self.restore(&read_text(path, MAX_BACKUP_SIZE)?)
    }

    /// Remplace les réglages et les Loadouts par ceux d'une sauvegarde. Tout est validé avant
    /// la moindre écriture ; l'état actuel est d'abord copié dans [`Store::backups_dir`].
    /// Les Loadouts lisibles absents de la sauvegarde sont supprimés (sauf « Défaut ») ; les
    /// fichiers illisibles sont laissés en place.
    pub fn restore(&self, text: &str) -> Result<Restored> {
        let file = BackupFile::parse(text)?;
        let mut loadouts = Vec::with_capacity(file.loadouts.len());
        let mut names = HashSet::new();
        for (id, table) in &file.loadouts {
            let bad = |reason: String| BackupError::Loadout {
                id: id.clone(),
                reason,
            };
            let lid: LoadoutId = id.parse().map_err(|e: InvalidId| bad(e.to_string()))?;
            let text = toml::to_string(table).map_err(|e| bad(e.to_string()))?;
            let loadout = format::parse(&text).map_err(|e| bad(e.to_string()))?;
            if !names.insert(loadout.name.to_lowercase()) {
                return Err(BackupError::DuplicateName(loadout.name).into());
            }
            loadouts.push((lid, loadout));
        }

        let previous = self.write_backup("before-restore")?;
        let kept: HashSet<&LoadoutId> = loadouts.iter().map(|(id, _)| id).collect();
        for entry in self.list()? {
            if let (Ok(_), Ok(id)) = (&entry.loadout, entry.id.parse::<LoadoutId>())
                && !id.is_default()
                && !kept.contains(&id)
            {
                let path = self.path_of(&id);
                fs::remove_file(&path).map_err(|error| StoreError::Io { path, error })?;
                self.remove_image(&id)?;
            }
        }
        for (id, loadout) in &loadouts {
            self.write(id, loadout)?;
        }
        self.write_config(file.config)?;
        Ok(Restored {
            loadouts: loadouts.len(),
            previous,
        })
    }

    /// Écrit une sauvegarde datée dans [`Store::backups_dir`] et renvoie son chemin.
    fn write_backup(&self, prefix: &str) -> Result<PathBuf> {
        let dir = self.backups_dir();
        fs::create_dir_all(&dir).map_err(|error| StoreError::Io {
            path: dir.clone(),
            error,
        })?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let path = dir.join(crate::backup::dated_name(prefix, now));
        write_atomic(&path, &self.backup()?.0)?;
        Ok(path)
    }

    /// Identifiant du Loadout qui porte ce nom (insensible à la casse), parmi les fichiers lisibles.
    pub fn find_by_name(&self, name: &str) -> Result<Option<LoadoutId>> {
        let wanted = name.trim().to_lowercase();
        for entry in self.list()? {
            if let (Ok(l), Ok(id)) = (&entry.loadout, entry.id.parse::<LoadoutId>())
                && l.name.to_lowercase() == wanted
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Premier nom libre : « Nom (2) », « Nom (3) »… (tronqué pour tenir dans la limite).
    fn free_name(&self, name: &str) -> Result<String> {
        for n in 2..MAX_SUFFIX {
            let suffix = format!(" ({n})");
            let room = Limits::NAME_MAX - suffix.chars().count();
            let base: String = name.chars().take(room).collect();
            let candidate = format!("{}{suffix}", base.trim_end());
            if self.find_by_name(&candidate)?.is_none() {
                return Ok(candidate);
            }
        }
        Err(StoreError::NoFreeName(name.to_owned()))
    }

    /// Premier identifiant libre tiré du nom : `cs2`, `cs2-2`, `cs2-3`…
    fn free_id(&self, name: &str) -> Result<LoadoutId> {
        let base = LoadoutId::slugify(name);
        if !self.exists(&base) {
            return Ok(base);
        }
        (2..MAX_SUFFIX)
            .map(|n| base.with_suffix(n))
            .find(|id| !self.exists(id))
            .ok_or_else(|| StoreError::NoFreeName(name.to_owned()))
    }

    fn write(&self, id: &LoadoutId, loadout: &Loadout) -> Result<()> {
        let text = format::to_toml(loadout).map_err(|error| StoreError::Format {
            origin: id.to_string(),
            error,
        })?;
        write_atomic(&self.path_of(id), &text)
    }

    /// Noms (sans `.toml`) des fichiers du dossier, fichiers cachés/temporaires exclus.
    fn file_stems(&self) -> Result<Vec<String>> {
        let dir = self.loadouts_dir();
        let io_err = |error| StoreError::Io {
            path: dir.clone(),
            error,
        };
        let mut stems = Vec::new();
        for entry in fs::read_dir(&dir).map_err(io_err)? {
            let path = entry.map_err(io_err)?.path();
            let is_toml = path.extension().is_some_and(|e| e == "toml");
            let stem = path.file_stem().and_then(|s| s.to_str());
            if let (true, Some(stem)) = (is_toml && path.is_file(), stem)
                && !stem.starts_with('.')
            {
                stems.push(stem.to_owned());
            }
        }
        Ok(stems)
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
    use crate::action::Action;
    use crate::button::Button;
    use crate::loadout::Binding;

    /// Dossier temporaire supprimé à la fin du test.
    pub(crate) struct TempDir(PathBuf);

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

    fn store() -> (TempDir, Store) {
        let tmp = TempDir::new();
        let store = Store::open(&tmp.0).unwrap();
        (tmp, store)
    }

    /// Store dans un dossier temporaire (pour les tests des autres modules).
    pub(crate) fn temp_store() -> (TempDir, Store) {
        store()
    }

    fn id(s: &str) -> LoadoutId {
        s.parse().unwrap()
    }

    #[test]
    fn backup_restores_exactly_and_keeps_a_copy() {
        let (_tmp, s) = store();
        let cs2 = s.create("CS2").unwrap();
        s.set_active(&cs2).unwrap();
        s.set_polling_rate(Some(PollingRate::Hz500)).unwrap();
        let (saved, skipped) = s.backup().unwrap();
        assert!(skipped.is_empty());

        // Changements après la sauvegarde : annulés par la restauration.
        let extra = s.create("Bureau").unwrap();
        s.rename(&cs2, "CS2 bis").unwrap();
        s.set_polling_rate(None).unwrap();
        fs::write(s.loadouts_dir().join("broken.toml"), "oops").unwrap();

        let restored = s.restore(&saved).unwrap();
        assert_eq!(restored.loadouts, 2);
        assert!(restored.previous.is_file());
        assert!(!s.exists(&extra));
        assert_eq!(s.load(&cs2).unwrap().name, "CS2");
        assert_eq!(s.active().unwrap(), cs2);
        assert_eq!(
            s.read_config().unwrap().polling_rate,
            Some(PollingRate::Hz500)
        );
        // Fichier illisible laissé en place.
        assert!(s.loadouts_dir().join("broken.toml").is_file());
        // La copie d'avant contient « Bureau » : on peut revenir en arrière.
        let back = fs::read_to_string(&restored.previous).unwrap();
        s.restore(&back).unwrap();
        assert!(s.exists(&extra));
    }

    #[test]
    fn importing_commands_needs_confirmation() {
        let (_tmp, s) = store();
        let text = "schema_version = 2\nname = \"OBS\"\n[bindings.side_3]\naction = { type = \"exec\", program = \"obs\", args = [\"--startreplaybuffer\"] }\n";
        let err = s.import_str(text, &ImportOptions::default()).unwrap_err();
        let StoreError::CommandsNeedConfirmation(cmds) = err else {
            panic!("{err:?}");
        };
        assert_eq!(cmds, ["side_3 : obs --startreplaybuffer"]);
        assert!(!s.exists(&id("obs")));
        let opts = ImportOptions {
            allow_commands: true,
            ..ImportOptions::default()
        };
        assert_eq!(s.import_str(text, &opts).unwrap().id, id("obs"));
    }

    #[test]
    fn invalid_backup_changes_nothing() {
        let (_tmp, s) = store();
        let cs2 = s.create("CS2").unwrap();
        let bad = "format = \"addr-backup\"\nversion = 1\n[loadouts.x]\nschema_version = 2\nname = \"\"\n";
        assert!(matches!(
            s.restore(bad),
            Err(StoreError::Backup(BackupError::Loadout { .. }))
        ));
        let dup = "format = \"addr-backup\"\nversion = 1\n[loadouts.a]\nschema_version = 2\nname = \"A\"\n[loadouts.b]\nschema_version = 2\nname = \"a\"\n";
        assert!(matches!(
            s.restore(dup),
            Err(StoreError::Backup(BackupError::DuplicateName(_)))
        ));
        assert!(s.exists(&cs2));
        assert!(!s.backups_dir().exists());
    }

    #[cfg(feature = "foreign")]
    #[test]
    fn imports_ckb_export_as_several_loadouts() {
        let (tmp, s) = store();
        let ini = "[x]\n1\\Name=Dota 2\n1\\Binding\\Keys\\thumb1=f4\n\
                   2\\Name=Défaut\n2\\Binding\\Keys\\thumb2=$program:x++0\n\
                   3\\Name=défaut\n3\\Binding\\Keys\\thumb3=g\nName=P\n";
        let file = tmp.0.join("export.ckb");
        let zip = crate::foreign::zip::build(&[("ckbprofile0.ini", ini.as_bytes())], true);
        fs::write(&file, zip).unwrap();
        let report = s.import_any_file(&file, &ImportOptions::default()).unwrap();
        assert_eq!(report.source, Some("ckb-next"));
        let names: Vec<&str> = report.imported.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Dota 2", "défaut (2)"]);
        assert!(report.imported[1].renamed);
        assert!(
            report
                .warnings
                .iter()
                .any(|w| w.contains("Défaut : side_2 ignoré"))
        );
        let dota = s.load(&report.imported[0].id).unwrap();
        assert!(dota.bindings.contains_key(&Button::Side1));

        // Fichier ADDR : même chemin que `import_file`.
        let toml = tmp.0.join("x.toml");
        fs::write(&toml, s.export(&id("default")).unwrap()).unwrap();
        let report = s.import_any_file(&toml, &ImportOptions::default()).unwrap();
        assert_eq!((report.source, report.imported.len()), (None, 1));

        fs::write(&file, b"PK\x03\x04 broken").unwrap();
        let err = s
            .import_any_file(&file, &ImportOptions::default())
            .unwrap_err();
        assert!(matches!(err, StoreError::Foreign(_)), "{err}");
    }

    #[test]
    fn open_creates_protected_default() {
        let (_tmp, s) = store();
        let def = LoadoutId::default_id();
        assert_eq!(s.ids().unwrap(), std::slice::from_ref(&def));
        assert_eq!(s.load(&def).unwrap().name, DEFAULT_NAME);
        assert!(matches!(s.remove(&def), Err(StoreError::DefaultProtected)));
        // Réouverture : « Défaut » modifié n'est pas écrasé.
        s.rename(&def, "Bureau").unwrap();
        let s = Store::open(s.root()).unwrap();
        assert_eq!(s.load(&def).unwrap().name, "Bureau");
    }

    #[test]
    fn crud() {
        let (_tmp, s) = store();
        let cs = s.create("Counter-Strike 2").unwrap();
        assert_eq!(cs, id("counter-strike-2"));
        assert!(s.path_of(&cs).is_file());

        let mut l = s.load(&cs).unwrap();
        l.bindings.insert(
            Button::Side1,
            Binding {
                label: "Grenade".into(),
                action: Action::Key {
                    key: "KEY_G".parse().unwrap(),
                    modifiers: vec![],
                },
            },
        );
        s.save(&cs, &l).unwrap();
        assert_eq!(s.load(&cs).unwrap(), l);

        s.rename(&cs, "CS2").unwrap();
        assert_eq!(s.load(&cs).unwrap().name, "CS2");
        assert!(s.exists(&cs), "renommer ne change pas l'identifiant");

        let copy = s.duplicate(&cs, "CS2 copie").unwrap();
        assert_eq!(copy, id("cs2-copie"));
        assert_eq!(s.load(&copy).unwrap().bindings, l.bindings);

        s.remove(&copy).unwrap();
        assert!(matches!(s.load(&copy), Err(StoreError::NotFound(_))));
        assert!(matches!(s.remove(&copy), Err(StoreError::NotFound(_))));
        assert_eq!(s.ids().unwrap(), [id("counter-strike-2"), id("default")]);
    }

    #[test]
    fn names_are_unique_case_insensitive() {
        let (_tmp, s) = store();
        s.create("Elden Ring").unwrap();
        assert!(matches!(
            s.create("elden ring"),
            Err(StoreError::NameTaken(_))
        ));
        assert!(matches!(s.create("Défaut"), Err(StoreError::NameTaken(_))));
        let other = s.create("Autre").unwrap();
        assert!(matches!(
            s.rename(&other, "ELDEN RING"),
            Err(StoreError::NameTaken(_))
        ));
        // Renommer sans changer de nom (ou juste la casse) est permis.
        s.rename(&other, "AUTRE").unwrap();
    }

    #[test]
    fn ids_are_deduplicated() {
        let (_tmp, s) = store();
        assert_eq!(s.create("CS 2").unwrap(), id("cs-2"));
        assert_eq!(s.create("CS-2").unwrap(), id("cs-2-2"));
        assert_eq!(s.create("Default").unwrap(), id("default-2"));
    }

    #[test]
    fn invalid_loadout_is_not_written() {
        let (_tmp, s) = store();
        let mut l = Loadout::new("x");
        l.bindings.insert(
            Button::Left,
            Binding {
                label: String::new(),
                action: Action::Disabled,
            },
        );
        assert!(matches!(s.insert(&l), Err(StoreError::Invalid(_))));
        assert!(matches!(s.create(""), Err(StoreError::Invalid(_))));
        assert_eq!(s.ids().unwrap().len(), 1);
    }

    #[test]
    fn export_import_round_trip_and_conflicts() {
        let (_tmp, s) = store();
        let cs = s.create("CS2").unwrap();
        let text = s.export(&cs).unwrap();
        assert!(
            !text.contains(&*s.root().to_string_lossy()),
            "pas de chemin absolu"
        );

        // Même nom : renommé automatiquement.
        let imp = s.import_str(&text, &ImportOptions::default()).unwrap();
        assert_eq!(
            imp,
            Imported {
                id: id("cs2-2"),
                name: "CS2 (2)".into(),
                renamed: true,
                replaced: false
            }
        );
        let imp = s.import_str(&text, &ImportOptions::default()).unwrap();
        assert_eq!((imp.id.as_str(), imp.name.as_str()), ("cs2-3", "CS2 (3)"));

        // Nom imposé.
        let opts = ImportOptions {
            name: Some("Mon CS".into()),
            replace: false,
            ..ImportOptions::default()
        };
        let imp = s.import_str(&text, &opts).unwrap();
        assert_eq!((imp.id.as_str(), imp.renamed), ("mon-cs", false));

        // Remplacement : garde l'identifiant existant.
        let mut changed = s.load(&cs).unwrap();
        changed.window_classes = vec![crate::window::WindowRule::exact("cs2")];
        let changed_text = format::to_toml(&changed).unwrap();
        let opts = ImportOptions {
            name: None,
            replace: true,
            ..ImportOptions::default()
        };
        let imp = s.import_str(&changed_text, &opts).unwrap();
        assert_eq!((imp.id, imp.replaced), (cs.clone(), true));
        assert_eq!(s.load(&cs).unwrap(), changed);
    }

    #[test]
    fn import_rejects_invalid_files_without_writing() {
        let (tmp, s) = store();
        let before = s.ids().unwrap();
        for text in [
            "",
            "schema_version = 9\nname = \"x\"",
            "schema_version = 1\nname = \"\"",
        ] {
            assert!(s.import_str(text, &ImportOptions::default()).is_err());
        }
        let opts = ImportOptions {
            name: Some(" ".into()),
            replace: false,
            ..ImportOptions::default()
        };
        assert!(
            s.import_str("schema_version = 1\nname = \"x\"", &opts)
                .is_err()
        );

        let big = tmp.0.join("big.toml");
        fs::write(&big, "#".repeat(MAX_FILE_SIZE as usize + 10)).unwrap();
        let err = s.import_file(&big, &ImportOptions::default()).unwrap_err();
        assert!(err.to_string().contains("big.toml"), "{err}");
        assert_eq!(s.ids().unwrap(), before);
    }

    #[test]
    fn active_loadout() {
        let (_tmp, s) = store();
        let def = LoadoutId::default_id();
        assert_eq!(s.active().unwrap(), def);
        let cs = s.create("CS2").unwrap();
        s.set_active(&cs).unwrap();
        assert_eq!(s.active().unwrap(), cs);
        assert!(matches!(
            s.set_active(&id("nope")),
            Err(StoreError::NotFound(_))
        ));
        s.remove(&cs).unwrap();
        assert_eq!(s.active().unwrap(), def);
        assert_eq!(s.read_config().unwrap().active_loadout, Some(def));
    }

    #[test]
    fn keyboard_layout_setting_keeps_other_fields() {
        let (tmp, s) = store();
        let cs = s.create("CS2").unwrap();
        s.set_active(&cs).unwrap();
        let de: KeyboardLayout = "de(nodeadkeys)".parse().unwrap();
        s.set_keyboard_layout(Some(de.clone())).unwrap();
        let text = fs::read_to_string(tmp.0.join("config.toml")).unwrap();
        assert!(
            text.contains("keyboard_layout = \"de(nodeadkeys)\""),
            "{text}"
        );
        let config = s.read_config().unwrap();
        assert_eq!(config.keyboard_layout, Some(de));
        assert_eq!(config.active_loadout, Some(cs));
        s.set_keyboard_layout(None).unwrap();
        assert_eq!(s.read_config().unwrap().keyboard_layout, None);
        fs::write(tmp.0.join("config.toml"), "keyboard_layout = \"f r\"\n").unwrap();
        assert!(s.read_config().is_err());
    }

    #[test]
    fn update_config_keeps_other_fields() {
        let (tmp, s) = store();
        fs::write(
            tmp.0.join("config.toml"),
            "language = \"en\"\n[theme]\naccent = \"#ff0000\"\n",
        )
        .unwrap();
        let c = s.update_config(|c| c.check_updates = Some(false)).unwrap();
        assert_eq!(c.check_updates, Some(false));
        let c = s.read_config().unwrap();
        assert_eq!(c.language.as_deref(), Some("en"));
        assert!(c.theme.contains_key("accent"));
        assert!(!c.checks_updates());
    }

    #[test]
    fn list_reports_broken_files_and_ignores_others() {
        let (_tmp, s) = store();
        let dir = s.loadouts_dir();
        fs::write(dir.join("broken.toml"), "nope [").unwrap();
        fs::write(dir.join("Bad Name.toml"), "").unwrap();
        fs::write(dir.join(".hidden.toml"), "").unwrap();
        fs::write(dir.join("notes.txt"), "").unwrap();
        let entries = s.list().unwrap();
        let ids: Vec<_> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["Bad Name", "broken", "default"]);
        assert!(matches!(entries[0].loadout, Err(StoreError::InvalidId(_))));
        assert!(matches!(entries[1].loadout, Err(StoreError::Format { .. })));
        assert!(entries[2].loadout.is_ok());
        assert!(s.window_rules().unwrap().is_empty());
        // Un fichier cassé n'empêche pas de créer d'autres Loadouts.
        s.create("Ok").unwrap();
    }
}

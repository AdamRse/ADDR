//! Sauvegarde et restauration de toute la configuration.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::backup::{BACKUP_FORMAT, BACKUP_VERSION, BackupError, BackupFile, MAX_BACKUP_SIZE};
use crate::format::{self, FormatError};
use crate::id::{InvalidId, LoadoutId};

use super::{Result, Store, StoreError, read_text, write_atomic};

/// Résultat d'une restauration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// Nombre de Loadouts restaurés.
    pub loadouts: usize,
    /// Copie de l'état d'avant la restauration (pour revenir en arrière).
    pub previous: PathBuf,
}

impl Store {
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
    pub(super) fn write_backup(&self, prefix: &str) -> Result<PathBuf> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PollingRate;
    use crate::store::tests::*;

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
}

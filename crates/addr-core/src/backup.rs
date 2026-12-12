//! Sauvegarde complète en un seul fichier TOML : réglages (`config.toml`) et tous les
//! Loadouts lisibles. Écrite par [`crate::Store::backup`], relue par [`crate::Store::restore`].
//!
//! ```toml
//! format = "addr-backup"
//! version = 1
//! created_by = "ADDR 0.2.0"
//!
//! [config]
//! active_loadout = "cs2"
//!
//! [loadouts.cs2]          # identifiant = nom du fichier
//! schema_version = 2
//! name = "CS2"
//! ```

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;

/// Valeur du champ `format`, qui reconnaît une sauvegarde ADDR.
pub const BACKUP_FORMAT: &str = "addr-backup";

/// Version courante du format de sauvegarde.
pub const BACKUP_VERSION: u32 = 1;

/// Taille maximale d'une sauvegarde lue (plusieurs Loadouts de 1 Mo au plus chacun).
pub const MAX_BACKUP_SIZE: u64 = 16 * 1024 * 1024;

/// Contenu du fichier de sauvegarde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackupFile {
    /// Toujours [`BACKUP_FORMAT`].
    pub format: String,
    /// Version du format ([`BACKUP_VERSION`]).
    pub version: u32,
    /// Programme qui l'a écrite (information seulement).
    #[serde(default)]
    pub created_by: String,
    /// Réglages globaux.
    #[serde(default)]
    pub config: Config,
    /// Loadouts par identifiant, chacun au format d'un fichier de Loadout.
    #[serde(default)]
    pub loadouts: BTreeMap<String, toml::Table>,
}

/// Sauvegarde refusée (rien n'a été modifié).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BackupError {
    /// Pas une sauvegarde ADDR (syntaxe ou champ `format`).
    #[error("ce fichier n'est pas une sauvegarde ADDR : {0}")]
    NotABackup(String),
    /// Écrite par une version plus récente d'ADDR.
    #[error("sauvegarde au format v{0}, créée par une version plus récente d'ADDR")]
    TooNew(u32),
    /// Un Loadout de la sauvegarde est invalide.
    #[error("Loadout « {id} » : {reason}")]
    Loadout {
        /// Identifiant dans la sauvegarde.
        id: String,
        /// Raison, lisible.
        reason: String,
    },
    /// Deux Loadouts portent le même nom.
    #[error("deux Loadouts s'appellent « {0} »")]
    DuplicateName(String),
}

impl BackupFile {
    /// Lit une sauvegarde et vérifie son en-tête (les Loadouts sont validés à la restauration).
    pub fn parse(text: &str) -> Result<Self, BackupError> {
        let file: Self =
            toml::from_str(text).map_err(|e| BackupError::NotABackup(e.message().to_owned()))?;
        if file.format != BACKUP_FORMAT {
            return Err(BackupError::NotABackup(format!(
                "format « {} » au lieu de « {BACKUP_FORMAT} »",
                file.format
            )));
        }
        if file.version > BACKUP_VERSION {
            return Err(BackupError::TooNew(file.version));
        }
        Ok(file)
    }
}

/// Nom d'une sauvegarde datée (`<prefixe>-2026-12-12_143005.toml`, heure UTC).
pub fn dated_name(prefix: &str, unix_secs: u64) -> String {
    let days = unix_secs / 86_400;
    let rest = unix_secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{prefix}-{y:04}-{m:02}-{d:02}_{:02}{:02}{:02}.toml",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Date (année, mois, jour) d'un nombre de jours depuis le 1er janvier 1970 (algorithme
/// « days from civil » de Howard Hinnant, calendrier grégorien).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_formatted_in_utc() {
        assert_eq!(dated_name("x", 0), "x-1970-01-01_000000.toml");
        // 2024-02-29 23:59:59 UTC (année bissextile).
        assert_eq!(
            dated_name("before-restore", 1_709_251_199),
            "before-restore-2024-02-29_235959.toml"
        );
        assert_eq!(dated_name("x", 1_765_497_600), "x-2025-12-12_000000.toml");
    }

    #[test]
    fn header_is_checked() {
        assert!(matches!(
            BackupFile::parse("name = \"CS2\""),
            Err(BackupError::NotABackup(_))
        ));
        assert!(matches!(
            BackupFile::parse("format = \"other\"\nversion = 1"),
            Err(BackupError::NotABackup(_))
        ));
        assert_eq!(
            BackupFile::parse("format = \"addr-backup\"\nversion = 9"),
            Err(BackupError::TooNew(9))
        );
        let ok = BackupFile::parse("format = \"addr-backup\"\nversion = 1").unwrap();
        assert!(ok.loadouts.is_empty());
    }
}

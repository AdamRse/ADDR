//! Export et import de Loadouts (fichiers ADDR et, avec `foreign`, exports étrangers).

#[cfg(feature = "foreign")]
use std::fs;
#[cfg(feature = "foreign")]
use std::io::Read;
#[cfg(feature = "foreign")]
use std::path::Path;

use crate::format;
#[cfg(feature = "foreign")]
use crate::format::FormatError;
use crate::id::LoadoutId;

use super::{Result, Store, StoreError};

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

/// Taille maximale d'un export étranger (un profil iCue contient beaucoup d'éclairage).
#[cfg(feature = "foreign")]
pub const MAX_FOREIGN_SIZE: u64 = 16 * 1024 * 1024;

impl Store {
    /// Contenu d'export : fichier TOML autonome et canonique.
    pub fn export(&self, id: &LoadoutId) -> Result<String> {
        let loadout = self.load(id)?;
        format::to_toml(&loadout).map_err(|error| StoreError::Format {
            origin: id.to_string(),
            error,
        })
    }

    /// Importe une archive ADDR (`.addr`, cf. [`crate::archive`]) ou un export ckb-next
    /// (`.ckb`) / iCue (`.cueprofile`), reconnu d'après son contenu. Peut créer plusieurs
    /// Loadouts ; `opts.name` ne s'applique alors qu'à un import d'un seul Loadout.
    #[cfg(feature = "foreign")]
    pub fn import_any_file(&self, path: &Path, opts: &ImportOptions) -> Result<ImportReport> {
        let io_err = |error| StoreError::Io {
            path: path.to_owned(),
            error,
        };
        let origin = path.display().to_string();
        let mut data = Vec::new();
        fs::File::open(path)
            .map_err(io_err)?
            .take(MAX_FOREIGN_SIZE + 1)
            .read_to_end(&mut data)
            .map_err(io_err)?;
        if data.len() as u64 > MAX_FOREIGN_SIZE {
            return Err(StoreError::Format {
                origin,
                error: FormatError::TooLarge,
            });
        }
        let is_addr = path
            .extension()
            .is_some_and(|e| e == crate::archive::EXTENSION);
        match crate::archive::read(&data) {
            Ok(Some(entries)) => return self.import_archive(&origin, entries, opts),
            Err(reason) if is_addr => {
                return Err(StoreError::Format {
                    origin,
                    error: FormatError::Toml(reason),
                });
            }
            Ok(None) if is_addr => return Err(StoreError::Unrecognized),
            _ => {}
        }
        let source = crate::foreign::detect(&data).ok_or(StoreError::Unrecognized)?;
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
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "foreign")]
    use std::fs;

    use super::*;
    #[cfg(feature = "foreign")]
    use crate::button::Button;
    use crate::format::MAX_FILE_SIZE;
    use crate::store::tests::*;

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

        // Ancien export TOML seul : plus reconnu.
        let toml = tmp.0.join("x.toml");
        fs::write(&toml, s.export(&id("default")).unwrap()).unwrap();
        let err = s
            .import_any_file(&toml, &ImportOptions::default())
            .unwrap_err();
        assert!(matches!(err, StoreError::Unrecognized), "{err}");

        fs::write(&file, b"PK\x03\x04 broken").unwrap();
        let err = s
            .import_any_file(&file, &ImportOptions::default())
            .unwrap_err();
        assert!(matches!(err, StoreError::Foreign(_)), "{err}");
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
        let (_tmp, s) = store();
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

        let big = "#".repeat(MAX_FILE_SIZE as usize + 10);
        assert!(s.import_str(&big, &ImportOptions::default()).is_err());
        assert_eq!(s.ids().unwrap(), before);
    }
}

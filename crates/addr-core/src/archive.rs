//! Archive d'export `.addr` : un zip qui contient, pour chaque Loadout exporté,
//! `loadouts/<id>.toml` (format habituel) et, s'il en a une, son image `loadouts/<id>.png`.
//! L'import la reconnaît à son contenu, valide tous les Loadouts avant d'écrire quoi que ce
//! soit, puis les crée (« Nom (2) » en cas de conflit) avec leurs images.

use crate::foreign::zip;
use crate::format;
use crate::id::LoadoutId;
use crate::image;
use crate::loadout::Loadout;
use crate::store::{ImportOptions, ImportReport, Store, StoreError};

/// Extension des archives d'export.
pub const EXTENSION: &str = "addr";
/// Dossier des Loadouts dans l'archive.
const DIR: &str = "loadouts/";

/// Loadout lu dans une archive, pas encore validé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Nom du fichier dans l'archive (pour les messages d'erreur).
    pub file: String,
    /// Contenu TOML.
    pub text: String,
    /// Image de profil éventuelle (non vérifiée).
    pub picture: Option<Vec<u8>>,
}

/// Loadouts d'une archive ADDR, dans l'ordre de l'archive. `Ok(None)` : zip lisible mais sans
/// Loadout ADDR (export ckb-next…). Erreur : zip illisible (texte lisible).
pub fn read(data: &[u8]) -> Result<Option<Vec<Entry>>, String> {
    let files = zip::entries(data)?;
    let stem = |name: &str, ext: &str| {
        name.strip_prefix(DIR)?
            .strip_suffix(ext)
            .filter(|s| !s.is_empty() && !s.contains('/'))
            .map(str::to_owned)
    };
    let mut entries: Vec<(String, Entry)> = Vec::new();
    for (name, content) in &files {
        if let Some(id) = stem(name, ".toml") {
            let text = String::from_utf8(content.clone())
                .map_err(|_| format!("{name} : texte UTF-8 attendu"))?;
            entries.push((
                id,
                Entry {
                    file: name.clone(),
                    text,
                    picture: None,
                },
            ));
        }
    }
    for (name, content) in files {
        if let Some(id) = stem(&name, ".png")
            && let Some((_, entry)) = entries.iter_mut().find(|(i, _)| *i == id)
        {
            entry.picture = Some(content);
        }
    }
    Ok((!entries.is_empty()).then(|| entries.into_iter().map(|(_, e)| e).collect()))
}

impl Store {
    /// Archive `.addr` des Loadouts `ids` (doublons ignorés), avec leurs images.
    pub fn export_archive(&self, ids: &[LoadoutId]) -> Result<Vec<u8>, StoreError> {
        if ids.is_empty() {
            return Err(StoreError::NothingToExport);
        }
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if ids[..i].contains(id) {
                continue;
            }
            files.push((format!("{DIR}{id}.toml"), self.export(id)?.into_bytes()));
            if let Some(png) = self.image(id)? {
                files.push((format!("{DIR}{id}.png"), png));
            }
        }
        let refs: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        Ok(zip::write(&refs))
    }

    /// Importe les Loadouts lus par [`read`]. Tout est validé d'abord : un Loadout invalide, ou
    /// des commandes non acceptées (`opts.allow_commands`), et rien n'est écrit. Image
    /// invalide : ignorée, avec une remarque. `opts.name` ne vaut que pour un seul Loadout.
    pub(crate) fn import_archive(
        &self,
        origin: &str,
        entries: Vec<Entry>,
        opts: &ImportOptions,
    ) -> Result<ImportReport, StoreError> {
        let mut report = ImportReport::default();
        let mut parsed: Vec<(Loadout, Option<Vec<u8>>)> = Vec::new();
        for entry in entries {
            let loadout = format::parse(&entry.text).map_err(|error| StoreError::Format {
                origin: format!("{origin} ({})", entry.file),
                error,
            })?;
            let picture = entry.picture.filter(|p| {
                let ok = image::is_valid(p);
                if !ok {
                    report.warnings.push(format!(
                        "{} : image de profil invalide, ignorée",
                        loadout.name
                    ));
                }
                ok
            });
            parsed.push((loadout, picture));
        }
        let commands: Vec<String> = parsed
            .iter()
            .flat_map(|(l, _)| l.commands().map(|(b, c)| format!("{} — {b} : {c}", l.name)))
            .collect();
        if !commands.is_empty() && !opts.allow_commands {
            return Err(StoreError::CommandsNeedConfirmation(commands));
        }
        let single = parsed.len() == 1;
        let opts = ImportOptions {
            allow_commands: true,
            ..opts.clone()
        };
        for (mut loadout, picture) in parsed {
            if let Some(name) = opts.name.as_ref().filter(|_| single) {
                loadout.name = name.clone();
            }
            let imported = self.import_loadout(loadout, &opts)?;
            self.set_image(&imported.id, picture.as_deref())?;
            report.imported.push(imported);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::button::Button;
    use crate::loadout::Binding;
    use crate::store::tests::temp_store;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn write(store: &Store, name: &str, data: &[u8]) -> std::path::PathBuf {
        let path = store.loadouts_dir().join(format!("../{name}"));
        std::fs::write(&path, data).unwrap();
        path
    }

    #[test]
    fn round_trip_several_loadouts_with_images() {
        let (_tmp, store) = temp_store();
        let a = store.create("A").unwrap();
        let b = store.create("B").unwrap();
        store.set_image(&a, Some(PNG)).unwrap();
        let data = store
            .export_archive(&[a.clone(), b.clone(), a.clone()])
            .unwrap();
        let entries = read(&data).unwrap().unwrap();
        let files: Vec<&str> = entries.iter().map(|e| e.file.as_str()).collect();
        assert_eq!(files, ["loadouts/a.toml", "loadouts/b.toml"]);

        let path = write(&store, "x.addr", &data);
        let report = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap();
        assert_eq!(report.source, None);
        let names: Vec<&str> = report.imported.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["A (2)", "B (2)"]);
        assert!(report.imported.iter().all(|i| i.renamed));
        assert_eq!(
            store.image(&report.imported[0].id).unwrap().as_deref(),
            Some(PNG)
        );
        assert_eq!(store.image(&report.imported[1].id).unwrap(), None);
    }

    #[test]
    fn invalid_loadout_aborts_whole_import() {
        let (_tmp, store) = temp_store();
        let good = format::to_toml(&Loadout::new("Good")).unwrap();
        let zip = zip::write(&[
            ("loadouts/good.toml", good.as_bytes()),
            ("loadouts/bad.toml", b"schema_version = 3\nnope = 1"),
        ]);
        let path = write(&store, "x.addr", &zip);
        let before = store.ids().unwrap();
        let err = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap_err();
        assert!(err.to_string().contains("loadouts/bad.toml"), "{err}");
        assert_eq!(store.ids().unwrap(), before);
    }

    #[test]
    fn commands_of_all_loadouts_need_confirmation() {
        let (_tmp, store) = temp_store();
        let mut obs = Loadout::new("OBS");
        obs.bindings.insert(
            Button::Side1,
            Binding {
                action: Action::Exec {
                    program: "obs".into(),
                    args: Vec::new(),
                },
                label: String::new(),
            },
        );
        let text = format::to_toml(&obs).unwrap();
        let zip = zip::write(&[("loadouts/obs.toml", text.as_bytes())]);
        let path = write(&store, "x.addr", &zip);
        let err = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap_err();
        let StoreError::CommandsNeedConfirmation(cmds) = err else {
            panic!("{err}")
        };
        assert!(cmds[0].starts_with("OBS — "), "{cmds:?}");
        let opts = ImportOptions {
            allow_commands: true,
            ..ImportOptions::default()
        };
        assert_eq!(
            store.import_any_file(&path, &opts).unwrap().imported.len(),
            1
        );
    }

    #[test]
    fn invalid_image_is_ignored_with_a_warning() {
        let (_tmp, store) = temp_store();
        let text = format::to_toml(&Loadout::new("B")).unwrap();
        let zip = zip::write(&[
            ("loadouts/b.toml", text.as_bytes()),
            ("loadouts/b.png", b"nope"),
        ]);
        let path = write(&store, "b.addr", &zip);
        let report = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap();
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(store.image(&report.imported[0].id).unwrap(), None);
    }

    #[test]
    fn zip_without_loadout_is_not_an_archive() {
        assert_eq!(read(&zip::write(&[("a.ini", b"x")])), Ok(None));
        assert_eq!(read(&zip::write(&[("loadout.toml", b"x")])), Ok(None));
        assert!(read(b"PK\x03\x04 broken").is_err());
    }

    #[test]
    fn exporting_nothing_is_refused() {
        let (_tmp, store) = temp_store();
        assert!(matches!(
            store.export_archive(&[]),
            Err(StoreError::NothingToExport)
        ));
    }
}

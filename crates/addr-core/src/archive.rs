//! Export d'un Loadout avec son image de profil : archive zip contenant `loadout.toml` et
//! `image.png`. Un Loadout sans image s'exporte en `.toml` seul, comme avant. L'import
//! reconnaît l'archive à son contenu et remet l'image à côté du nouveau fichier.

use crate::foreign::zip;
use crate::format::FormatError;
use crate::id::LoadoutId;
use crate::image;
use crate::store::{ImportOptions, Imported, Store, StoreError};

/// Nom du Loadout dans l'archive.
pub const LOADOUT_ENTRY: &str = "loadout.toml";
/// Nom de l'image dans l'archive.
pub const IMAGE_ENTRY: &str = "image.png";

/// Contenu d'un export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Export {
    /// Loadout sans image : fichier TOML autonome.
    Toml(String),
    /// Loadout avec image : archive zip.
    Archive(Vec<u8>),
}

impl Export {
    /// Extension de fichier conseillée (`toml` ou `zip`).
    pub fn extension(&self) -> &'static str {
        match self {
            Export::Toml(_) => "toml",
            Export::Archive(_) => "zip",
        }
    }

    /// Octets à écrire.
    pub fn bytes(&self) -> &[u8] {
        match self {
            Export::Toml(text) => text.as_bytes(),
            Export::Archive(data) => data,
        }
    }
}

/// Contenu d'une archive ADDR : TOML et image éventuelle. `None` : pas une archive ADDR (zip
/// sans `loadout.toml`, ckb-next…).
pub fn read(data: &[u8]) -> Option<(String, Option<Vec<u8>>)> {
    let files = zip::entries(data).ok()?;
    let mut text = None;
    let mut picture = None;
    for (name, content) in files {
        match name.as_str() {
            LOADOUT_ENTRY => text = Some(String::from_utf8(content).ok()?),
            IMAGE_ENTRY => picture = Some(content),
            _ => {}
        }
    }
    Some((text?, picture))
}

impl Store {
    /// Export d'un Loadout : TOML seul, ou archive avec son image s'il en a une.
    pub fn export_bundle(&self, id: &LoadoutId) -> Result<Export, StoreError> {
        let text = self.export(id)?;
        Ok(match self.image(id)? {
            None => Export::Toml(text),
            Some(png) => Export::Archive(zip::write(&[
                (LOADOUT_ENTRY, text.as_bytes()),
                (IMAGE_ENTRY, &png),
            ])),
        })
    }

    /// Importe une archive ADDR lue par [`read`]. Image invalide : ignorée, avec une remarque.
    pub(crate) fn import_archive(
        &self,
        text: &str,
        picture: Option<&[u8]>,
        opts: &ImportOptions,
        warnings: &mut Vec<String>,
    ) -> Result<Imported, StoreError> {
        let imported = self.import_str(text, opts)?;
        let picture = picture.filter(|p| {
            let ok = image::is_valid(p);
            if !ok {
                warnings.push("image de profil invalide, ignorée".to_owned());
            }
            ok
        });
        self.set_image(&imported.id, picture)?;
        Ok(imported)
    }
}

/// Erreur de format attribuée à `origin`.
pub(crate) fn format_error(origin: &str, error: FormatError) -> StoreError {
    StoreError::Format {
        origin: origin.to_owned(),
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format;
    use crate::store::tests::temp_store;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    #[test]
    fn export_without_image_stays_plain_toml() {
        let (_tmp, store) = temp_store();
        let id = store.create("A").unwrap();
        let export = store.export_bundle(&id).unwrap();
        assert_eq!(export.extension(), "toml");
        assert!(format::parse(std::str::from_utf8(export.bytes()).unwrap()).is_ok());
    }

    #[test]
    fn archive_round_trip_restores_the_image() {
        let (_tmp, store) = temp_store();
        let id = store.create("A").unwrap();
        store.set_image(&id, Some(PNG)).unwrap();
        let export = store.export_bundle(&id).unwrap();
        assert_eq!(export.extension(), "zip");
        let path = store.loadouts_dir().join("../export.zip");
        std::fs::write(&path, export.bytes()).unwrap();
        let report = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap();
        assert_eq!(report.source, None);
        let new = &report.imported[0];
        assert_eq!(new.name, "A (2)");
        assert_eq!(store.image(&new.id).unwrap().as_deref(), Some(PNG));
    }

    #[test]
    fn invalid_image_is_ignored_with_a_warning() {
        let (_tmp, store) = temp_store();
        let text = format::to_toml(&crate::Loadout::new("B")).unwrap();
        let zip = zip::write(&[(LOADOUT_ENTRY, text.as_bytes()), (IMAGE_ENTRY, b"nope")]);
        let path = store.loadouts_dir().join("../b.zip");
        std::fs::create_dir_all(store.loadouts_dir()).unwrap();
        std::fs::write(&path, zip).unwrap();
        let report = store
            .import_any_file(&path, &ImportOptions::default())
            .unwrap();
        assert_eq!(report.warnings.len(), 1);
        assert_eq!(store.image(&report.imported[0].id).unwrap(), None);
    }

    #[test]
    fn zip_without_loadout_is_not_an_archive() {
        assert!(read(&zip::write(&[("a.ini", b"x")])).is_none());
    }
}

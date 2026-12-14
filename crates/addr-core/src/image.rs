//! Image de profil d'un Loadout : PNG `loadouts/<id>.png`, à côté de son fichier, déjà réduite
//! par l'interface. Le démon l'ignore ; le fichier `.toml` n'en parle pas.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::id::LoadoutId;
use crate::store::{Store, StoreError, write_atomic};

/// Taille maximale d'une image de profil (une image de 128 px pèse bien moins).
pub const MAX_IMAGE_SIZE: usize = 512 * 1024;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Vrai si `data` est acceptable comme image de profil : signature PNG, taille bornée.
pub fn is_valid(data: &[u8]) -> bool {
    data.starts_with(PNG_SIGNATURE) && data.len() <= MAX_IMAGE_SIZE
}

impl Store {
    /// Chemin de l'image de profil de `id` (le fichier peut ne pas exister).
    pub fn image_path(&self, id: &LoadoutId) -> PathBuf {
        self.loadouts_dir().join(format!("{id}.png"))
    }

    /// Image de profil de `id` (PNG), `None` s'il n'en a pas ou si elle est invalide.
    pub fn image(&self, id: &LoadoutId) -> Result<Option<Vec<u8>>, StoreError> {
        let path = self.image_path(id);
        match fs::read(&path) {
            Ok(data) if is_valid(&data) => Ok(Some(data)),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(StoreError::Io { path, error }),
        }
    }

    /// Remplace (`Some`) ou retire (`None`) l'image de profil d'un Loadout existant.
    pub fn set_image(&self, id: &LoadoutId, png: Option<&[u8]>) -> Result<(), StoreError> {
        if !self.exists(id) {
            return Err(StoreError::NotFound(id.clone()));
        }
        match png {
            Some(data) if is_valid(data) => write_atomic(&self.image_path(id), data),
            Some(_) => Err(StoreError::InvalidImage),
            None => self.remove_image(id),
        }
    }

    /// Supprime l'image de profil de `id` si elle existe.
    pub(crate) fn remove_image(&self, id: &LoadoutId) -> Result<(), StoreError> {
        let path = self.image_path(id);
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(StoreError::Io { path, error: e }),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp_store;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    #[test]
    fn image_follows_duplicate_and_remove() {
        let (_tmp, store) = temp_store();
        let id = store.create("A").unwrap();
        assert_eq!(store.image(&id).unwrap(), None);
        assert!(matches!(
            store.set_image(&id, Some(b"GIF89a")),
            Err(StoreError::InvalidImage)
        ));
        store.set_image(&id, Some(PNG)).unwrap();
        assert_eq!(store.image(&id).unwrap().as_deref(), Some(PNG));
        let copy = store.duplicate(&id, "B").unwrap();
        assert_eq!(store.image(&copy).unwrap().as_deref(), Some(PNG));
        store.remove(&id).unwrap();
        assert!(!store.image_path(&id).exists());
        store.set_image(&copy, None).unwrap();
        assert_eq!(store.image(&copy).unwrap(), None);
    }

    #[test]
    fn new_loadout_does_not_inherit_a_stale_image() {
        let (_tmp, store) = temp_store();
        std::fs::create_dir_all(store.loadouts_dir()).unwrap();
        std::fs::write(store.loadouts_dir().join("c.png"), PNG).unwrap();
        let id = store.create("C").unwrap();
        assert_eq!(id.as_str(), "c");
        assert_eq!(store.image(&id).unwrap(), None);
    }
}

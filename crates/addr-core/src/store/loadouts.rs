//! Loadouts : lecture, écriture, noms et identifiants libres.

use std::fs;

use crate::format::{self};
use crate::id::LoadoutId;
use crate::loadout::Loadout;
use crate::validate::{Limits, ValidationErrors};
use crate::window::WindowRules;

use super::{Entry, MAX_SUFFIX, Result, Store, StoreError, read_limited, write_atomic};

impl Store {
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
    pub(super) fn free_name(&self, name: &str) -> Result<String> {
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
    pub(super) fn free_id(&self, name: &str) -> Result<LoadoutId> {
        let base = LoadoutId::slugify(name);
        if !self.exists(&base) {
            return Ok(base);
        }
        (2..MAX_SUFFIX)
            .map(|n| base.with_suffix(n))
            .find(|id| !self.exists(id))
            .ok_or_else(|| StoreError::NoFreeName(name.to_owned()))
    }

    pub(super) fn write(&self, id: &LoadoutId, loadout: &Loadout) -> Result<()> {
        let text = format::to_toml(loadout).map_err(|error| StoreError::Format {
            origin: id.to_string(),
            error,
        })?;
        write_atomic(&self.path_of(id), &text)
    }

    /// Noms (sans `.toml`) des fichiers du dossier, fichiers cachés/temporaires exclus.
    pub(super) fn file_stems(&self) -> Result<Vec<String>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::button::Button;
    use crate::loadout::Binding;
    use crate::store::DEFAULT_NAME;
    use crate::store::tests::*;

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

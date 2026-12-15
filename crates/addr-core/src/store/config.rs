//! Réglages globaux (`config.toml`) et Loadout actif.

use crate::config::{CONFIG_SCHEMA_VERSION, Config, PollingRate};
use crate::format::FormatError;
use crate::id::LoadoutId;
use crate::keyboard_layout::KeyboardLayout;

use super::{Result, Store, StoreError, read_limited, write_atomic};

impl Store {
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

    pub(super) fn write_config(&self, mut config: Config) -> Result<()> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::store::tests::*;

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
}

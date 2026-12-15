//! Contrat D-Bus entre le démon `addrd` et ses clients (CLI, GUI, script KWin).
//!
//! Le démon publie un objet sur le bus de **session** :
//! - service [`BUS_NAME`], objet [`OBJECT_PATH`], interface [`INTERFACE`] ;
//! - propriétés `ActiveLoadout` (identifiant), `ActiveWindow` (classe, nom), `WindowBackend`,
//!   `MouseConnected`, `FixedButtons`, `MouseLighting`, `Version` (le signal standard
//!   `PropertiesChanged` annonce chaque changement) ;
//! - méthodes `SetActiveLoadout(id)`, `Reload()`, `SaveLighting(id)` et
//!   `WindowActivated(classe, nom)` (appelée par le script KWin).
//!
//! Les clients utilisent [`AddrProxy`] via [`connect`], qui renvoie `None` si le démon
//! ne tourne pas : ils travaillent alors directement sur les fichiers (`addr_core::Store`).

mod client;

pub use client::{SetActiveError, notify_reload, set_active};

use addr_core::{Color, RgbSettings, Zone};
use zbus::fdo::DBusProxy;
use zbus::names::BusName;

/// Nom de service D-Bus du démon.
pub const BUS_NAME: &str = "io.github.adamrse.Addr";
/// Chemin de l'objet principal.
pub const OBJECT_PATH: &str = "/io/github/adamrse/Addr";
/// Nom de l'interface (le suffixe `1` est la version : une rupture créera `Addr2`).
pub const INTERFACE: &str = "io.github.adamrse.Addr1";

// Les attributs du macro exigent des littéraux : ils doivent rester identiques aux constantes
// ci-dessus (vérifié par le test `proxy_matches_constants`).
/// Client de l'interface du démon.
#[zbus::proxy(
    interface = "io.github.adamrse.Addr1",
    default_service = "io.github.adamrse.Addr",
    default_path = "/io/github/adamrse/Addr"
)]
pub trait Addr {
    /// Rend le Loadout `id` actif, l'enregistre et l'applique à la souris si elle est branchée.
    fn set_active_loadout(&self, id: &str) -> zbus::Result<()>;

    /// Relit les fichiers (Loadouts, configuration) et réapplique le Loadout actif.
    fn reload(&self) -> zbus::Result<()>;

    /// Enregistre dans la mémoire de la souris les couleurs du Loadout `id` (celles qu'il
    /// affiche). Erreur `NotSupported` si la souris ne le permet pas.
    fn save_lighting(&self, id: &str) -> zbus::Result<()>;

    /// Signale la fenêtre active (classe, nom de ressource ; vides = aucune fenêtre).
    fn window_activated(&self, class: &str, name: &str) -> zbus::Result<()>;

    /// Identifiant du Loadout actif (celui de la fenêtre active, sinon celui choisi à la main).
    #[zbus(property)]
    fn active_loadout(&self) -> zbus::Result<String>;

    /// Fenêtre active (classe, nom de ressource), vides si inconnue.
    #[zbus(property)]
    fn active_window(&self) -> zbus::Result<(String, String)>;

    /// Backend de détection de fenêtre (`kwin`), vide si aucun.
    #[zbus(property)]
    fn window_backend(&self) -> zbus::Result<String>;

    /// Vrai quand la souris est branchée et prête.
    #[zbus(property)]
    fn mouse_connected(&self) -> zbus::Result<bool>;

    /// Boutons non remappables sur la souris branchée (identifiants `wheel_click`…), en plus
    /// de ceux qui ne le sont sur aucune. Vide si aucune souris.
    #[zbus(property)]
    fn fixed_buttons(&self) -> zbus::Result<Vec<String>>;

    /// Couleurs enregistrées dans la souris branchée : (zone, `#rrggbb`), vide si inconnues
    /// (voir [`lighting_from_wire`]).
    #[zbus(property)]
    fn mouse_lighting(&self) -> zbus::Result<Vec<(String, String)>>;

    /// Version du démon.
    #[zbus(property)]
    fn version(&self) -> zbus::Result<String>;
}

/// Couleurs fixes → forme D-Bus de `MouseLighting` (vide pour `None`).
pub fn lighting_to_wire(rgb: Option<&RgbSettings>) -> Vec<(String, String)> {
    rgb.map(|r| {
        r.zones
            .iter()
            .map(|(z, l)| (z.key().to_owned(), l.color().to_string()))
            .collect()
    })
    .unwrap_or_default()
}

/// Forme D-Bus de `MouseLighting` → couleurs fixes ; `None` si vide (inconnues). Les
/// entrées illisibles sont ignorées.
pub fn lighting_from_wire(wire: &[(String, String)]) -> Option<RgbSettings> {
    let rgb = RgbSettings::fixed(
        wire.iter()
            .filter_map(|(z, c)| Some((z.parse::<Zone>().ok()?, c.parse::<Color>().ok()?))),
    );
    (!rgb.is_empty()).then_some(rgb)
}

/// Se connecte au démon s'il tourne sur ce bus. `Ok(None)` s'il est absent.
pub async fn connect(conn: &zbus::Connection) -> zbus::Result<Option<AddrProxy<'static>>> {
    if !daemon_running(conn).await? {
        return Ok(None);
    }
    Ok(Some(AddrProxy::new(conn).await?))
}

/// Vrai si un processus possède le nom [`BUS_NAME`].
pub async fn daemon_running(conn: &zbus::Connection) -> zbus::Result<bool> {
    let name = BusName::try_from(BUS_NAME)?;
    Ok(DBusProxy::new(conn).await?.name_has_owner(name).await?)
}

/// Nom unique D-Bus (`:1.42`) du processus qui possède [`BUS_NAME`] ; `None` sans démon.
/// Il change à chaque redémarrage : un bus ne réutilise jamais un nom unique.
pub async fn daemon_owner(conn: &zbus::Connection) -> zbus::Result<Option<String>> {
    let name = BusName::try_from(BUS_NAME)?;
    match DBusProxy::new(conn).await?.get_name_owner(name).await {
        Ok(owner) => Ok(Some(owner.to_string())),
        Err(zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// PID du démon (pour mesurer sa mémoire et son CPU via `/proc`).
pub async fn daemon_pid(conn: &zbus::Connection) -> zbus::Result<u32> {
    let name = BusName::try_from(BUS_NAME)?;
    Ok(DBusProxy::new(conn)
        .await?
        .get_connection_unix_process_id(name)
        .await?)
}

/// Message lisible d'une erreur D-Bus (sans le nom technique de l'erreur).
pub fn error_message(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(msg), _) => msg.clone(),
        zbus::Error::FDO(fdo) => match fdo.as_ref() {
            zbus::fdo::Error::InvalidArgs(m) | zbus::fdo::Error::Failed(m) => m.clone(),
            other => other.to_string(),
        },
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::ObjectPath;
    use zbus::names::{InterfaceName, WellKnownName};

    #[test]
    fn names_are_valid() {
        WellKnownName::try_from(BUS_NAME).unwrap();
        InterfaceName::try_from(INTERFACE).unwrap();
        ObjectPath::try_from(OBJECT_PATH).unwrap();
    }

    #[test]
    fn lighting_round_trips() {
        let rgb = RgbSettings::fixed([(Zone::Logo, Color::new(1, 2, 3))]);
        let wire = lighting_to_wire(Some(&rgb));
        assert_eq!(wire, [("logo".to_owned(), "#010203".to_owned())]);
        assert_eq!(lighting_from_wire(&wire), Some(rgb));
        assert!(lighting_to_wire(None).is_empty());
        assert_eq!(lighting_from_wire(&[]), None);
        assert_eq!(
            lighting_from_wire(&[("top".into(), "#000000".into())]),
            None
        );
    }

    #[test]
    fn proxy_matches_constants() {
        let src = include_str!("lib.rs");
        assert!(src.contains(&format!("interface = \"{INTERFACE}\"")));
        assert!(src.contains(&format!("default_service = \"{BUS_NAME}\"")));
        assert!(src.contains(&format!("default_path = \"{OBJECT_PATH}\"")));
    }
}

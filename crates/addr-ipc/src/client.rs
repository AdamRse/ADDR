//! Règle commune aux clients (CLI, GUI) : démon présent → D-Bus, sinon fichiers (D29).
//! Le choix du Loadout actif passe par `SetActiveLoadout` ; toute autre modification écrit
//! les fichiers puis appelle `Reload`.

use std::fmt;

use addr_core::{LoadoutId, Store, StoreError};

use crate::{AddrProxy, error_message};

/// Échec du choix du Loadout actif.
#[derive(Debug)]
pub enum SetActiveError {
    /// Refusé par le démon (message lisible).
    Daemon(String),
    /// Identifiant invalide (sans démon).
    InvalidId(String),
    /// Écriture de `config.toml` impossible (sans démon).
    Store(StoreError),
}

impl fmt::Display for SetActiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetActiveError::Daemon(m) | SetActiveError::InvalidId(m) => f.write_str(m),
            SetActiveError::Store(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SetActiveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SetActiveError::Store(e) => e.source(),
            _ => None,
        }
    }
}

/// Choisit le Loadout actif : par le démon s'il tourne (`daemon`, il l'enregistre et
/// l'applique aussitôt), sinon directement dans `config.toml`.
pub async fn set_active(
    store: &Store,
    daemon: Option<&AddrProxy<'_>>,
    id: &str,
) -> Result<(), SetActiveError> {
    match daemon {
        Some(proxy) => proxy
            .set_active_loadout(id)
            .await
            .map_err(|e| SetActiveError::Daemon(error_message(&e))),
        None => {
            let id = id
                .parse::<LoadoutId>()
                .map_err(|e| SetActiveError::InvalidId(e.to_string()))?;
            store.set_active(&id).map_err(SetActiveError::Store)
        }
    }
}

/// Prévient le démon que les fichiers ont changé. `Ok(false)` sans démon : rien à faire,
/// il relira les fichiers à son démarrage.
pub async fn notify_reload(daemon: Option<&AddrProxy<'_>>) -> zbus::Result<bool> {
    let Some(proxy) = daemon else {
        return Ok(false);
    };
    proxy.reload().await?;
    Ok(true)
}

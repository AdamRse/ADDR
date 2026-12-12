//! Préférence clair/sombre du bureau, pour le thème « Système » : portail XDG Settings
//! (`org.freedesktop.appearance`, clé `color-scheme`), lu au démarrage puis suivi par le
//! signal `SettingChanged` (événement, pas de polling). Plasma, GNOME et les autres bureaux
//! récents l'implémentent ; sans portail, le thème est sombre.

use std::time::Duration;

use zbus::OwnedVariant;
use zbus::proxy::SignalStream;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// Vrai si la valeur `color-scheme` demande le sombre : 1 = sombre, 2 = clair, 0 = aucune
/// préférence (sombre, le thème historique d'ADDR).
pub const fn is_dark(value: u32) -> bool {
    value != 2
}

/// Lit la préférence (`Some(sombre)`), `None` si le portail ne répond pas.
pub async fn read(conn: &zbus::Connection) -> Option<bool> {
    let proxy = zbus::Proxy::new(conn, DESTINATION, PATH, SETTINGS)
        .await
        .ok()?;
    // `ReadOne` (portail v2) ; `Read`, plus ancien, emballe la valeur deux fois.
    let value: OwnedVariant = match proxy.call("ReadOne", &(NAMESPACE, KEY)).await {
        Ok(v) => v,
        Err(_) => proxy.call("Read", &(NAMESPACE, KEY)).await.ok()?,
    };
    value.downcast_ref::<u32>().ok().map(is_dark)
}

/// Lecture bloquante au démarrage (thème posé avant le premier affichage, sans clignotement),
/// bornée à `timeout`.
pub fn read_blocking(timeout: Duration) -> Option<bool> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    rt.block_on(async {
        tokio::time::timeout(timeout, async {
            let conn = zbus::Connection::session().await.ok()?;
            read(&conn).await
        })
        .await
        .ok()
        .flatten()
    })
}

/// Suivi des changements de préférence.
pub struct SchemeWatcher {
    changes: SignalStream<'static>,
}

impl SchemeWatcher {
    /// S'abonne au signal `SettingChanged` du portail.
    pub async fn new(conn: &zbus::Connection) -> zbus::Result<Self> {
        let proxy = zbus::Proxy::new(conn, DESTINATION, PATH, SETTINGS).await?;
        Ok(Self {
            changes: proxy.receive_signal("SettingChanged").await?,
        })
    }

    /// Prochaine préférence (`Some(sombre)`) ; `None` si le flux s'arrête.
    pub async fn next(&mut self) -> Option<bool> {
        loop {
            let message = crate::client::next(&mut self.changes).await?;
            let Ok((namespace, key, value)) = message
                .body()
                .deserialize::<(String, String, OwnedVariant)>()
            else {
                continue;
            };
            if namespace == NAMESPACE
                && key == KEY
                && let Ok(v) = value.downcast_ref::<u32>()
            {
                return Some(is_dark(v));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_preference_is_dark() {
        assert!(super::is_dark(0));
        assert!(super::is_dark(1));
        assert!(!super::is_dark(2));
    }
}

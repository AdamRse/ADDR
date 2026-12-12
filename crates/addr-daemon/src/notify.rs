//! Bulle de notification du bureau (`org.freedesktop.Notifications`) quand le Loadout change
//! avec la fenêtre active (réglage `notifications`). Textes sans langue : le nom du Loadout et
//! la classe de la fenêtre.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use zbus::Variant;

/// Durée d'affichage demandée, en ms.
const TIMEOUT_MS: i32 = 3000;

/// Envoie les bulles ; chaque nouvelle bulle remplace la précédente.
#[derive(Debug, Default)]
pub struct Notifier {
    /// Identifiant de la dernière bulle (0 = aucune), partagé avec la tâche d'envoi.
    last: Arc<AtomicU32>,
}

impl Notifier {
    /// Affiche « Loadout appliqué » sans attendre la réponse (tâche du runtime) : une
    /// notification lente ou absente ne retarde jamais le démon.
    pub fn show(&self, conn: &zbus::Connection, loadout: &str, window_class: &str) {
        let conn = conn.clone();
        let last = Arc::clone(&self.last);
        let summary = loadout.to_owned();
        let body = escape(window_class);
        tokio::spawn(async move {
            let mut hints: HashMap<&str, Variant<'_>> = HashMap::new();
            hints.insert("desktop-entry", Variant::from(addr_ipc::BUS_NAME));
            hints.insert("transient", Variant::from(true));
            hints.insert("urgency", Variant::from(0u8));
            let reply = conn
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        "ADDR",
                        last.load(Ordering::Relaxed),
                        addr_ipc::BUS_NAME,
                        summary.as_str(),
                        body.as_str(),
                        Vec::<&str>::new(),
                        hints,
                        TIMEOUT_MS,
                    ),
                )
                .await;
            match reply.and_then(|m| m.body().deserialize::<u32>()) {
                Ok(id) => last.store(id, Ordering::Relaxed),
                Err(e) => log::debug!("notification : {e}"),
            }
        });
    }
}

/// Le corps d'une notification peut contenir du balisage : `<`, `>` et `&` sont échappés.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    #[test]
    fn markup_is_escaped() {
        assert_eq!(super::escape("a<b>&c"), "a&lt;b&gt;&amp;c");
    }
}

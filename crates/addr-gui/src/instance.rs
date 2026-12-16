//! Une seule interface à la fois : la première prend le nom D-Bus `io.github.adamrse.AddrGui`
//! et sert `Show()` ; une seconde, lancée depuis le menu, demande à la première de s'afficher
//! (utile quand elle est réduite dans la zone de notification) puis s'arrête.

use std::time::Duration;

use tokio::sync::mpsc;
use zbus::fdo::RequestNameFlags;

use crate::appearance;
use crate::tray::TrayEvent;

/// Nom tenu par l'interface en cours.
pub const NAME: &str = "io.github.adamrse.AddrGui";
const PATH: &str = "/io/github/adamrse/AddrGui";
const INTERFACE: &str = "io.github.adamrse.AddrGui1";

/// Variable posée par « Relancer » après une mise à jour (et utile en développement) : la
/// nouvelle interface prend la place de celle en cours au lieu de l'afficher.
pub const REPLACE_ENV: &str = "ADDR_GUI_REPLACE";

/// Résultat des vérifications du démarrage.
#[derive(Debug, Default)]
pub struct Startup {
    /// Une interface tournait déjà et s'est affichée : celle-ci doit s'arrêter.
    pub shown_existing: bool,
    /// Préférence clair/sombre du bureau, si demandée et connue.
    pub system_dark: Option<bool>,
}

/// Avant d'ouvrir la fenêtre (bloquant, borné à `timeout`) : affiche l'interface déjà
/// lancée s'il y en a une, sinon lit la préférence du bureau si `scheme` (thème « Système »
/// posé avant le premier affichage, sans clignotement). `show_existing` faux : ne réveille
/// pas l'interface en cours (démarrage automatique).
pub fn probe(scheme: bool, show_existing: bool, timeout: Duration) -> Startup {
    let replace = std::env::var_os(REPLACE_ENV).is_some() || !show_existing;
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Startup::default();
    };
    rt.block_on(async {
        tokio::time::timeout(timeout, async {
            let Ok(conn) = zbus::Connection::session().await else {
                return Startup::default();
            };
            if !replace {
                let shown = conn
                    .call_method(Some(NAME), PATH, Some(INTERFACE), "Show", &())
                    .await
                    .is_ok();
                if shown {
                    return Startup {
                        shown_existing: true,
                        system_dark: None,
                    };
                }
            }
            Startup {
                shown_existing: false,
                system_dark: if scheme {
                    appearance::read(&conn).await
                } else {
                    None
                },
            }
        })
        .await
        .unwrap_or_default()
    })
}

/// Sert `Show()` et prend le nom de l'interface (en remplaçant l'ancienne après « Relancer »).
pub async fn serve(conn: &zbus::Connection, events: mpsc::UnboundedSender<TrayEvent>) {
    if let Err(e) = conn.object_server().at(PATH, Gui { events }).await {
        return log::warn!("instance unique : {e}");
    }
    let mut flags = RequestNameFlags::ALLOW_REPLACEMENT;
    if std::env::var_os(REPLACE_ENV).is_some() {
        flags |= RequestNameFlags::REPLACE_EXISTING;
    } else {
        flags |= RequestNameFlags::DO_NOT_QUEUE;
    }
    if let Err(e) = conn.request_name_with_flags(NAME, flags).await {
        log::warn!("instance unique ({NAME}) : {e}");
    }
}

/// Objet servi par l'interface en cours.
struct Gui {
    events: mpsc::UnboundedSender<TrayEvent>,
}

#[zbus::interface(name = "io.github.adamrse.AddrGui1")]
impl Gui {
    /// Affiche la fenêtre (seconde instance lancée).
    fn show(&self) {
        let _ = self.events.send(TrayEvent::Show);
    }
}

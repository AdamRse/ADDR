//! Choix du Loadout actif, modifications, couleurs, et lecture de l'état publié.

use std::collections::VecDeque;

use addr_core::LoadoutId;
use addr_ipc::AddrProxy;
use tokio::sync::mpsc;

use super::daemon::{exe_replaced, is_outdated, reload};
use super::{
    Bus, Client, Command, ErrorKind, LoadoutEntry, Notice, Session, Snapshot, Update, display_order,
};
use crate::edit::{self, Done, Edit};

impl<F: Fn(Update)> Client<F> {
    pub(super) async fn select_loadout(&self, s: &Session, id: &str) {
        match s.bus.as_ref().filter(|_| s.snap.daemon_running) {
            Some(b) => {
                if let Err(e) = b.proxy.set_active_loadout(id).await {
                    self.error(ErrorKind::SelectLoadout, addr_ipc::error_message(&e));
                }
            }
            None => self.select_direct(id),
        }
    }

    /// Enregistre les couleurs dans la souris (par le démon). Renvoie vrai si la demande
    /// est partie (l'état est alors relu).
    pub(super) async fn save_lighting(&self, s: &Session, id: &str) -> bool {
        let Some(b) = s.bus.as_ref().filter(|_| s.snap.daemon_running) else {
            return false;
        };
        match b.proxy.save_lighting(id).await {
            Ok(()) => (self.notify)(Update::Notice(Notice::LightingSaved)),
            Err(e) => self.error(ErrorKind::SaveLighting, addr_ipc::error_message(&e)),
        }
        true
    }

    /// Modification demandée par l'interface, regroupée avec celles qu'elle rend inutiles.
    pub(super) async fn on_edit(
        &self,
        s: &mut Session,
        e: Edit,
        rx: &mut mpsc::UnboundedReceiver<Command>,
    ) {
        let e = coalesce(e, rx, &mut s.queued);
        self.edit(e, s.bus.as_ref(), s.snap.daemon_running).await;
    }

    /// Applique une modification puis prévient le démon. Renvoie vrai si elle a réussi.
    pub(super) async fn edit(&self, edit: Edit, bus: Option<&Bus>, running: bool) -> bool {
        match edit::apply(&self.store, edit) {
            Ok(done) => {
                if let Done::Created(id) = done {
                    (self.notify)(Update::Created(id.to_string()));
                }
                reload(bus, running).await;
                true
            }
            Err(e) => {
                self.error(ErrorKind::Edit, e.to_string());
                false
            }
        }
    }

    /// Image de profil décodée ; illisible : journalisée, image par défaut.
    fn image(&self, id: &str) -> Option<crate::picture::Pixels> {
        let png = self.store.image(&id.parse().ok()?).ok()??;
        crate::picture::decode(&png)
            .inspect_err(|e| log::warn!("image de « {id} » : {e}"))
            .ok()
    }

    fn select_direct(&self, id: &str) {
        let result = id
            .parse::<LoadoutId>()
            .map_err(|e| e.to_string())
            .and_then(|id| self.store.set_active(&id).map_err(|e| e.to_string()));
        if let Err(e) = result {
            self.error(ErrorKind::SelectLoadout, e);
        }
    }

    /// Relit l'état (démon s'il est présent, sinon fichiers) et le publie.
    pub(super) async fn publish(&self, bus: Option<&Bus>) -> Snapshot {
        let mut snap = Snapshot {
            bus_available: bus.is_some(),
            ..Snapshot::default()
        };
        let mut active = None;
        if let Some(b) = bus {
            snap.daemon_running = matches!(addr_ipc::daemon_running(&b.conn).await, Ok(true));
            if snap.daemon_running {
                match read_daemon(&b.proxy, &mut snap).await {
                    Ok(id) => active = Some(id),
                    // Démon en train de s'arrêter : on le traite comme absent.
                    Err(e) => {
                        log::debug!("lecture du démon : {e}");
                        snap.daemon_running = false;
                    }
                }
            }
        }
        match self.store.list() {
            Ok(entries) => {
                snap.loadouts = entries
                    .into_iter()
                    .map(|e| LoadoutEntry {
                        image: e.loadout.as_ref().ok().and_then(|_| self.image(&e.id)),
                        id: e.id,
                        loadout: e.loadout.map_err(|e| e.to_string()),
                    })
                    .collect();
                display_order(&mut snap.loadouts);
            }
            Err(e) => self.error(ErrorKind::ReadLoadouts, e.to_string()),
        }
        // Vérifié à chaque nouvel état (redémarrage du démon après une mise à jour…).
        snap.gui_outdated = is_outdated(&snap.version, env!("CARGO_PKG_VERSION"), exe_replaced());
        snap.active = active.unwrap_or_else(|| {
            self.store
                .active()
                .unwrap_or_else(|_| LoadoutId::default_id())
                .to_string()
        });
        (self.notify)(Update::State(snap.clone()));
        snap
    }
}

/// Saute les modifications déjà en attente que la suivante rend inutiles (glissé d'un
/// curseur d'intensité) ; la première commande d'un autre type est mise de côté.
fn coalesce(
    mut edit: Edit,
    rx: &mut mpsc::UnboundedReceiver<Command>,
    queued: &mut VecDeque<Command>,
) -> Edit {
    if !queued.is_empty() {
        return edit;
    }
    while let Ok(next) = rx.try_recv() {
        match next {
            Command::Edit(newer) if edit.superseded_by(&newer) => edit = newer,
            other => {
                queued.push_back(other);
                break;
            }
        }
    }
    edit
}

/// Lit les propriétés du démon ; renvoie l'identifiant du Loadout actif.
async fn read_daemon(proxy: &AddrProxy<'_>, snap: &mut Snapshot) -> zbus::Result<String> {
    let active = proxy.active_loadout().await?;
    snap.mouse_connected = proxy.mouse_connected().await?;
    // Démon plus ancien sans cette propriété : aucun bouton bloqué en plus.
    snap.fixed_buttons = proxy.fixed_buttons().await.unwrap_or_default();
    // Démon plus ancien : couleurs inconnues.
    snap.mouse_lighting =
        addr_ipc::lighting_from_wire(&proxy.mouse_lighting().await.unwrap_or_default());
    snap.window_class = proxy.active_window().await?.0;
    snap.window_backend = proxy.window_backend().await?;
    snap.version = proxy.version().await?;
    Ok(active)
}

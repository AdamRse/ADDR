//! Icône dans la zone de notification (option `close_to_tray`) : protocole
//! StatusNotifierItem de KDE/freedesktop et menu `com.canonical.dbusmenu`, servis sur le bus
//! de session du thread client (zbus, sans dépendance de plus). Clic : afficher ou cacher la
//! fenêtre ; menu : Afficher, Quitter.
//!
//! L'icône existe tant que le nom `org.kde.StatusNotifierItem-<pid>-1` est tenu : le rendre
//! la retire (l'hôte, Plasma, suit les noms du bus). Sans hôte (`StatusNotifierWatcher`
//! absent, GNOME sans extension), [`Tray::start`] échoue et fermer quitte l'interface.

use std::collections::HashMap;

use tokio::sync::mpsc;
use zbus::fdo;
use zbus::{OwnedObjectPath, OwnedVariant, Variant};

/// Icône (originaux dans `images/logos/`, version réduite générée, D72).
const ICON_PNG: &[u8] = include_bytes!("../../../images/icons/sidebar-128.png");

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";

/// Identifiants des entrées du menu (0 = racine).
const MENU_SHOW: i32 = 1;
const MENU_QUIT: i32 = 3;

/// Action demandée depuis l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Clic sur l'icône : afficher la fenêtre, ou la cacher si elle est affichée.
    Toggle,
    /// Afficher la fenêtre (menu, ou une seconde instance lancée).
    Show,
    /// Quitter l'interface.
    Quit,
}

/// Textes du menu (traduits côté Slint).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    /// « Afficher ADDR ».
    pub show: String,
    /// « Quitter ».
    pub quit: String,
}

/// Icône publiée ; [`Tray::stop`] la retire.
pub struct Tray {
    conn: zbus::Connection,
    name: String,
}

impl Tray {
    /// Publie l'icône et la déclare à l'hôte de la zone de notification.
    pub async fn start(
        conn: &zbus::Connection,
        labels: TrayLabels,
        events: mpsc::UnboundedSender<TrayEvent>,
    ) -> Result<Self, TrayError> {
        let pixmap = icon_pixmap(ICON_PNG)?;
        let server = conn.object_server();
        server
            .at(
                ITEM_PATH,
                Item {
                    pixmap,
                    events: events.clone(),
                },
            )
            .await?;
        server.at(MENU_PATH, Menu { labels, events }).await?;
        let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let tray = Self {
            conn: conn.clone(),
            name,
        };
        if let Err(e) = tray.register().await {
            tray.stop().await;
            return Err(e.into());
        }
        Ok(tray)
    }

    async fn register(&self) -> zbus::Result<()> {
        self.conn.request_name(self.name.as_str()).await?;
        self.conn
            .call_method(
                Some("org.kde.StatusNotifierWatcher"),
                "/StatusNotifierWatcher",
                Some("org.kde.StatusNotifierWatcher"),
                "RegisterStatusNotifierItem",
                &(self.name.as_str(),),
            )
            .await
            .map(drop)
    }

    /// Retire l'icône (nom rendu, objets retirés du bus).
    pub async fn stop(self) {
        let _ = self.conn.release_name(self.name.as_str()).await;
        let server = self.conn.object_server();
        let _ = server.remove::<Item, _>(ITEM_PATH).await;
        let _ = server.remove::<Menu, _>(MENU_PATH).await;
    }
}

/// Échec de la publication de l'icône.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    /// Bus ou hôte de la zone de notification absent.
    #[error("zone de notification indisponible : {0}")]
    Dbus(#[from] zbus::Error),
    /// Icône illisible (fichier embarqué).
    #[error("icône illisible : {0}")]
    Icon(String),
}

/// Image au format attendu par `IconPixmap` : largeur, hauteur, pixels ARGB32 (octets dans
/// l'ordre A, R, V, B).
type Pixmap = (i32, i32, Vec<u8>);

/// Décode le PNG embarqué (RGBA ou niveaux de gris avec alpha) en ARGB32.
fn icon_pixmap(png_data: &[u8]) -> Result<Pixmap, TrayError> {
    let bad = |e: &dyn std::fmt::Display| TrayError::Icon(e.to_string());
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_data));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| bad(&e))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| TrayError::Icon("image trop grande".into()))?;
    let mut buf = vec![0; size];
    let frame = reader.next_frame(&mut buf).map_err(|e| bad(&e))?;
    let data = buf.get(..frame.buffer_size()).unwrap_or_default();
    let argb: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, a]| [a, r, g, b])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [a, v, v, v])
            .collect(),
        other => return Err(TrayError::Icon(format!("couleurs {other:?}"))),
    };
    let side = |n: u32| i32::try_from(n).map_err(|e| bad(&e));
    Ok((side(frame.width)?, side(frame.height)?, argb))
}

/// Objet `org.kde.StatusNotifierItem`.
struct Item {
    pixmap: Pixmap,
    events: mpsc::UnboundedSender<TrayEvent>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    /// Clic principal.
    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.events.send(TrayEvent::Toggle);
    }

    /// Clic du milieu : comme le clic principal.
    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.events.send(TrayEvent::Toggle);
    }

    /// Menu demandé sans dbusmenu (hôtes anciens) : la fenêtre est affichée.
    fn context_menu(&self, _x: i32, _y: i32) {
        let _ = self.events.send(TrayEvent::Show);
    }

    /// Molette sur l'icône : sans effet.
    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(property)]
    fn category(&self) -> &str {
        "Hardware"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "addr"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "ADDR"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        vec![self.pixmap.clone()]
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<Pixmap>, String, String) {
        (String::new(), Vec::new(), "ADDR".into(), String::new())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).unwrap_or_default()
    }
}

/// Entrée du menu : identifiant, propriétés, sous-entrées.
type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);

/// Objet `com.canonical.dbusmenu` : menu fixe Afficher / séparateur / Quitter.
struct Menu {
    labels: TrayLabels,
    events: mpsc::UnboundedSender<TrayEvent>,
}

impl Menu {
    /// Propriétés d'une entrée (vide si l'identifiant est inconnu).
    fn properties(&self, id: i32) -> HashMap<String, OwnedVariant> {
        let entries: Vec<(&str, Variant<'_>)> = match id {
            0 => vec![("children-display", Variant::from("submenu"))],
            MENU_SHOW => vec![("label", Variant::from(self.labels.show.as_str()))],
            2 => vec![("type", Variant::from("separator"))],
            MENU_QUIT => vec![
                ("label", Variant::from(self.labels.quit.as_str())),
                ("icon-name", Variant::from("application-exit")),
            ],
            _ => Vec::new(),
        };
        entries
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_owned(), OwnedVariant::try_from(v).ok()?)))
            .collect()
    }

    fn entry(&self, id: i32, children: Vec<OwnedVariant>) -> Layout {
        (id, self.properties(id), children)
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    /// Arbre du menu (révision 1, il ne change jamais).
    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        let children = if parent_id == 0 {
            [MENU_SHOW, 2, MENU_QUIT]
                .into_iter()
                .filter_map(|id| {
                    OwnedVariant::try_from(Variant::from(self.entry(id, Vec::new()))).ok()
                })
                .collect()
        } else {
            Vec::new()
        };
        Ok((1, self.entry(parent_id, children)))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedVariant>)> {
        let ids = if ids.is_empty() {
            vec![0, MENU_SHOW, 2, MENU_QUIT]
        } else {
            ids
        };
        ids.into_iter()
            .map(|id| (id, self.properties(id)))
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<OwnedVariant> {
        self.properties(id)
            .remove(name)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("{id}/{name}")))
    }

    /// Clic sur une entrée.
    fn event(&self, id: i32, event_id: &str, _data: OwnedVariant, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let event = match id {
            MENU_SHOW => TrayEvent::Show,
            MENU_QUIT => TrayEvent::Quit,
            _ => return,
        };
        let _ = self.events.send(event);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedVariant, u32)>) -> Vec<i32> {
        for (id, event_id, data, timestamp) in events {
            self.event(id, &event_id, data, timestamp);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_icon_decodes_to_argb() {
        let (w, h, data) = icon_pixmap(ICON_PNG).unwrap();
        assert_eq!((w, h), (128, 128));
        assert_eq!(data.len(), 128 * 128 * 4);
        // Coins transparents, au moins un pixel opaque.
        assert!(data.as_chunks::<4>().0.iter().any(|p| p[0] == 0xff));
    }

    #[test]
    fn menu_layout_lists_show_and_quit() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let menu = Menu {
            labels: TrayLabels {
                show: "Afficher ADDR".into(),
                quit: "Quitter".into(),
            },
            events: tx,
        };
        let (revision, (id, _, children)) = menu.get_layout(0, -1, Vec::new()).unwrap();
        assert_eq!((revision, id, children.len()), (1, 0, 3));
        let label = menu.get_property(MENU_QUIT, "label").unwrap();
        assert_eq!(label.downcast_ref::<&str>().unwrap(), "Quitter");
        menu.event(MENU_QUIT, "clicked", OwnedVariant::from(0u8), 0);
        menu.event(MENU_SHOW, "hovered", OwnedVariant::from(0u8), 0);
        assert_eq!(rx.try_recv(), Ok(TrayEvent::Quit));
        assert!(rx.try_recv().is_err());
    }
}

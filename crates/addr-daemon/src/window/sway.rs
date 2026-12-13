//! Backend Sway : IPC i3 (`$SWAYSOCK`), abonnement aux événements `window` et `workspace`.
//!
//! Message : `i3-ipc`, longueur et type (u32, ordre natif), puis JSON. La fenêtre active au
//! démarrage vient de `GET_TREE` ; ensuite, `window` `focus` signale chaque changement et
//! `workspace` `focus` vers un espace vide signale « aucune fenêtre ». À la fermeture de la
//! fenêtre active, l'arbre est relu une fois (une autre fenêtre ou l'espace vide reçoit le
//! focus, sans événement `focus` dans ce dernier cas). Socket : `$SWAYSOCK`, sinon le plus récent
//! `$XDG_RUNTIME_DIR/sway-ipc.*.sock` (démon lancé avant Sway).

use std::path::{Path, PathBuf};

use addr_core::WindowInfo;
use anyhow::Context;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::task::JoinHandle;

use super::{BoxFuture, Reporter, WindowSender, WindowWatcher};

/// En-tête de chaque message.
const MAGIC: &[u8; 6] = b"i3-ipc";
/// Requête d'abonnement.
const SUBSCRIBE: u32 = 2;
/// Requête de l'arbre des fenêtres.
const GET_TREE: u32 = 4;
/// Événement `workspace` (bit de poids fort : événement).
const EVENT_WORKSPACE: u32 = 0x8000_0000;
/// Événement `window`.
const EVENT_WINDOW: u32 = 0x8000_0003;
/// Taille maximale d'un message (l'arbre d'une grosse session reste très en dessous).
const MAX_LEN: usize = 16 << 20;

/// Backend Sway.
#[derive(Default)]
pub struct Sway {
    task: Option<JoinHandle<()>>,
}

impl WindowWatcher for Sway {
    fn name(&self) -> &'static str {
        "sway"
    }

    fn detect<'a>(&'a self, _conn: &'a zbus::Connection) -> BoxFuture<'a, bool> {
        Box::pin(async { socket_path().is_some() })
    }

    fn start<'a>(
        &'a mut self,
        _conn: &'a zbus::Connection,
        events: WindowSender,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            let path = socket_path().context("socket Sway introuvable")?;
            // Abonnement avant la lecture de l'arbre : aucun changement n'est manqué.
            let mut stream = connect(&path).await?;
            send(&mut stream, SUBSCRIBE, br#"["window","workspace"]"#).await?;
            let (_, reply) = read_message(&mut stream).await?;
            let reply: Value = serde_json::from_slice(&reply)?;
            anyhow::ensure!(reply["success"] == true, "abonnement refusé : {reply}");

            let mut reporter = Reporter::new(events);
            reporter.report(focused_window(&path).await?);
            self.task = Some(tokio::spawn(run(stream, reporter, async move || {
                focused_window(&path).await
            })));
            Ok(())
        })
    }

    fn stop(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            if let Some(task) = self.task.take() {
                task.abort();
            }
        })
    }
}

/// Socket IPC de l'instance Sway en cours.
fn socket_path() -> Option<PathBuf> {
    let is_sway = |p: &Path| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("sway-ipc.") && n.ends_with(".sock"))
    };
    std::env::var_os("SWAYSOCK")
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .or_else(|| super::newest(&super::runtime_dir()?, is_sway))
}

async fn connect(path: &Path) -> anyhow::Result<UnixStream> {
    UnixStream::connect(path)
        .await
        .with_context(|| format!("{}", path.display()))
}

/// Envoie une requête.
async fn send(w: &mut (impl AsyncWrite + Unpin), kind: u32, payload: &[u8]) -> anyhow::Result<()> {
    let len = u32::try_from(payload.len())?;
    let mut msg = Vec::with_capacity(14 + payload.len());
    msg.extend_from_slice(MAGIC);
    msg.extend_from_slice(&len.to_ne_bytes());
    msg.extend_from_slice(&kind.to_ne_bytes());
    msg.extend_from_slice(payload);
    w.write_all(&msg).await?;
    Ok(())
}

/// Lit un message : (type, contenu JSON).
async fn read_message(r: &mut (impl AsyncRead + Unpin)) -> anyhow::Result<(u32, Vec<u8>)> {
    let mut header = [0u8; 14];
    r.read_exact(&mut header).await?;
    anyhow::ensure!(header.starts_with(MAGIC), "en-tête IPC invalide");
    let word =
        |i: usize| u32::from_ne_bytes([header[i], header[i + 1], header[i + 2], header[i + 3]]);
    let len = usize::try_from(word(6))?;
    anyhow::ensure!(len <= MAX_LEN, "message IPC trop long ({len} octets)");
    let mut payload = vec![0; len];
    r.read_exact(&mut payload).await?;
    Ok((word(10), payload))
}

/// Fenêtre qui a le focus, d'après l'arbre (`GET_TREE`).
async fn focused_window(path: &Path) -> anyhow::Result<WindowInfo> {
    let mut query = connect(path).await?;
    send(&mut query, GET_TREE, b"").await?;
    let (_, tree) = read_message(&mut query).await?;
    let tree: Value = serde_json::from_slice(&tree)?;
    Ok(focused(&tree).map(window).unwrap_or_default())
}

/// Effet d'un événement sur la fenêtre active.
#[derive(Debug, PartialEq)]
enum Change {
    /// Nouvelle fenêtre active (vide : aucune).
    Window(WindowInfo),
    /// Fenêtre active fermée : relire l'arbre.
    Recheck,
}

/// Lit les événements jusqu'à l'arrêt de Sway ou du démon ; `recheck` relit l'arbre.
async fn run(
    mut stream: impl AsyncRead + Unpin,
    mut reporter: Reporter,
    mut recheck: impl AsyncFnMut() -> anyhow::Result<WindowInfo>,
) {
    loop {
        let (kind, payload) = match read_message(&mut stream).await {
            Ok(m) => m,
            Err(e) => {
                log::info!("Sway : IPC fermé ({e})");
                return;
            }
        };
        let Ok(event) = serde_json::from_slice::<Value>(&payload) else {
            continue;
        };
        let window = match parse_event(kind, &event) {
            Some(Change::Window(w)) => w,
            Some(Change::Recheck) => match recheck().await {
                Ok(w) => w,
                Err(e) => {
                    log::warn!("Sway : fenêtre active : {e:#}");
                    continue;
                }
            },
            None => continue,
        };
        if !reporter.report(window) {
            return;
        }
    }
}

/// Effet d'un événement ; `None` s'il ne change pas la fenêtre active.
fn parse_event(kind: u32, event: &Value) -> Option<Change> {
    let change = event["change"].as_str()?;
    match (kind, change) {
        (EVENT_WINDOW, "focus") => Some(Change::Window(window(&event["container"]))),
        (EVENT_WINDOW, "close") if event["container"]["focused"] == true => Some(Change::Recheck),
        // Espace de travail vide : c'est lui qui a le focus.
        (EVENT_WORKSPACE, "focus") if event["current"]["focused"] == true => {
            Some(Change::Window(WindowInfo::default()))
        }
        _ => None,
    }
}

/// Nœud qui a le focus dans l'arbre (`GET_TREE`).
fn focused(node: &Value) -> Option<&Value> {
    if node["focused"] == true {
        return Some(node);
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|k| node[k].as_array())
        .flatten()
        .find_map(focused)
}

/// Fenêtre d'un nœud : `app_id` (Wayland) ou `class`/`instance` (XWayland) ; vide pour un
/// espace de travail ou un écran.
fn window(node: &Value) -> WindowInfo {
    if !matches!(node["type"].as_str(), Some("con" | "floating_con")) {
        return WindowInfo::default();
    }
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let props = &node["window_properties"];
    let class = text(&node["app_id"])
        .or_else(|| text(&props["class"]))
        .unwrap_or_default();
    let name = text(&node["app_id"])
        .or_else(|| text(&props["instance"]))
        .unwrap_or_else(|| class.clone());
    WindowInfo { class, name }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::sync::mpsc;

    use super::*;

    fn info(class: &str, name: &str) -> WindowInfo {
        WindowInfo {
            class: class.into(),
            name: name.into(),
        }
    }

    #[test]
    fn windows_from_wayland_and_xwayland_nodes() {
        let wayland = json!({"type": "con", "app_id": "foot", "window_properties": null});
        let x11 = json!({"type": "con", "app_id": null,
            "window_properties": {"class": "steam_app_730", "instance": "cs2"}});
        let workspace = json!({"type": "workspace", "focused": true});
        assert_eq!(window(&wayland), info("foot", "foot"));
        assert_eq!(window(&x11), info("steam_app_730", "cs2"));
        assert_eq!(window(&workspace), WindowInfo::default());
    }

    #[test]
    fn finds_focused_node_in_tree() {
        let tree = json!({"type": "root", "focused": false, "nodes": [
            {"type": "output", "focused": false, "nodes": [
                {"type": "workspace", "focused": false, "nodes": [
                    {"type": "con", "focused": false, "app_id": "a"}],
                 "floating_nodes": [
                    {"type": "floating_con", "focused": true, "app_id": "b"}]}]}]});
        assert_eq!(focused(&tree).map(window), Some(info("b", "b")));
        assert_eq!(focused(&json!({"focused": false})), None);
    }

    #[test]
    fn events_that_change_the_active_window() {
        let focus = json!({"change": "focus", "container": {"type": "con", "app_id": "a"}});
        let close = json!({"change": "close", "container": {"type": "con", "focused": true}});
        let close_other = json!({"change": "close", "container": {"focused": false}});
        let title = json!({"change": "title", "container": {"type": "con", "app_id": "a"}});
        let empty = json!({"change": "focus", "current": {"focused": true}});
        let busy = json!({"change": "focus", "current": {"focused": false}});
        let empty_window = Some(Change::Window(WindowInfo::default()));
        assert_eq!(
            parse_event(EVENT_WINDOW, &focus),
            Some(Change::Window(info("a", "a")))
        );
        assert_eq!(parse_event(EVENT_WINDOW, &close), Some(Change::Recheck));
        assert_eq!(parse_event(EVENT_WINDOW, &close_other), None);
        assert_eq!(parse_event(EVENT_WINDOW, &title), None);
        assert_eq!(parse_event(EVENT_WORKSPACE, &empty), empty_window);
        assert_eq!(parse_event(EVENT_WORKSPACE, &busy), None);
    }

    #[tokio::test]
    async fn reads_events_until_closed() {
        let mut stream = Vec::new();
        let focus = br#"{"change":"focus","container":{"type":"con","app_id":"cs2"}}"#;
        send(&mut stream, EVENT_WINDOW, focus).await.ok();
        send(&mut stream, EVENT_WINDOW, b"not json").await.ok();
        let close = br#"{"change":"close","container":{"type":"con","focused":true}}"#;
        send(&mut stream, EVENT_WINDOW, close).await.ok();
        send(
            &mut stream,
            EVENT_WORKSPACE,
            br#"{"change":"focus","current":{"focused":true}}"#,
        )
        .await
        .ok();
        stream.extend_from_slice(b"i3-ipc"); // message tronqué : fin de lecture
        let (tx, mut rx) = mpsc::unbounded_channel();
        run(&stream[..], Reporter::new(tx), async || {
            Ok(info("foot", "foot"))
        })
        .await;
        assert_eq!(rx.recv().await, Some(info("cs2", "cs2")));
        assert_eq!(rx.recv().await, Some(info("foot", "foot")));
        assert_eq!(rx.recv().await, Some(WindowInfo::default()));
        assert_eq!(rx.recv().await, None);
    }
}

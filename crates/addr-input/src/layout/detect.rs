//! Détection du layout actif et suivi de ses changements (D26).
//!
//! Ordre : réglage manuel → KDE (D-Bus `org.kde.keyboard`) → `~/.config/kxkbrc` →
//! `XKB_DEFAULT_*` → `localectl` (D-Bus `org.freedesktop.locale1`) → `us`.
//! Le suivi à chaud écoute le signal KDE `layoutChanged` : aucun polling.

use std::fmt;
use std::future::poll_fn;
use std::path::PathBuf;
use std::pin::Pin;
use std::task::Poll;

use addr_core::KeyboardLayout;
use zbus::export::futures_core::Stream;
use zbus::proxy::SignalStream;

/// Interface D-Bus de KDE (kded, module keyboard).
#[zbus::proxy(
    interface = "org.kde.KeyboardLayouts",
    default_service = "org.kde.keyboard",
    default_path = "/Layouts"
)]
trait KdeLayouts {
    /// Index du layout actif dans la liste.
    #[zbus(name = "getLayout")]
    fn get_layout(&self) -> zbus::Result<u32>;
    /// Liste (nom court XKB, libellé personnalisé, description).
    #[zbus(name = "getLayoutsList")]
    fn get_layouts_list(&self) -> zbus::Result<Vec<(String, String, String)>>;
}

/// Signal KDE : le layout actif a changé (raccourci clavier, applet…).
const SIGNAL_CHANGED: &str = "layoutChanged";
/// Signal KDE : la liste des layouts a été modifiée dans les réglages.
const SIGNAL_LIST_CHANGED: &str = "layoutListChanged";

/// Service systemd-localed (`localectl`), bus système.
#[zbus::proxy(
    interface = "org.freedesktop.locale1",
    default_service = "org.freedesktop.locale1",
    default_path = "/org/freedesktop/locale1"
)]
trait Locale1 {
    /// Layouts X11 séparés par des virgules.
    #[zbus(property, name = "X11Layout")]
    fn x11_layout(&self) -> zbus::Result<String>;
    /// Variantes correspondantes.
    #[zbus(property, name = "X11Variant")]
    fn x11_variant(&self) -> zbus::Result<String>;
}

/// Origine du layout détecté.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Source {
    /// `keyboard_layout` dans `config.toml` (`addr layout set`).
    Manual,
    /// KDE Plasma, layout actif en direct.
    Kde,
    /// Fichier de réglages KDE `kxkbrc` (premier layout).
    Kxkbrc,
    /// Variables `XKB_DEFAULT_LAYOUT` / `XKB_DEFAULT_VARIANT`.
    Environment,
    /// Réglage système (`localectl`).
    Localed,
    /// Aucune source : QWERTY US.
    Default,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Source::Manual => "réglage manuel (addr layout set)",
            Source::Kde => "KDE Plasma",
            Source::Kxkbrc => "fichier KDE kxkbrc",
            Source::Environment => "variables XKB_DEFAULT_*",
            Source::Localed => "réglage système (localectl)",
            Source::Default => "par défaut",
        })
    }
}

/// Résultat de la détection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    /// Layout à utiliser.
    pub layout: KeyboardLayout,
    /// D'où il vient.
    pub source: Source,
}

/// Erreurs du suivi à chaud.
#[derive(Debug, thiserror::Error)]
pub enum DetectError {
    /// D-Bus ou KDE indisponible.
    #[error("KDE (org.kde.keyboard) injoignable : {0}")]
    Dbus(#[from] zbus::Error),
}

/// Détecte le layout à utiliser. N'échoue jamais : au pire, `us`.
pub async fn detect(manual: Option<&KeyboardLayout>) -> Detected {
    if let Some(layout) = manual {
        return found(layout.clone(), Source::Manual);
    }
    let lists = Lists::load().await;
    if let Ok(conn) = zbus::Connection::session().await
        && let Ok(Some(layout)) = kde_current(&conn, &lists).await
    {
        return found(layout, Source::Kde);
    }
    let ordered = [
        (&lists.kxkbrc, Source::Kxkbrc),
        (&lists.env, Source::Environment),
        (&lists.localed, Source::Localed),
    ];
    for (list, source) in ordered {
        if let Some(layout) = list.first() {
            return found(layout.clone(), source);
        }
    }
    found(KeyboardLayout::us(), Source::Default)
}

fn found(layout: KeyboardLayout, source: Source) -> Detected {
    Detected { layout, source }
}

/// Listes de layouts configurés ailleurs, pour compléter la variante que KDE ne donne pas.
#[derive(Debug, Default)]
struct Lists {
    kxkbrc: Vec<KeyboardLayout>,
    env: Vec<KeyboardLayout>,
    localed: Vec<KeyboardLayout>,
}

impl Lists {
    async fn load() -> Self {
        let kxkbrc = kxkbrc_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse_kxkbrc(&t))
            .unwrap_or_default();
        let var = |name| std::env::var(name).unwrap_or_default();
        let env = parse_lists(&var("XKB_DEFAULT_LAYOUT"), &var("XKB_DEFAULT_VARIANT"));
        let localed = localed_lists().await.unwrap_or_default();
        Self {
            kxkbrc,
            env,
            localed,
        }
    }

    /// Variante du layout `short` à la position `index`, si une liste la connaît.
    fn variant_for(&self, index: usize, short: &str) -> Option<KeyboardLayout> {
        [&self.kxkbrc, &self.env, &self.localed]
            .into_iter()
            .filter_map(|list| list.get(index))
            .find(|l| l.layout() == short)
            .cloned()
    }
}

/// Layout actif selon KDE ; `Ok(None)` si KDE répond une liste vide ou incohérente.
async fn kde_current(
    conn: &zbus::Connection,
    lists: &Lists,
) -> zbus::Result<Option<KeyboardLayout>> {
    let proxy = KdeLayoutsProxy::new(conn).await?;
    let index = proxy.get_layout().await?;
    let list = proxy.get_layouts_list().await?;
    let index = usize::try_from(index).unwrap_or(usize::MAX);
    let Some((short, _, _)) = list.get(index) else {
        return Ok(None);
    };
    Ok(lists
        .variant_for(index, short)
        .or_else(|| KeyboardLayout::new(short, None).ok()))
}

async fn localed_lists() -> zbus::Result<Vec<KeyboardLayout>> {
    let conn = zbus::Connection::system().await?;
    let proxy = Locale1Proxy::new(&conn).await?;
    let layouts = proxy.x11_layout().await?;
    let variants = proxy.x11_variant().await.unwrap_or_default();
    Ok(parse_lists(&layouts, &variants))
}

fn kxkbrc_path() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.config_dir().join("kxkbrc"))
}

/// Associe une liste de layouts et une liste de variantes (`"fr,us"`, `",intl"`).
/// Les noms invalides sont ignorés.
fn parse_lists(layouts: &str, variants: &str) -> Vec<KeyboardLayout> {
    let mut variants = variants.split(',');
    layouts
        .split(',')
        .map(|l| (l, variants.next()))
        .filter(|(l, _)| !l.trim().is_empty())
        .filter_map(|(l, v)| KeyboardLayout::new(l, v).ok())
        .collect()
}

/// Lit la section `[Layout]` de `kxkbrc` (`LayoutList`, `VariantList`, `Use`).
/// `Use=false` : KDE ne gère pas les layouts, la liste est ignorée.
fn parse_kxkbrc(text: &str) -> Vec<KeyboardLayout> {
    let mut in_layout = false;
    let (mut layouts, mut variants, mut used) = ("", "", true);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_layout = line == "[Layout]";
            continue;
        }
        if !in_layout {
            continue;
        }
        match line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
            Some(("LayoutList", v)) => layouts = v,
            Some(("VariantList", v)) => variants = v,
            Some(("Use", v)) => used = v != "false",
            _ => {}
        }
    }
    if used {
        parse_lists(layouts, variants)
    } else {
        Vec::new()
    }
}

/// Suivi des changements de layout sous KDE (signal D-Bus, aucun polling).
pub struct LayoutWatcher {
    conn: zbus::Connection,
    changed: SignalStream<'static>,
    list_changed: SignalStream<'static>,
    last: Option<KeyboardLayout>,
}

impl LayoutWatcher {
    /// S'abonne aux signaux de KDE sur la connexion de session donnée.
    pub async fn new(conn: &zbus::Connection) -> Result<Self, DetectError> {
        let proxy = KdeLayoutsProxy::new(conn).await?;
        // Vérifie que KDE répond, sinon l'abonnement attendrait indéfiniment.
        proxy.get_layout().await?;
        Ok(Self {
            conn: conn.clone(),
            changed: proxy.inner().receive_signal(SIGNAL_CHANGED).await?,
            list_changed: proxy.inner().receive_signal(SIGNAL_LIST_CHANGED).await?,
            last: None,
        })
    }

    /// Attend le prochain changement **effectif** de layout. `None` si KDE disparaît.
    pub async fn next(&mut self) -> Option<KeyboardLayout> {
        loop {
            let ended = poll_fn(|cx| {
                let a = Pin::new(&mut self.changed).poll_next(cx);
                let b = Pin::new(&mut self.list_changed).poll_next(cx);
                match (a, b) {
                    (Poll::Ready(None), _) | (_, Poll::Ready(None)) => Poll::Ready(true),
                    (Poll::Ready(Some(_)), _) | (_, Poll::Ready(Some(_))) => Poll::Ready(false),
                    _ => Poll::Pending,
                }
            })
            .await;
            if ended {
                return None;
            }
            let lists = Lists::load().await;
            let Ok(Some(layout)) = kde_current(&self.conn, &lists).await else {
                continue;
            };
            if self.last.as_ref() != Some(&layout) {
                self.last = Some(layout.clone());
                return Some(layout);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> KeyboardLayout {
        s.parse().unwrap()
    }

    #[test]
    fn parses_comma_lists() {
        assert_eq!(parse_lists("fr,us", ",intl"), [l("fr"), l("us(intl)")]);
        assert_eq!(parse_lists("de", ""), [l("de")]);
        assert_eq!(
            parse_lists("de,!!,us", "nodeadkeys"),
            [l("de(nodeadkeys)"), l("us")]
        );
        assert!(parse_lists("", "").is_empty());
    }

    #[test]
    fn parses_kxkbrc() {
        let text = "[Other]\nLayoutList=xx\n\n[Layout]\nDisplayNames=,\nLayoutList=fr,us\n\
                    Use=true\nVariantList=azerty,\n";
        assert_eq!(parse_kxkbrc(text), [l("fr(azerty)"), l("us")]);
        assert!(parse_kxkbrc("[Layout]\nLayoutList=fr\nUse=false\n").is_empty());
        assert!(parse_kxkbrc("[Other]\nLayoutList=fr\n").is_empty());
    }

    #[test]
    fn kde_variant_comes_from_matching_list() {
        let lists = Lists {
            kxkbrc: vec![l("fr(bepo)"), l("us")],
            env: vec![],
            localed: vec![l("de(nodeadkeys)")],
        };
        assert_eq!(lists.variant_for(0, "fr"), Some(l("fr(bepo)")));
        assert_eq!(lists.variant_for(1, "us"), Some(l("us")));
        // Position 0 : kxkbrc dit « fr », localed dit « de » → localed gagne pour « de ».
        assert_eq!(lists.variant_for(0, "de"), Some(l("de(nodeadkeys)")));
        assert_eq!(lists.variant_for(2, "fr"), None);
    }

    #[test]
    fn manual_setting_wins() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let de = l("de");
        let got = rt.block_on(detect(Some(&de)));
        assert_eq!(got, found(de, Source::Manual));
    }

    /// Session réelle : affiche le layout détecté (`cargo test -- --ignored --nocapture`).
    #[test]
    #[ignore = "dépend de la session de bureau"]
    fn detects_session_layout() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let got = rt.block_on(detect(None));
        println!("layout détecté : {} ({})", got.layout, got.source);
        assert_ne!(got.source, Source::Manual);
    }
}

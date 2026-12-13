//! `addr window …` : fenêtre active (vue par le démon) et règles de fenêtre des Loadouts.

use addr_core::{LoadoutId, MatchKind, Store, WindowInfo, WindowRule};
use addr_ipc::AddrProxy;
use anyhow::{Context, bail};

use crate::bus;

/// Sous-commandes de `addr window`.
#[derive(clap::Subcommand)]
pub enum Command {
    /// Fenêtre active et Loadout correspondant (par défaut).
    Current {
        /// Attend la prochaine fenêtre activée : lancer la commande puis cliquer sur le jeu.
        #[arg(long)]
        next: bool,
    },
    /// Affiche chaque changement de fenêtre active (Ctrl+C pour arrêter).
    Watch,
    /// Règles de fenêtre de tous les Loadouts.
    List,
    /// Ajoute une règle au Loadout actif (ou --loadout ID).
    Add {
        /// Classe de fenêtre (`cs2`, `steam_app_730`) ; absente avec --next.
        #[arg(required_unless_present = "next")]
        class: Option<String>,
        /// Prend la classe de la prochaine fenêtre activée (cliquer sur le jeu).
        #[arg(long, conflicts_with = "class")]
        next: bool,
        /// La classe doit seulement contenir le texte (par défaut : nom exact).
        #[arg(long)]
        contains: bool,
        /// Respecte les majuscules (par défaut : ignorées).
        #[arg(long)]
        case_sensitive: bool,
        /// Loadout concerné (le Loadout actif par défaut).
        #[arg(long, value_name = "ID")]
        loadout: Option<LoadoutId>,
    },
    /// Retire les règles portant ce texte du Loadout actif (ou --loadout ID).
    Rm {
        /// Texte de la règle.
        class: String,
        /// Loadout concerné (le Loadout actif par défaut).
        #[arg(long, value_name = "ID")]
        loadout: Option<LoadoutId>,
    },
}

/// Exécute `addr window …` (sans sous-commande : `current`).
pub fn run(command: Option<Command>) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    match command.unwrap_or(Command::Current { next: false }) {
        Command::Current { next } => current(&store, next),
        Command::Watch => watch(&store),
        Command::List => list(&store),
        Command::Add {
            class,
            next,
            contains,
            case_sensitive,
            loadout,
        } => {
            let class = match class {
                Some(c) => c,
                None if next => {
                    let w = next_window()?;
                    if w.class.is_empty() {
                        bail!("aucune fenêtre (bureau vide) : recommencer en cliquant sur le jeu");
                    }
                    w.class
                }
                None => bail!("classe de fenêtre manquante"),
            };
            let rule = WindowRule {
                class,
                match_kind: if contains {
                    MatchKind::Contains
                } else {
                    MatchKind::Exact
                },
                case_sensitive,
            };
            add(&store, loadout, rule)
        }
        Command::Rm { class, loadout } => rm(&store, loadout, &class),
    }
}

/// Démon requis : la fenêtre active n'est connue que de lui (via son backend de compositeur).
async fn daemon() -> anyhow::Result<AddrProxy<'static>> {
    let Some((_, proxy)) = bus::daemon().await else {
        bail!("addrd ne tourne pas (lancement : systemctl --user start addrd)");
    };
    if proxy.window_backend().await?.is_empty() {
        bail!(
            "détection de fenêtre indisponible : bureaux pris en charge : KDE Plasma, GNOME \
             (après une reconnexion), Hyprland, Sway"
        );
    }
    Ok(proxy)
}

fn window(pair: (String, String)) -> WindowInfo {
    WindowInfo {
        class: pair.0,
        name: pair.1,
    }
}

/// Attend le prochain changement de fenêtre active signalé par le démon.
fn next_window() -> anyhow::Result<WindowInfo> {
    bus::runtime()?.block_on(async {
        let proxy = daemon().await?;
        let mut changes = proxy.receive_active_window_changed().await;
        // Le premier élément du flux est la valeur actuelle : on l'ignore.
        bus::next(&mut changes).await;
        println!("Cliquez sur la fenêtre voulue…");
        let change = bus::next(&mut changes)
            .await
            .context("démon arrêté pendant l'attente")?;
        Ok(window(change.get().await?))
    })
}

fn current(store: &Store, next: bool) -> anyhow::Result<()> {
    let (w, active) = if next {
        let w = next_window()?;
        let active = bus::runtime()?
            .block_on(async { anyhow::Ok(daemon().await?.active_loadout().await?) })?;
        (w, active)
    } else {
        bus::runtime()?.block_on(async {
            let proxy = daemon().await?;
            anyhow::Ok((
                window(proxy.active_window().await?),
                proxy.active_loadout().await?,
            ))
        })?
    };
    describe(store, &w);
    println!("Loadout actif : {active}");
    if !next {
        println!("(c'est le terminal : `addr window current --next` puis cliquer sur le jeu)");
    }
    Ok(())
}

/// Affiche une fenêtre et le Loadout que ses règles choisissent.
fn describe(store: &Store, w: &WindowInfo) {
    if w.is_empty() {
        println!("Fenêtre       : aucune (bureau)");
    } else {
        println!("Fenêtre       : classe « {} », nom « {} »", w.class, w.name);
    }
    let matched = store
        .window_rules()
        .ok()
        .and_then(|r| r.resolve(w).cloned());
    match matched {
        Some(id) => println!("Règle         : Loadout {id}"),
        None => println!("Règle         : aucune (Loadout choisi à la main)"),
    }
}

fn watch(store: &Store) -> anyhow::Result<()> {
    bus::runtime()?.block_on(async {
        let proxy = daemon().await?;
        let mut changes = proxy.receive_active_window_changed().await;
        println!("Changements de fenêtre (Ctrl+C pour arrêter) :");
        while let Some(change) = bus::next(&mut changes).await {
            let w = window(change.get().await?);
            let rule = store
                .window_rules()
                .ok()
                .and_then(|r| r.resolve(&w).cloned())
                .map_or_else(|| "-".to_owned(), |id| id.to_string());
            let class = if w.is_empty() { "(bureau)" } else { &w.class };
            println!("{class:<40} {:<30} → {rule}", w.name);
        }
        anyhow::Ok(())
    })
}

fn list(store: &Store) -> anyhow::Result<()> {
    let mut any = false;
    for entry in store.list()? {
        let Ok(l) = entry.loadout else { continue };
        if l.window_classes.is_empty() {
            continue;
        }
        any = true;
        let rules: Vec<String> = l.window_classes.iter().map(ToString::to_string).collect();
        println!("{} ({}) : {}", l.name, entry.id, rules.join(", "));
    }
    if !any {
        println!("Aucune règle de fenêtre (ajout : addr window add <classe> --loadout ID)");
    }
    Ok(())
}

fn target(store: &Store, loadout: Option<LoadoutId>) -> anyhow::Result<LoadoutId> {
    Ok(match loadout {
        Some(id) => id,
        None => store.active()?,
    })
}

fn add(store: &Store, loadout: Option<LoadoutId>, rule: WindowRule) -> anyhow::Result<()> {
    let id = target(store, loadout)?;
    let mut l = store.load(&id)?;
    if l.window_classes.contains(&rule) {
        println!("{} a déjà la règle {rule}", l.name);
        return Ok(());
    }
    // Avertit si la même classe déclenche déjà un autre Loadout.
    let probe = WindowInfo {
        class: rule.class.clone(),
        name: String::new(),
    };
    if let Some(other) = store.window_rules()?.resolve(&probe)
        && *other != id
    {
        println!(
            "Attention : « {} » active déjà le Loadout {other}",
            rule.class
        );
    }
    l.window_classes.push(rule.clone());
    store.save(&id, &l)?;
    println!("Règle ajoutée à {} ({id}) : {rule}", l.name);
    bus::notify_reload();
    Ok(())
}

fn rm(store: &Store, loadout: Option<LoadoutId>, class: &str) -> anyhow::Result<()> {
    let id = target(store, loadout)?;
    let mut l = store.load(&id)?;
    let before = l.window_classes.len();
    l.window_classes.retain(|r| r.class != class);
    if l.window_classes.len() == before {
        bail!("{} ({id}) n'a pas de règle « {class} »", l.name);
    }
    store.save(&id, &l)?;
    println!("Règle « {class} » retirée de {} ({id})", l.name);
    bus::notify_reload();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }

    fn parse(args: &[&str]) -> Result<Command, clap::Error> {
        Cli::try_parse_from(std::iter::once("window").chain(args.iter().copied()))
            .map(|c| c.command)
    }

    #[test]
    fn add_needs_a_class_or_next() {
        assert!(parse(&["add"]).is_err());
        assert!(parse(&["add", "cs2", "--next"]).is_err());
        assert!(matches!(
            parse(&["add", "--next", "--contains"]),
            Ok(Command::Add {
                class: None,
                next: true,
                contains: true,
                ..
            })
        ));
        assert!(matches!(
            parse(&[
                "add",
                "steam_app_",
                "--contains",
                "--case-sensitive",
                "--loadout",
                "cs2"
            ]),
            Ok(Command::Add {
                class: Some(_),
                contains: true,
                case_sensitive: true,
                loadout: Some(_),
                ..
            })
        ));
        assert!(matches!(
            parse(&["current", "--next"]),
            Ok(Command::Current { next: true })
        ));
    }
}

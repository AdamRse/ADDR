//! `addr rgb …` : éclairage d'un Loadout (section `[rgb]`).
//!
//! Les commandes modifient le fichier du Loadout puis demandent au démon de le réappliquer.
//! La souris ne reçoit que des valeurs actives (D62) : sans démon, rien n'est appliqué.

use addr_core::{Lighting, LoadoutId, RgbSettings, Store, Zone};
use addr_device::nxp::{self, Storage};
use anyhow::Context;

/// Arguments de `addr rgb`.
#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    /// Loadout concerné (le Loadout actif par défaut).
    #[arg(long, value_name = "ID", global = true)]
    loadout: Option<LoadoutId>,
}

/// Zones visées : une zone, ou `all` (toutes sauf l'indicateur DPI, qui garde la couleur du
/// palier).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    One(Zone),
    All,
}

impl Target {
    fn zones(self) -> Vec<Zone> {
        match self {
            Target::One(z) => vec![z],
            Target::All => Zone::ALL.into_iter().filter(|z| *z != Zone::Dpi).collect(),
        }
    }
}

fn parse_target(s: &str) -> Result<Target, String> {
    if s.eq_ignore_ascii_case("all") {
        return Ok(Target::All);
    }
    s.parse().map(Target::One)
}

/// Sous-commandes de `addr rgb`.
#[derive(clap::Subcommand, Debug, PartialEq, Eq)]
enum Command {
    /// Éclairage du Loadout et couleurs affichées par la souris (par défaut).
    Show,
    /// Règle une zone : `front`, `wheel`, `dpi`, `side`, `logo` ou `all` (toutes sauf `dpi`).
    /// Dès qu'une zone est réglée, les zones non réglées sont éteintes (sauf `dpi`, qui suit
    /// le palier).
    Set {
        /// Zone ou `all`.
        #[arg(value_parser = parse_target)]
        zone: Target,
        /// `#rrggbb` (couleur fixe) ou `off`.
        lighting: Lighting,
    },
    /// Retire le réglage d'une zone (`all` : toutes sauf `dpi`).
    Unset {
        /// Zone ou `all`.
        #[arg(value_parser = parse_target)]
        zone: Target,
    },
    /// Supprime la section `[rgb]` : le Loadout garde l'éclairage de la souris.
    Reset,
}

/// Exécute `addr rgb …`.
pub fn run(args: Args) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    let id = match args.loadout {
        Some(id) => id,
        None => store.active()?,
    };
    let command = args.command.unwrap_or(Command::Show);
    if command == Command::Show {
        return show(&store, &id);
    }
    let mut loadout = store.load(&id)?;
    let mut rgb = loadout.rgb.take().unwrap_or_default();
    edit(&mut rgb, &command);
    loadout.rgb = (!rgb.is_empty()).then_some(rgb);
    store.save(&id, &loadout)?;
    println!("{} ({id}) :", loadout.name);
    for line in describe(loadout.rgb.as_ref()) {
        println!("  {line}");
    }
    if !crate::bus::notify_reload() {
        println!("(addrd ne tourne pas : éclairage appliqué à son prochain démarrage)");
    }
    Ok(())
}

fn edit(rgb: &mut RgbSettings, command: &Command) {
    match command {
        Command::Show => {}
        Command::Set { zone, lighting } => {
            for z in zone.zones() {
                rgb.zones.insert(z, *lighting);
            }
        }
        Command::Unset { zone } => {
            for z in zone.zones() {
                rgb.zones.remove(&z);
            }
        }
        Command::Reset => rgb.zones.clear(),
    }
}

/// Description lisible d'une section `[rgb]` (une ligne).
pub fn describe(rgb: Option<&RgbSettings>) -> Vec<String> {
    let Some(r) = rgb.filter(|r| !r.is_empty()) else {
        return vec!["Éclairage : celui de la souris".into()];
    };
    let zones: Vec<String> = Zone::ALL
        .into_iter()
        .map(|z| match r.zones.get(&z) {
            Some(l) => format!("{z} {l}"),
            None if z == Zone::Dpi => format!("{z} palier"),
            None => format!("{z} off"),
        })
        .collect();
    vec![format!("Éclairage : {}", zones.join(" · "))]
}

fn show(store: &Store, id: &LoadoutId) -> anyhow::Result<()> {
    let loadout = store.load(id)?;
    println!("{} ({id}) :", loadout.name);
    for line in describe(loadout.rgb.as_ref()) {
        println!("  {line}");
    }
    let mut t = match crate::mouse::open()? {
        None => {
            println!("Souris absente.");
            return Ok(());
        }
        Some((_, crate::mouse::Mouse::Bragi(_))) => {
            println!("Souris : couleurs affichées non lisibles sur ce modèle.");
            return Ok(());
        }
        Some((_, crate::mouse::Mouse::Nxp(t))) => t,
    };
    let shown = nxp::read_colors(&mut t, Storage::Current).context("lecture des couleurs")?;
    // Ordre du protocole : avant, logo, molette, côté (indicateur DPI illisible).
    let names = [Zone::Front, Zone::Logo, Zone::Wheel, Zone::Side];
    let list: Vec<String> = names
        .iter()
        .zip(&shown)
        .map(|(z, c)| format!("{z} {c}"))
        .collect();
    println!("Souris (couleurs affichées) : {}", list.join(" · "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::Color;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: Args,
    }

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Cli::try_parse_from(std::iter::once("rgb").chain(args.iter().copied())).map(|c| c.args)
    }

    const RED: Lighting = Lighting::Static {
        color: Color::new(255, 0, 0),
    };

    #[test]
    fn parses_and_edits() {
        let a = parse(&["set", "all", "#ff0000", "--loadout", "cs2"]).unwrap();
        assert_eq!(a.loadout.unwrap().as_str(), "cs2");
        let mut rgb = RgbSettings::default();
        edit(&mut rgb, &a.command.unwrap());
        assert_eq!(rgb.zones.len(), 4);
        assert!(!rgb.zones.contains_key(&Zone::Dpi));
        let off = parse(&["set", "dpi", "off"]).unwrap().command.unwrap();
        edit(&mut rgb, &off);
        assert_eq!(rgb.zones[&Zone::Dpi], Lighting::Off);
        edit(
            &mut rgb,
            &parse(&["unset", "logo"]).unwrap().command.unwrap(),
        );
        assert!(!rgb.zones.contains_key(&Zone::Logo));
        edit(&mut rgb, &Command::Reset);
        assert!(rgb.is_empty());
        assert!(parse(&[]).unwrap().command.is_none());
        assert!(parse(&["set", "top", "#ff0000"]).is_err());
        assert!(parse(&["set", "logo", "red"]).is_err());
        assert!(parse(&["set", "logo"]).is_err());
    }

    #[test]
    fn describes_settings() {
        assert_eq!(describe(None), ["Éclairage : celui de la souris"]);
        let rgb = RgbSettings {
            zones: [(Zone::Logo, RED)].into_iter().collect(),
        };
        assert_eq!(
            describe(Some(&rgb)),
            ["Éclairage : front off · wheel off · dpi palier · side off · logo #ff0000"]
        );
    }
}

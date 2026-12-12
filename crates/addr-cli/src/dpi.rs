//! `addr dpi …` : réglages DPI et capteur d'un Loadout (section `[dpi]`).
//!
//! Les commandes modifient le fichier du Loadout puis demandent au démon de le réappliquer.
//! La souris ne reçoit que des valeurs actives (D46) : sans démon, rien n'est appliqué.

use addr_core::{DpiSettings, DpiStage, LoadoutId, Store};
use addr_device::bragi;
use addr_device::nxp::{self, Storage};
use anyhow::Context;

use crate::mouse::Mouse;

/// Arguments de `addr dpi`.
#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    /// Loadout concerné (le Loadout actif par défaut).
    #[arg(long, value_name = "ID", global = true)]
    loadout: Option<LoadoutId>,
}

/// Sous-commandes de `addr dpi`.
#[derive(clap::Subcommand, Debug, PartialEq, Eq)]
enum Command {
    /// Réglages du Loadout et valeurs actives de la souris (par défaut).
    Show,
    /// Paliers 1 à 5 : `800`, `800x1600` (X×Y), `800:#ff0000` (couleur de l'indicateur).
    Stages {
        /// Un à cinq paliers, dans l'ordre.
        #[arg(required = true, num_args = 1..=5)]
        stages: Vec<DpiStage>,
    },
    /// Palier sélectionné quand le Loadout s'applique (`none` : premier palier du Loadout,
    /// ou palier courant de la souris).
    Start {
        /// Numéro de palier (à partir de 1) ou `none`.
        #[arg(value_parser = parse_u8_or_none)]
        stage: OrNone<u8>,
    },
    /// DPI utilisé par `dpi shift` sans valeur (`none` : palier sniper de la souris).
    Sniper {
        /// 100 à 18000 par pas de 50, ou `none`.
        #[arg(value_parser = parse_u32_or_none)]
        dpi: OrNone<u32>,
    },
    /// Hauteur de décollage, 1 (bas) à 5 (haut), ou `none` (celle de la souris).
    Lift {
        /// 1 à 5 ou `none`.
        #[arg(value_parser = parse_u8_or_none)]
        lift: OrNone<u8>,
    },
    /// Correction d'angle : `on`, `off` ou `none` (celle de la souris).
    Snap {
        /// on, off ou none.
        #[arg(value_parser = parse_switch)]
        snap: OrNone<bool>,
    },
    /// Supprime la section `[dpi]` : le Loadout garde les réglages de la souris.
    Reset,
}

/// Exécute `addr dpi …`.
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
    let mut dpi = loadout.dpi.take().unwrap_or_default();
    match command {
        Command::Show => {}
        Command::Stages { stages } => dpi.stages = stages,
        Command::Start { stage } => dpi.start_stage = stage.0,
        Command::Sniper { dpi: d } => dpi.sniper = d.0,
        Command::Lift { lift } => dpi.lift = lift.0,
        Command::Snap { snap } => dpi.angle_snap = snap.0,
        Command::Reset => dpi = DpiSettings::default(),
    }
    loadout.dpi = (!dpi.is_empty()).then_some(dpi);
    store.save(&id, &loadout)?;
    println!("{} ({id}) :", loadout.name);
    for line in describe(loadout.dpi.as_ref()) {
        println!("  {line}");
    }
    if !crate::bus::notify_reload() {
        println!("(addrd ne tourne pas : réglages appliqués à son prochain démarrage)");
    }
    Ok(())
}

/// Description lisible d'une section `[dpi]` (une ligne par réglage).
pub fn describe(dpi: Option<&DpiSettings>) -> Vec<String> {
    let Some(d) = dpi.filter(|d| !d.is_empty()) else {
        return vec!["DPI : réglages de la souris".into()];
    };
    let mut out = Vec::new();
    if !d.stages.is_empty() {
        let list: Vec<String> = d.stages.iter().map(ToString::to_string).collect();
        out.push(format!("Paliers DPI : {}", list.join(" · ")));
    }
    if let Some(s) = d.start_stage {
        out.push(format!("Palier de départ : {s}"));
    }
    if let Some(s) = d.sniper {
        out.push(format!("Sniper : {s} DPI"));
    }
    if let Some(l) = d.lift {
        out.push(format!("Lift : {l}"));
    }
    if let Some(s) = d.angle_snap {
        out.push(format!("Angle snap : {}", if s { "oui" } else { "non" }));
    }
    out
}

fn show(store: &Store, id: &LoadoutId) -> anyhow::Result<()> {
    let loadout = store.load(id)?;
    println!("{} ({id}) :", loadout.name);
    for line in describe(loadout.dpi.as_ref()) {
        println!("  {line}");
    }
    let t = match crate::mouse::open()? {
        None => {
            println!("Souris absente.");
            return Ok(());
        }
        Some((_, Mouse::Bragi(mut t))) => {
            let (x, y) = bragi::read_dpi(&mut t).context("lecture du DPI de la souris")?;
            let snap = bragi::read_angle_snap(&mut t).context("lecture de l'angle snap")?;
            let mode = match bragi::read_mode(&mut t)? {
                bragi::Mode::Hardware => "profil de la souris",
                bragi::Mode::Software => "piloté par ADDR",
            };
            let dpi = if x == y {
                x.to_string()
            } else {
                format!("{x}x{y}")
            };
            println!(
                "Souris ({mode}) : DPI courant {dpi} · angle snap {} (paliers non lisibles sur ce modèle)",
                if snap { "oui" } else { "non" }
            );
            return Ok(());
        }
        Some((_, Mouse::Nxp(t))) => t,
    };
    let mut t = t;
    let d = nxp::read_dpi(&mut t, Storage::Current).context("lecture des DPI de la souris")?;
    println!(
        "Souris (valeurs actives) : palier {} · lift {} · angle snap {}",
        d.current,
        d.lift,
        if d.snap { "oui" } else { "non" }
    );
    for (i, s) in d.stages.iter().enumerate() {
        let name = if i == 0 {
            "sniper".to_owned()
        } else {
            format!("palier {i}")
        };
        let mut notes = Vec::new();
        if usize::from(d.current) == i {
            notes.push("courant");
        }
        if i > 0 && d.enabled_mask & (1 << i) == 0 {
            notes.push("désactivé");
        }
        let dpi = if s.x == s.y {
            s.x.to_string()
        } else {
            format!("{}x{}", s.x, s.y)
        };
        println!("  {name:<8} {dpi:>11}  {}  {}", s.color, notes.join(", "));
    }
    Ok(())
}

/// Valeur d'argument, ou `none` pour revenir au réglage de la souris (argument obligatoire :
/// un `Option` serait compris par clap comme un argument facultatif).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OrNone<T>(Option<T>);

fn is_none(s: &str) -> bool {
    matches!(s, "none" | "aucun" | "-")
}

fn parse_number_or_none<T: std::str::FromStr>(s: &str) -> Result<OrNone<T>, String> {
    if is_none(s) {
        return Ok(OrNone(None));
    }
    s.parse()
        .map(|v| OrNone(Some(v)))
        .map_err(|_| format!("nombre ou `none` attendu : {s}"))
}

fn parse_u8_or_none(s: &str) -> Result<OrNone<u8>, String> {
    parse_number_or_none(s)
}

fn parse_u32_or_none(s: &str) -> Result<OrNone<u32>, String> {
    parse_number_or_none(s)
}

fn parse_switch(s: &str) -> Result<OrNone<bool>, String> {
    match s {
        "on" | "oui" | "true" => Ok(OrNone(Some(true))),
        "off" | "non" | "false" => Ok(OrNone(Some(false))),
        _ if is_none(s) => Ok(OrNone(None)),
        _ => Err(format!("on, off ou none attendu : {s}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: Args,
    }

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Cli::try_parse_from(std::iter::once("dpi").chain(args.iter().copied())).map(|c| c.args)
    }

    #[test]
    fn parses_subcommands() {
        let a = parse(&["stages", "800", "1600x3200:#00ff00", "--loadout", "cs2"]).unwrap();
        assert_eq!(a.loadout.unwrap().as_str(), "cs2");
        let Some(Command::Stages { stages }) = a.command else {
            panic!("stages attendu");
        };
        assert_eq!(stages[1].to_string(), "1600x3200:#00ff00");
        assert_eq!(
            parse(&["snap", "on"]).unwrap().command,
            Some(Command::Snap {
                snap: OrNone(Some(true))
            })
        );
        assert_eq!(
            parse(&["sniper", "none"]).unwrap().command,
            Some(Command::Sniper { dpi: OrNone(None) })
        );
        assert!(parse(&[]).unwrap().command.is_none());
        assert!(parse(&["stages"]).is_err());
        assert!(parse(&["stages", "1", "2", "3", "4", "5", "6"]).is_err());
        assert!(parse(&["lift", "haut"]).is_err());
        assert!(parse(&["snap", "maybe"]).is_err());
        assert!(parse(&["lift"]).is_err());
    }

    #[test]
    fn describes_settings() {
        assert_eq!(describe(None), ["DPI : réglages de la souris"]);
        let d = DpiSettings {
            stages: vec![DpiStage::new(800), DpiStage::new(1600)],
            sniper: Some(400),
            angle_snap: Some(false),
            ..DpiSettings::default()
        };
        assert_eq!(
            describe(Some(&d)),
            [
                "Paliers DPI : 800 · 1600",
                "Sniper : 400 DPI",
                "Angle snap : non"
            ]
        );
    }
}

//! `addr rgb …` : couleurs fixes d'un Loadout (section `[rgb]`).
//!
//! Les commandes modifient le fichier du Loadout puis demandent au démon de le réappliquer
//! (valeurs actives, D62 : sans démon, rien n'est affiché). Un Loadout sans couleurs affiche
//! celles enregistrées dans la souris ; `import` les recopie, `save` y écrit celles du
//! Loadout (seule écriture en mémoire de la souris).

use addr_core::{Brightness, Color, Lighting, LoadoutId, RgbSettings, Store, Zone};
use addr_device::nxp::{self, Rgb, Storage};
use anyhow::{Context, bail};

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
    /// Règle une zone (une nouvelle couleur garde l'intensité de la zone) : `front`, `wheel`, `dpi`, `side`, `logo` ou `all` (toutes sauf `dpi`).
    /// Dès qu'une zone est réglée, les zones non réglées sont éteintes (sauf `dpi`, qui suit
    /// le palier).
    Set {
        /// Zone ou `all`.
        #[arg(value_parser = parse_target)]
        zone: Target,
        /// `#rrggbb` (couleur fixe) ou `off`.
        lighting: Lighting,
    },
    /// Intensité d'une zone en couleur fixe, de 0 à 100 % (`all` : toutes sauf `dpi`).
    Brightness {
        /// Zone ou `all`.
        #[arg(value_parser = parse_target)]
        zone: Target,
        /// Pour cent : `50` ou `50%`.
        percent: Brightness,
    },
    /// Retire le réglage d'une zone : éteinte (`dpi` : couleur du palier). `all` : toutes
    /// sauf `dpi`.
    Unset {
        /// Zone ou `all`.
        #[arg(value_parser = parse_target)]
        zone: Target,
    },
    /// Recopie dans le Loadout les couleurs enregistrées dans la souris (`dpi` inchangé).
    Import,
    /// Enregistre les couleurs du Loadout dans la mémoire de la souris (sans `dpi`) : elle
    /// les affiche quand le démon est arrêté.
    Save,
}

/// Zones des couleurs enregistrées, dans l'ordre du protocole (`0e 13 1N`, N = 0–3).
const STORED: [Zone; nxp::HW_COLOR_ZONES as usize] =
    [Zone::Front, Zone::Logo, Zone::Wheel, Zone::Side];

/// Exécute `addr rgb …`.
pub fn run(args: Args) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    let id = match args.loadout {
        Some(id) => id,
        None => store.active()?,
    };
    let command = args.command.unwrap_or(Command::Show);
    match command {
        Command::Show => return show(&store, &id),
        Command::Save => return save(&store, &id),
        _ => {}
    }
    let mut loadout = store.load(&id)?;
    let mouse = mouse_colors()?;
    if command == Command::Import && mouse.is_none() {
        bail!("couleurs de la souris illisibles (souris absente ou modèle 1be3)");
    }
    // Un Loadout sans couleurs part de celles qu'il affiche (celles de la souris).
    let mut rgb = RgbSettings::resolve(loadout.rgb.as_ref(), mouse.as_ref());
    edit(&mut rgb, &command, mouse.as_ref());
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

fn edit(rgb: &mut RgbSettings, command: &Command, mouse: Option<&RgbSettings>) {
    match command {
        Command::Show | Command::Save => {}
        Command::Set { zone, lighting } => {
            for z in zone.zones() {
                // Une nouvelle couleur garde l'intensité de la zone.
                let kept = match rgb.zones.get(&z) {
                    Some(Lighting::Static { brightness, .. }) => {
                        lighting.with_brightness(*brightness)
                    }
                    _ => None,
                };
                rgb.zones.insert(z, kept.unwrap_or(*lighting));
            }
        }
        Command::Brightness { zone, percent } => rgb.set_brightness(&zone.zones(), *percent),
        Command::Unset { zone } => {
            for z in zone.zones() {
                rgb.zones.remove(&z);
            }
        }
        Command::Import => {
            for (z, l) in mouse.map(|m| &m.zones).into_iter().flatten() {
                rgb.zones.insert(*z, *l);
            }
        }
    }
}

/// Couleurs enregistrées dans la souris : celles connues du démon, sinon lues directement
/// (`None` : souris absente ou modèle qui ne les expose pas).
fn mouse_colors() -> anyhow::Result<Option<RgbSettings>> {
    if let Some(wire) = crate::bus::runtime()?.block_on(async {
        let (_, proxy) = crate::bus::daemon().await?;
        proxy.mouse_lighting().await.ok()
    }) {
        return Ok(addr_ipc::lighting_from_wire(&wire));
    }
    let Some((_, crate::mouse::Mouse::Nxp(mut t))) = crate::mouse::open()? else {
        return Ok(None);
    };
    let colors = nxp::read_colors(&mut t, Storage::Stored).context("lecture des couleurs")?;
    Ok(Some(RgbSettings::fixed(
        STORED
            .into_iter()
            .zip(colors)
            .map(|(z, Rgb(r, g, b))| (z, Color::new(r, g, b))),
    )))
}

/// `addr rgb save` : par le démon s'il tourne (il réapplique ensuite), sinon directement.
fn save(store: &Store, id: &LoadoutId) -> anyhow::Result<()> {
    let loadout = store.load(id)?;
    let by_daemon = crate::bus::runtime()?.block_on(async {
        let (_, proxy) = crate::bus::daemon().await?;
        Some(proxy.save_lighting(id.as_str()).await)
    });
    match by_daemon {
        Some(Ok(())) => {}
        Some(Err(e)) => bail!("{}", crate::bus::message(&e)),
        None => {
            let rgb = RgbSettings::resolve(loadout.rgb.as_ref(), mouse_colors()?.as_ref());
            let Some((_, crate::mouse::Mouse::Nxp(mut t))) = crate::mouse::open()? else {
                bail!(
                    "souris absente, ou modèle (1be3) qui ne permet pas d'enregistrer ses couleurs"
                );
            };
            let colors = STORED.map(|z| {
                let c = rgb
                    .zones
                    .get(&z)
                    .map_or(Lighting::Off.color(), |l| l.color());
                Rgb(c.r, c.g, c.b)
            });
            nxp::save_colors(&mut t, &colors).context("écriture des couleurs")?;
        }
    }
    println!(
        "Couleurs de « {} » ({id}) enregistrées dans la souris.",
        loadout.name
    );
    Ok(())
}

/// Description lisible d'une section `[rgb]` (une ligne).
pub fn describe(rgb: Option<&RgbSettings>) -> Vec<String> {
    let Some(r) = rgb.filter(|r| !r.is_empty()) else {
        return vec!["Éclairage : couleurs de la souris".into()];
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
            println!("Souris : couleurs non lisibles sur ce modèle.");
            return Ok(());
        }
        Some((_, crate::mouse::Mouse::Nxp(t))) => t,
    };
    // Indicateur DPI illisible.
    for (storage, label) in [
        (Storage::Current, "affichées"),
        (Storage::Stored, "enregistrées"),
    ] {
        let colors = nxp::read_colors(&mut t, storage).context("lecture des couleurs")?;
        let list: Vec<String> = STORED
            .iter()
            .zip(&colors)
            .map(|(z, c)| format!("{z} {c}"))
            .collect();
        println!("Souris (couleurs {label}) : {}", list.join(" · "));
    }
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

    const RED: Lighting = Lighting::fixed(Color::new(255, 0, 0));

    #[test]
    fn parses_and_edits() {
        let a = parse(&["set", "all", "#ff0000", "--loadout", "cs2"]).unwrap();
        assert_eq!(a.loadout.unwrap().as_str(), "cs2");
        let mut rgb = RgbSettings::default();
        edit(&mut rgb, &a.command.unwrap(), None);
        assert_eq!(rgb.zones.len(), 4);
        assert!(!rgb.zones.contains_key(&Zone::Dpi));
        let off = parse(&["set", "dpi", "off"]).unwrap().command.unwrap();
        edit(&mut rgb, &off, None);
        assert_eq!(rgb.zones[&Zone::Dpi], Lighting::Off);
        edit(
            &mut rgb,
            &parse(&["unset", "logo"]).unwrap().command.unwrap(),
            None,
        );
        assert!(!rgb.zones.contains_key(&Zone::Logo));
        // Import : les zones de la souris remplacent celles du Loadout, `dpi` reste.
        let mouse = RgbSettings::fixed([(Zone::Logo, Color::new(0, 0, 255))]);
        edit(&mut rgb, &Command::Import, Some(&mouse));
        assert_eq!(rgb.zones[&Zone::Logo], mouse.zones[&Zone::Logo]);
        assert_eq!(rgb.zones[&Zone::Dpi], Lighting::Off);
        // Intensité : zones en couleur fixe seulement, gardée par une nouvelle couleur.
        let half = Brightness::new(50).unwrap();
        let dim = parse(&["brightness", "all", "50%"])
            .unwrap()
            .command
            .unwrap();
        edit(&mut rgb, &dim, None);
        assert_eq!(
            rgb.zones[&Zone::Logo],
            Lighting::fixed(Color::new(0, 0, 255))
                .with_brightness(half)
                .unwrap()
        );
        assert_eq!(rgb.zones[&Zone::Dpi], Lighting::Off);
        let green = parse(&["set", "logo", "#00ff00"]).unwrap().command.unwrap();
        edit(&mut rgb, &green, None);
        assert_eq!(rgb.zones[&Zone::Logo].color(), Color::new(0, 128, 0));
        assert!(parse(&["brightness", "logo", "101"]).is_err());
        assert!(parse(&["reset"]).is_err());
        assert_eq!(parse(&["save"]).unwrap().command, Some(Command::Save));
        assert!(parse(&[]).unwrap().command.is_none());
        assert!(parse(&["set", "top", "#ff0000"]).is_err());
        assert!(parse(&["set", "logo", "red"]).is_err());
        assert!(parse(&["set", "logo"]).is_err());
    }

    #[test]
    fn describes_settings() {
        assert_eq!(describe(None), ["Éclairage : couleurs de la souris"]);
        let rgb = RgbSettings {
            zones: [(Zone::Logo, RED)].into_iter().collect(),
        };
        assert_eq!(
            describe(Some(&rgb)),
            ["Éclairage : front off · wheel off · dpi palier · side off · logo #ff0000"]
        );
    }
}

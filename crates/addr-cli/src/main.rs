//! Interface en ligne de commande ADDR.

mod bus;
mod daemon;
mod layout;
mod loadout;
mod probe;

use clap::{Parser, Subcommand};

/// ADDR — configurateur de la Corsair Scimitar RGB Elite.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Détecte la souris et affiche ses informations (lecture seule).
    Probe(probe::Args),
    /// Gère les Loadouts (un par jeu) : list, new, show, rename, use, export, import, rm.
    #[command(subcommand)]
    Loadout(loadout::Command),
    /// Layout clavier : show (défaut), set, keys, label, type, watch.
    Layout {
        #[command(subcommand)]
        command: Option<layout::Command>,
    },
    /// Démon addrd : status, reload.
    #[command(subcommand)]
    Daemon(daemon::Command),
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Probe(args) => probe::run(&args),
        Command::Loadout(cmd) => loadout::run(cmd),
        Command::Layout { command } => layout::run(command),
        Command::Daemon(cmd) => daemon::run(cmd),
    }
}

//! Interface en ligne de commande ADDR.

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
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Probe(args) => probe::run(&args),
    }
}

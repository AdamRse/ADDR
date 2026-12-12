//! `addr polling …` : polling rate global de la souris (`config.toml`).
//!
//! Le changer fait se reconnecter la souris (~1 s). Avec le démon, c'est lui qui l'impose à
//! chaque branchement ; sans démon, la commande l'écrit directement.

use addr_core::{PollingRate, Store};
use addr_device::{bragi, nxp};
use anyhow::Context;

use crate::mouse::Mouse;

/// Sous-commandes de `addr polling`.
#[derive(clap::Subcommand, Debug, PartialEq, Eq)]
pub enum Command {
    /// Réglage enregistré et fréquence actuelle de la souris (par défaut).
    Show,
    /// Impose une fréquence : 125, 250, 500 ou 1000 (Hz).
    Set {
        /// Fréquence en Hz.
        rate: PollingRate,
    },
    /// Ne plus imposer de fréquence (la souris garde celle qu'elle a).
    Unset,
}

/// Exécute `addr polling …`.
pub fn run(cmd: Option<Command>) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    match cmd.unwrap_or(Command::Show) {
        Command::Show => {
            match store.read_config()?.polling_rate {
                Some(r) => println!("Réglage : {r}"),
                None => println!("Réglage : aucun (fréquence de la souris)"),
            }
            match mouse_rate()? {
                Some((_, Some(r))) => println!("Souris  : {r}"),
                Some((ms, None)) => println!("Souris  : intervalle inconnu ({ms} ms)"),
                None => println!("Souris  : absente"),
            }
        }
        Command::Set { rate } => {
            store.set_polling_rate(Some(rate))?;
            println!("Polling rate : {rate}");
            if crate::bus::notify_reload() {
                return Ok(());
            }
            // Sans démon : écriture directe si la souris n'est pas déjà à cette fréquence.
            match mouse_rate()? {
                Some((_, Some(current))) if current == rate => {}
                Some(_) => match crate::mouse::open()? {
                    Some((_, Mouse::Nxp(mut t))) => {
                        nxp::set_poll_interval(&mut t, rate.interval_ms())?;
                        println!("La souris se reconnecte (environ 1 s).");
                    }
                    Some((_, Mouse::Bragi(mut t))) => {
                        bragi::set_poll_interval(&mut t, rate.interval_ms())?;
                    }
                    None => {}
                },
                None => println!("Souris absente : appliqué à son prochain branchement par addrd."),
            }
        }
        Command::Unset => {
            store.set_polling_rate(None)?;
            println!("Polling rate : plus imposé (la souris garde sa fréquence actuelle).");
        }
    }
    Ok(())
}

/// Intervalle lu dans la souris (ms) et fréquence correspondante, ou `None` si absente.
fn mouse_rate() -> anyhow::Result<Option<(u8, Option<PollingRate>)>> {
    let ms = match crate::mouse::open()? {
        None => return Ok(None),
        Some((_, Mouse::Nxp(mut t))) => {
            nxp::read_firmware(&mut t)
                .context("lecture du polling rate")?
                .poll_interval_ms
        }
        Some((_, Mouse::Bragi(mut t))) => {
            bragi::read_info(&mut t)
                .context("lecture du polling rate")?
                .poll_interval_ms
        }
    };
    Ok(Some((ms, PollingRate::from_interval_ms(ms))))
}

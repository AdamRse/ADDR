//! `addr daemon …` : état du démon `addrd` et rechargement.

use std::fs;
use std::time::Duration;

use anyhow::{Context, bail};

use crate::bus;

/// Fréquence des compteurs de temps CPU de `/proc` (`USER_HZ`, fixe sous Linux).
const USER_HZ: f64 = 100.0;

/// Sous-commandes de `addr daemon`.
#[derive(clap::Subcommand)]
pub enum Command {
    /// État du démon : Loadout actif, souris, mémoire, CPU.
    Status {
        /// Mesure l'usage CPU pendant N secondes (ne rien toucher pendant la mesure).
        #[arg(long, value_name = "SECONDES")]
        sample: Option<u64>,
    },
    /// Demande au démon de relire les fichiers et de réappliquer le Loadout actif.
    Reload,
}

/// Exécute `addr daemon …`.
pub fn run(cmd: Command) -> anyhow::Result<()> {
    bus::runtime()?.block_on(async {
        let Some((conn, proxy)) = bus::daemon().await else {
            bail!("addrd ne tourne pas (lancement : systemctl --user start addrd)");
        };
        match cmd {
            Command::Reload => {
                proxy
                    .reload()
                    .await
                    .map_err(|e| anyhow::anyhow!(bus::message(&e)))?;
                println!(
                    "Rechargé. Loadout actif : {}",
                    proxy.active_loadout().await?
                );
            }
            Command::Status { sample } => {
                let pid = addr_ipc::daemon_pid(&conn).await?;
                println!("addrd {} (PID {pid})", proxy.version().await?);
                println!("Loadout actif : {}", proxy.active_loadout().await?);
                let mouse = if proxy.mouse_connected().await? {
                    "branchée"
                } else {
                    "absente"
                };
                println!("Souris        : {mouse}");
                let backend = proxy.window_backend().await?;
                if backend.is_empty() {
                    println!("Fenêtres      : détection indisponible");
                } else {
                    let (class, _) = proxy.active_window().await?;
                    let class = if class.is_empty() { "(bureau)" } else { &class };
                    println!("Fenêtres      : {backend}, fenêtre active {class}");
                }
                let stats = Stats::read(pid)?;
                println!("Mémoire (RSS) : {:.1} Mo", stats.rss_kib as f64 / 1024.0);
                println!("Threads       : {}", stats.threads);
                println!(
                    "Temps CPU     : {:.2} s depuis le démarrage",
                    stats.cpu_ticks as f64 / USER_HZ
                );
                if let Some(secs) = sample {
                    let secs = secs.max(1);
                    println!("Mesure du CPU pendant {secs} s…");
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                    let after = Stats::read(pid)?;
                    let ticks = after.cpu_ticks.saturating_sub(stats.cpu_ticks);
                    let percent = ticks as f64 / USER_HZ / secs as f64 * 100.0;
                    println!("CPU au repos  : {percent:.2} % ({ticks} tick(s) de 10 ms)");
                }
            }
        }
        Ok(())
    })
}

/// Mesures d'un processus lues dans `/proc`.
#[derive(Debug, PartialEq, Eq)]
struct Stats {
    rss_kib: u64,
    threads: u64,
    /// Temps CPU utilisateur + système, en ticks de 1/100 s.
    cpu_ticks: u64,
}

impl Stats {
    fn read(pid: u32) -> anyhow::Result<Self> {
        let status = fs::read_to_string(format!("/proc/{pid}/status"))
            .with_context(|| format!("lecture de /proc/{pid}/status"))?;
        let stat = fs::read_to_string(format!("/proc/{pid}/stat"))
            .with_context(|| format!("lecture de /proc/{pid}/stat"))?;
        Self::parse(&status, &stat).context("format de /proc inattendu")
    }

    fn parse(status: &str, stat: &str) -> Option<Self> {
        let field = |name: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|v| v.split_whitespace().next())
                .and_then(|v| v.parse().ok())
        };
        // Le nom du processus est entre parenthèses et peut contenir des espaces :
        // on découpe après la dernière `)`. Champs suivants : état (3), …, utime (14), stime (15).
        let after = stat.rsplit_once(')')?.1;
        let fields: Vec<&str> = after.split_whitespace().collect();
        let utime: u64 = fields.get(11)?.parse().ok()?;
        let stime: u64 = fields.get(12)?.parse().ok()?;
        Some(Self {
            rss_kib: field("VmRSS:")?,
            threads: field("Threads:")?,
            cpu_ticks: utime + stime,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_files() {
        let status = "Name:\taddrd\nVmRSS:\t    3172 kB\nThreads:\t1\n";
        let stat = "4242 (add rd) S 1 4242 4242 0 -1 4194560 300 0 0 0 7 5 0 0 20 0 1 0";
        assert_eq!(
            Stats::parse(status, stat),
            Some(Stats {
                rss_kib: 3172,
                threads: 1,
                cpu_ticks: 12
            })
        );
        assert_eq!(Stats::parse("", stat), None);
        assert_eq!(Stats::parse(status, "garbage"), None);
    }
}

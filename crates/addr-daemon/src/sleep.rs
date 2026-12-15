//! Sortie de veille : signal `PrepareForSleep(false)` de systemd-logind (bus système).
//!
//! À la reprise, le noyau réinitialise la souris (reset USB) sans la débrancher : elle perd
//! son état actif (mode logiciel, DPI, couleurs) mais garde ses nœuds, donc udev ne signale
//! aucun rebranchement. Ce signal permet de réappliquer le Loadout.

use std::pin::Pin;

use zbus::export::futures_core::Stream;

#[zbus::proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
trait Login1 {
    /// `true` juste avant la mise en veille, `false` à la reprise.
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
}

/// Abonnement aux mises en veille ; inerte si logind est injoignable.
pub struct SleepWatcher {
    signals: Option<PrepareForSleepStream>,
}

impl SleepWatcher {
    /// S'abonne au signal de logind. Sans bus système ni logind : avertit et reste inerte.
    pub async fn new() -> Self {
        let signals = async {
            let conn = zbus::Connection::system().await?;
            Login1Proxy::new(&conn)
                .await?
                .receive_prepare_for_sleep()
                .await
        }
        .await
        .inspect_err(|e| log::warn!("logind injoignable, sortie de veille non suivie : {e}"))
        .ok();
        Self { signals }
    }

    /// Attend la prochaine sortie de veille (ne rend jamais la main si l'abonnement est perdu).
    pub async fn resumed(&mut self) {
        loop {
            let Some(signals) = self.signals.as_mut() else {
                return std::future::pending().await;
            };
            match std::future::poll_fn(|cx| Pin::new(&mut *signals).poll_next(cx)).await {
                Some(s) if s.args().is_ok_and(|a| !a.start) => return,
                Some(_) => {}
                None => self.signals = None,
            }
        }
    }
}

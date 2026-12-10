//! Lecture asynchrone des rapports Corsair (boutons en mode logiciel) sur l'interface 0.
//!
//! Coût : ce nœud reçoit aussi chaque rapport de mouvement (jusqu'à 1000/s quand la souris
//! bouge). Le démon se réveille donc en usage, mais reste à 0 % au repos (aucun rapport).
//! Ce lecteur n'existe que si le Loadout remappe DPI± ou le clic molette (D38).

use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use addr_device::nxp::{self, PACKET_LEN};
use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

/// Rapports d'entrée de l'interface 0, filtrés sur les boutons Corsair.
pub struct CorsairReports {
    fd: AsyncFd<File>,
}

impl CorsairReports {
    /// Ouvre le nœud hidraw (lecture seule, non bloquant). Doit être appelé dans tokio.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)?;
        // Dérogation à `unsafe_code = "deny"` (D14, D32) : tokio exige que le descripteur
        // reste ouvert et identique tant que l'`AsyncFd` vit. C'est le cas : le `File` est
        // possédé par l'`AsyncFd` et n'est jamais remplacé.
        #[allow(unsafe_code)]
        // SAFETY: voir ci-dessus.
        let fd = unsafe { AsyncFd::register_with_interest(file, Interest::READABLE) }
            .map_err(io::Error::from)?;
        Ok(Self { fd })
    }

    /// Attend le prochain rapport de boutons Corsair et renvoie les boutons enfoncés
    /// (bit n = `nxp::button_bit` n). Les autres rapports sont lus et ignorés.
    pub async fn next(&mut self) -> io::Result<u32> {
        let mut buf = [0u8; PACKET_LEN];
        loop {
            let mut guard = self.fd.readable_mut().await?;
            match guard.try_io(|f| f.get_mut().read(&mut buf)) {
                Ok(Ok(0)) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(Ok(n)) => {
                    if let Some(bits) = buf.get(..n).and_then(nxp::corsair_buttons) {
                        return Ok(bits);
                    }
                }
                Ok(Err(e)) => return Err(e),
                // Plus rien à lire : on se rendort.
                Err(_would_block) => {}
            }
        }
    }
}

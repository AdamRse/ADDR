//! Canal de commande gardé ouvert tant que la souris est attachée.
//!
//! Ouvrir le nœud hidraw de commande coûte ~50 ms (mesuré sur la 1b8b) : le rouvrir à chaque
//! opération rendait un `Reload` lent (~170 ms), et les curseurs de l'interface saccadés.
//! Le canal est ouvert au premier usage, vidé avant chaque réutilisation, rouvert s'il est
//! devenu inutilisable, et fermé au détachement.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use addr_device::hid::{BragiHidraw, HidrawTransport};
use addr_device::nxp::{Error, Packet};
use addr_device::{bragi, nxp};

/// Canal réutilisable : sait se vider des paquets reçus entre deux usages.
pub trait Channel: Send {
    /// Jette les paquets en attente ; une erreur signale un canal à rouvrir.
    fn drain(&mut self) -> Result<(), Error>;
}

impl Channel for HidrawTransport {
    fn drain(&mut self) -> Result<(), Error> {
        HidrawTransport::drain(self)
    }
}

impl Channel for BragiHidraw {
    fn drain(&mut self) -> Result<(), Error> {
        BragiHidraw::drain(self)
    }
}

/// Emplacement du canal ouvert, partagé par les baux en cours.
type Slot<T> = Arc<Mutex<Option<T>>>;

/// Canal de commande d'une souris attachée, ouvert à la demande et conservé.
pub struct Link<T> {
    slot: Slot<T>,
}

impl<T> Default for Link<T> {
    fn default() -> Self {
        Self {
            slot: Arc::new(Mutex::new(None)),
        }
    }
}

impl<T: Channel> Link<T> {
    /// Donne accès au canal : celui déjà ouvert (vidé), sinon un nouveau ouvert par `open`.
    pub fn lease(&self, open: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<Lease<T>> {
        let mut slot = lock(&self.slot);
        if slot.as_mut().is_some_and(|t| t.drain().is_err()) {
            *slot = None;
        }
        if slot.is_none() {
            *slot = Some(open()?);
        }
        Ok(Lease {
            slot: Arc::clone(&self.slot),
        })
    }

    /// Ferme le canal (détachement) ; le prochain bail le rouvrira.
    pub fn close(&self) {
        *lock(&self.slot) = None;
    }
}

/// Un verrou empoisonné (panique pendant une I/O) garde un canal utilisable.
fn lock<T>(slot: &Slot<T>) -> MutexGuard<'_, Option<T>> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Accès au canal ouvert, utilisable comme un transport ordinaire.
pub struct Lease<T> {
    slot: Slot<T>,
}

impl<T> Lease<T> {
    fn with<R>(&self, f: impl FnOnce(&mut T) -> Result<R, Error>) -> Result<R, Error> {
        match lock(&self.slot).as_mut() {
            Some(t) => f(t),
            None => Err(Error::Io("canal de commande fermé".into())),
        }
    }
}

impl<T: nxp::Transport> nxp::Transport for Lease<T> {
    fn send(&mut self, packet: &Packet) -> Result<(), Error> {
        self.with(|t| t.send(packet))
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<Packet>, Error> {
        self.with(|t| t.recv(timeout))
    }
}

impl<T: bragi::Transport> bragi::Transport for Lease<T> {
    fn send(&mut self, packet: &bragi::Packet) -> Result<(), Error> {
        self.with(|t| t.send(packet))
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<bragi::Packet>, Error> {
        self.with(|t| t.recv(timeout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nxp::Transport;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static OPENED: AtomicUsize = AtomicUsize::new(0);

    /// Faux canal : compte les vidages, peut être « débranché ».
    struct Fake {
        drained: usize,
        broken: bool,
        sent: usize,
    }

    impl Channel for Fake {
        fn drain(&mut self) -> Result<(), Error> {
            self.drained += 1;
            if self.broken {
                return Err(Error::Io("débranché".into()));
            }
            Ok(())
        }
    }

    impl nxp::Transport for Fake {
        fn send(&mut self, _: &Packet) -> Result<(), Error> {
            self.sent += 1;
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, Error> {
            Ok(None)
        }
    }

    fn open() -> anyhow::Result<Fake> {
        OPENED.fetch_add(1, Ordering::SeqCst);
        Ok(Fake {
            drained: 0,
            broken: false,
            sent: 0,
        })
    }

    fn state(link: &Link<Fake>) -> Option<(usize, usize)> {
        lock(&link.slot).as_ref().map(|f| (f.drained, f.sent))
    }

    #[test]
    fn channel_is_opened_once_kept_drained_and_closed() {
        let start = OPENED.load(Ordering::SeqCst);
        let link = Link::default();
        let mut a = link.lease(open).unwrap();
        a.send(&[0; nxp::PACKET_LEN]).unwrap();
        let mut b = link.lease(open).unwrap();
        b.send(&[0; nxp::PACKET_LEN]).unwrap();
        assert_eq!(OPENED.load(Ordering::SeqCst) - start, 1);
        // Vidé à chaque réutilisation, pas à l'ouverture (le transport le fait lui-même).
        assert_eq!(state(&link), Some((1, 2)));

        lock(&link.slot).as_mut().unwrap().broken = true;
        let _c = link.lease(open).unwrap();
        assert_eq!(OPENED.load(Ordering::SeqCst) - start, 2);
        assert_eq!(state(&link), Some((0, 0)));

        link.close();
        assert!(state(&link).is_none());
        assert!(a.send(&[0; nxp::PACKET_LEN]).is_err());
    }
}

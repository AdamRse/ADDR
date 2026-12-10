//! Capture exclusive (grab) d'un nœud evdev : ses événements n'arrivent plus qu'à ADDR.
//!
//! Utilisé uniquement sur le nœud « Keyboard » des boutons latéraux (D15), jamais sur le
//! pointeur. Le grab est relâché à la destruction de [`GrabbedKeys`], et le noyau le relâche
//! de lui-même si le processus meurt (fermeture du descripteur) : la souris reste utilisable.

use std::io;
use std::path::Path;

use evdev::EventType;
use evdev::raw_stream::{EventStream, RawDevice};

/// Appui ou relâchement d'une touche sur le nœud capturé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    /// Code evdev (`KEY_1` = 2).
    pub code: u16,
    /// `true` = appui, `false` = relâchement.
    pub pressed: bool,
}

/// Nœud evdev capturé, lu de façon asynchrone (réveil uniquement sur événement).
pub struct GrabbedKeys {
    stream: EventStream,
}

impl GrabbedKeys {
    /// Ouvre et capture le nœud. Doit être appelé dans un runtime tokio.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut device = RawDevice::open(path)?;
        device.grab()?;
        Ok(Self {
            stream: device.into_event_stream()?,
        })
    }

    /// Attend le prochain appui ou relâchement. Les répétitions automatiques (valeur 2) et
    /// les autres événements (`SYN`, `MSC_SCAN`) sont ignorés.
    pub async fn next(&mut self) -> io::Result<KeyEvent> {
        loop {
            let ev = self.stream.next_event().await?;
            if ev.event_type() == EventType::KEY && ev.value() != 2 {
                return Ok(KeyEvent {
                    code: ev.code(),
                    pressed: ev.value() == 1,
                });
            }
        }
    }
}

impl Drop for GrabbedKeys {
    fn drop(&mut self) {
        // La fermeture du descripteur relâche aussi le grab : ceci rend l'intention explicite.
        let _ = self.stream.device_mut().ungrab();
    }
}

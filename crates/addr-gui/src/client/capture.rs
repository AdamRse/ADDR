//! Capture de fenêtre : la prochaine fenêtre active devient une règle du Loadout.

use addr_core::WindowRule;

use super::{Client, Notice, Session, Update};
use crate::edit::Edit;

/// Classe de fenêtre de l'interface elle-même (Wayland `app_id`), ignorée par la capture.
const SELF_CLASS: &str = crate::APP_ID;

/// Capture de fenêtre en cours.
pub(super) struct Capture {
    /// Loadout qui recevra la règle.
    loadout: String,
    /// Fenêtre active au moment de la demande (ignorée).
    initial: String,
}

impl<F: Fn(Update)> Client<F> {
    pub(super) fn start_capture(&self, s: &mut Session, loadout: String) {
        s.capture = Some(Capture {
            loadout,
            initial: s.snap.window_class.clone(),
        });
        (self.notify)(Update::Capturing(true));
    }

    pub(super) fn cancel_capture(&self, s: &mut Session) {
        if s.capture.take().is_some() {
            (self.notify)(Update::Capturing(false));
        }
    }

    /// Après un nouvel état : une fenêtre bonne à capturer est devenue active.
    pub(super) async fn capture_settled(&self, s: &mut Session) {
        let Some(c) = &s.capture else { return };
        if !is_capturable(&s.snap.window_class, &c.initial) {
            return;
        }
        let loadout = c.loadout.clone();
        s.capture = None;
        (self.notify)(Update::Capturing(false));
        let class = s.snap.window_class.clone();
        let rule = WindowRule::exact(class.clone());
        if self
            .edit(
                Edit::AddRule { id: loadout, rule },
                s.bus.as_ref(),
                s.snap.daemon_running,
            )
            .await
        {
            (self.notify)(Update::Notice(Notice::Captured(class)));
        }
        s.snap = self.publish(s.bus.as_ref()).await;
    }
}

/// Fenêtre bonne à capturer : une vraie fenêtre, autre qu'ADDR et que celle du départ.
fn is_capturable(class: &str, initial: &str) -> bool {
    !class.is_empty() && class != initial && !class.eq_ignore_ascii_case(SELF_CLASS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_skips_addr_and_the_starting_window() {
        assert!(is_capturable("cs2", "io.github.adamrse.Addr"));
        assert!(!is_capturable("io.github.adamrse.Addr", "org.kde.konsole"));
        assert!(!is_capturable("", "io.github.adamrse.Addr"));
        assert!(!is_capturable("org.kde.konsole", "org.kde.konsole"));
    }
}

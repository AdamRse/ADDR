//! Automate « souris branchée / débranchée » (logique pure).
//!
//! Chaque événement udev déclenche une relecture de sysfs. Le résultat (souris prête ou non,
//! avec une clé qui l'identifie) est comparé à l'état précédent : seules les **transitions**
//! comptent. Les rafales d'événements d'un même branchement (2 hidraw + 5 evdev) produisent
//! donc une seule connexion.

/// Ce qui a changé depuis la relecture précédente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transition {
    /// Rien de nouveau.
    None,
    /// La souris est prête (branchement ou démarrage du démon).
    Connected,
    /// La souris est partie (ou n'est plus complète).
    Disconnected,
    /// Une autre souris (ou la même rebranchée) a remplacé la précédente sans qu'on ait vu le
    /// débranchement : il faut libérer l'ancienne puis appliquer à la nouvelle.
    Replaced,
}

/// État courant : clé de la souris prête, s'il y en a une.
#[derive(Debug, Default)]
pub struct Presence {
    current: Option<String>,
}

impl Presence {
    /// Prend en compte une relecture : `ready` = clé de la souris prête, `None` si absente.
    pub fn update(&mut self, ready: Option<&str>) -> Transition {
        let transition = match (self.current.as_deref(), ready) {
            (None, None) => Transition::None,
            (None, Some(_)) => Transition::Connected,
            (Some(_), None) => Transition::Disconnected,
            (Some(old), Some(new)) if old == new => Transition::None,
            (Some(_), Some(_)) => Transition::Replaced,
        };
        self.current = ready.map(str::to_owned);
        transition
    }

    /// Vrai si une souris est prête.
    pub fn connected(&self) -> bool {
        self.current.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_of_events_connects_once() {
        let mut p = Presence::default();
        // Premiers événements : la souris n'est pas encore complète.
        assert_eq!(p.update(None), Transition::None);
        assert_eq!(p.update(Some("001:004")), Transition::Connected);
        assert_eq!(p.update(Some("001:004")), Transition::None);
        assert!(p.connected());
    }

    #[test]
    fn unplug_then_replug() {
        let mut p = Presence::default();
        p.update(Some("001:004"));
        assert_eq!(p.update(None), Transition::Disconnected);
        assert_eq!(p.update(None), Transition::None);
        assert!(!p.connected());
        // Rebranchement : nouveau numéro de périphérique USB.
        assert_eq!(p.update(Some("001:005")), Transition::Connected);
    }

    #[test]
    fn missed_unplug_is_a_replacement() {
        let mut p = Presence::default();
        p.update(Some("001:004"));
        assert_eq!(p.update(Some("001:007")), Transition::Replaced);
        assert!(p.connected());
    }
}

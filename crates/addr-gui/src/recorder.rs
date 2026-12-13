//! Enregistreur de séquence : horodate les touches, clics et crans de molette reçus par la
//! fenêtre, puis les convertit en pas de séquence.
//!
//! Délais réels : chaque pas attend le temps mesuré jusqu'à l'événement suivant (à la
//! milliseconde). Délais fixes : même délai partout, et un appui suivi aussitôt du
//! relâchement de la même entrée devient un seul pas « Taper ».

use std::time::Instant;

use addr_core::{StepInput, StepKind};

use crate::editor::StepDraft;

/// Événement enregistré.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Event {
    at: Instant,
    kind: StepKind,
    input: StepInput,
}

/// Enregistrement en cours.
#[derive(Debug)]
pub struct Recorder {
    events: Vec<Event>,
    /// Entrées enfoncées pendant l'enregistrement.
    held: Vec<StepInput>,
}

impl Recorder {
    /// Enregistrement vide.
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            held: Vec::new(),
        }
    }

    /// Nombre d'événements enregistrés.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Appui ; la répétition automatique d'une touche déjà enfoncée est ignorée.
    pub fn press(&mut self, input: StepInput, at: Instant) {
        if !self.held.contains(&input) {
            self.held.push(input);
            self.push(StepKind::Press, input, at);
        }
    }

    /// Relâchement ; ignoré si l'appui précède l'enregistrement.
    pub fn release(&mut self, input: StepInput, at: Instant) {
        if let Some(i) = self.held.iter().position(|h| *h == input) {
            self.held.remove(i);
            self.push(StepKind::Release, input, at);
        }
    }

    /// Entrée tapée d'un coup (cran de molette).
    pub fn tap(&mut self, input: StepInput, at: Instant) {
        self.push(StepKind::Tap, input, at);
    }

    fn push(&mut self, kind: StepKind, input: StepInput, at: Instant) {
        self.events.push(Event { at, kind, input });
    }

    /// Termine l'enregistrement à `at` : relâche ce qui reste enfoncé, puis renvoie les pas.
    /// `fixed` : délai fixe (ms) ; `None` = délais réels, le dernier pas sans délai.
    pub fn finish(mut self, fixed: Option<u32>, at: Instant) -> Vec<StepDraft> {
        for input in std::mem::take(&mut self.held) {
            self.push(StepKind::Release, input, at);
        }
        let mut events = self.events;
        if fixed.is_some() {
            events = merge_taps(events);
        }
        let mut steps = Vec::with_capacity(events.len());
        for (i, e) in events.iter().enumerate() {
            let delay = match (fixed, events.get(i + 1)) {
                (Some(ms), _) => ms,
                (None, Some(next)) => {
                    let ms = next.at.saturating_duration_since(e.at).as_millis();
                    u32::try_from(ms).unwrap_or(u32::MAX)
                }
                (None, None) => 0,
            };
            steps.push(StepDraft {
                kind: e.kind,
                input: Some(e.input),
                delay: delay.to_string(),
            });
        }
        steps
    }
}

/// Fusionne « appuyer X » suivi immédiatement de « relâcher X » en « taper X ».
fn merge_taps(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::with_capacity(events.len());
    for e in events {
        match out.last_mut() {
            Some(last)
                if e.kind == StepKind::Release
                    && last.kind == StepKind::Press
                    && last.input == e.input =>
            {
                last.kind = StepKind::Tap;
            }
            _ => out.push(e),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use addr_core::{KeyCode, MouseButton};

    use super::*;

    fn key(name: &str) -> StepInput {
        StepInput::Key(name.parse::<KeyCode>().unwrap())
    }

    fn summary(steps: &[StepDraft]) -> Vec<(StepKind, StepInput, &str)> {
        steps
            .iter()
            .map(|s| (s.kind, s.input.unwrap(), s.delay.as_str()))
            .collect()
    }

    #[test]
    fn real_delays_are_measured_to_the_millisecond() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut r = Recorder::new();
        r.press(key("KEY_A"), ms(0));
        r.press(key("KEY_A"), ms(30)); // Répétition automatique : ignorée.
        r.release(key("KEY_A"), ms(87));
        r.tap(StepInput::Button(MouseButton::WheelUp), ms(203));
        assert_eq!(r.len(), 3);
        let steps = r.finish(None, ms(900));
        assert_eq!(
            summary(&steps),
            vec![
                (StepKind::Press, key("KEY_A"), "87"),
                (StepKind::Release, key("KEY_A"), "116"),
                (StepKind::Tap, StepInput::Button(MouseButton::WheelUp), "0"),
            ]
        );
    }

    #[test]
    fn held_inputs_are_released_and_stray_releases_ignored() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut r = Recorder::new();
        r.release(key("KEY_ENTER"), ms(0)); // Appuyée avant le début.
        r.press(StepInput::Button(MouseButton::Left), ms(10));
        let steps = r.finish(None, ms(60));
        assert_eq!(
            summary(&steps),
            vec![
                (StepKind::Press, StepInput::Button(MouseButton::Left), "50"),
                (StepKind::Release, StepInput::Button(MouseButton::Left), "0"),
            ]
        );
    }

    #[test]
    fn fixed_delays_merge_immediate_press_release_into_taps() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut r = Recorder::new();
        r.press(key("KEY_LEFTSHIFT"), ms(0));
        r.press(key("KEY_A"), ms(5));
        r.release(key("KEY_A"), ms(40));
        r.release(key("KEY_LEFTSHIFT"), ms(70));
        r.press(key("KEY_B"), ms(400));
        r.release(key("KEY_B"), ms(480));
        let steps = r.finish(Some(20), ms(500));
        assert_eq!(
            summary(&steps),
            vec![
                (StepKind::Press, key("KEY_LEFTSHIFT"), "20"),
                (StepKind::Tap, key("KEY_A"), "20"),
                (StepKind::Release, key("KEY_LEFTSHIFT"), "20"),
                (StepKind::Tap, key("KEY_B"), "20"),
            ]
        );
    }

    #[test]
    fn empty_recording_gives_no_steps() {
        assert!(Recorder::new().finish(None, Instant::now()).is_empty());
    }
}

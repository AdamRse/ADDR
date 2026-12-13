//! Moteur de remap : transforme l'appui et le relâchement d'un bouton en sorties.
//!
//! Le moteur ne fait aucune I/O lui-même : il écrit dans un [`InputSink`] (périphériques
//! virtuels) et envoie au démon les [`Request`] qui ne relèvent pas de l'injection (DPI,
//! changement de Loadout). Chemin chaud : aucune allocation ni log hors erreur, sauf au
//! lancement d'une séquence (une tâche).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use addr_core::{Action, Button, KeyCode, Loadout, LoadoutId, MouseButton};
use addr_core::{SequenceMode, Step, StepInput};
use addr_input::remap::InputSink;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::exec::ExecCommand;

use super::native::{native_action, native_request};
use super::sequence::{self, Rounds, emit};

/// Action que le démon doit exécuter (hors injection d'entrées).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Request {
    /// Palier DPI suivant.
    DpiUp,
    /// Palier DPI précédent.
    DpiDown,
    /// Paliers DPI en boucle.
    DpiCycle,
    /// Premier palier DPI (comportement d'origine du bouton avant).
    DpiFirst,
    /// Début du DPI temporaire (`None` = palier sniper).
    DpiShift(Option<u32>),
    /// Fin du DPI temporaire : retour au palier précédent.
    DpiShiftEnd,
    /// Loadout suivant.
    LoadoutNext,
    /// Loadout précédent.
    LoadoutPrev,
    /// Loadout précis.
    LoadoutSet(LoadoutId),
    /// Lancer une commande (partagée : aucune copie à l'appui).
    Exec(Arc<ExecCommand>),
}

/// Binding préparé à l'application du Loadout (aucune conversion au moment de l'appui).
#[derive(Debug)]
enum Prepared {
    Disabled,
    Key {
        key: KeyCode,
        mods: Vec<KeyCode>,
    },
    Mouse(MouseButton),
    Sequence {
        mode: SequenceMode,
        steps: Arc<[Step]>,
    },
    Request(Request),
}

#[derive(Debug)]
struct Slot {
    prepared: Prepared,
    /// Le bouton est actuellement enfoncé (son appui a été traité).
    down: bool,
    /// Séquence en cours pour ce bouton.
    task: Option<AbortHandle>,
}

/// Moteur de remap d'une souris.
pub struct Engine<S: InputSink + 'static> {
    sink: Arc<Mutex<S>>,
    requests: UnboundedSender<Request>,
    slots: BTreeMap<Button, Slot>,
}

impl<S: InputSink + 'static> Engine<S> {
    /// Moteur sans binding : tous les boutons gardent leur comportement d'origine.
    pub fn new(sink: S, requests: UnboundedSender<Request>) -> Self {
        let mut e = Self {
            sink: Arc::new(Mutex::new(sink)),
            requests,
            slots: BTreeMap::new(),
        };
        e.load(&Loadout::default());
        e
    }

    /// Remplace les bindings. Tout ce qui est en cours (touches enfoncées, séquences) est
    /// d'abord relâché : un bouton tenu pendant le changement ne reste pas coincé.
    pub fn load(&mut self, loadout: &Loadout) {
        self.release_all();
        self.slots = Button::ALL
            .into_iter()
            .filter(|b| b.is_remappable())
            .map(|b| {
                let prepared = match loadout.bindings.get(&b).map(|x| &x.action) {
                    None | Some(Action::Default) => match native_request(b) {
                        Some(r) => Prepared::Request(r),
                        None => prepare(&native_action(b)),
                    },
                    Some(a) => prepare(a),
                };
                let slot = Slot {
                    prepared,
                    down: false,
                    task: None,
                };
                (b, slot)
            })
            .collect();
    }

    /// Traite l'appui (`pressed`) ou le relâchement d'un bouton physique.
    pub fn on_button(&mut self, button: Button, pressed: bool) {
        let Some(slot) = self.slots.get_mut(&button) else {
            return;
        };
        if slot.down == pressed {
            // Appui déjà traité, ou relâchement d'un appui antérieur au chargement.
            return;
        }
        slot.down = pressed;
        if pressed {
            press(slot, &self.sink, &self.requests);
        } else {
            release(slot, &self.sink, &self.requests);
        }
    }

    /// Relâche tout et arrête les séquences (changement de Loadout, détachement).
    pub fn release_all(&mut self) {
        for slot in self.slots.values_mut() {
            if std::mem::take(&mut slot.down) {
                release(slot, &self.sink, &self.requests);
            }
            if let Some(task) = slot.task.take() {
                task.abort();
            }
        }
    }
}

impl<S: InputSink + 'static> Drop for Engine<S> {
    fn drop(&mut self) {
        self.release_all();
    }
}

fn prepare(action: &Action) -> Prepared {
    match action {
        Action::Key { key, modifiers } => Prepared::Key {
            key: *key,
            mods: modifiers.iter().map(|&m| m.key()).collect(),
        },
        Action::MouseButton { button } => Prepared::Mouse(*button),
        Action::Sequence { mode, steps } => Prepared::Sequence {
            mode: *mode,
            steps: steps.as_slice().into(),
        },
        Action::DpiUp => Prepared::Request(Request::DpiUp),
        Action::DpiDown => Prepared::Request(Request::DpiDown),
        Action::DpiCycle => Prepared::Request(Request::DpiCycle),
        Action::DpiShift { dpi } => Prepared::Request(Request::DpiShift(*dpi)),
        Action::LoadoutNext => Prepared::Request(Request::LoadoutNext),
        Action::LoadoutPrev => Prepared::Request(Request::LoadoutPrev),
        Action::LoadoutSet { id } => Prepared::Request(Request::LoadoutSet(id.clone())),
        Action::Exec { program, args } => Prepared::Request(Request::Exec(Arc::new(ExecCommand {
            program: program.clone(),
            args: args.clone(),
        }))),
        // `Disabled`, et toute action future encore inconnue du moteur.
        _ => Prepared::Disabled,
    }
}

fn press<S: InputSink + 'static>(
    slot: &mut Slot,
    sink: &Arc<Mutex<S>>,
    requests: &UnboundedSender<Request>,
) {
    match &slot.prepared {
        Prepared::Disabled => {}
        Prepared::Key { key, mods } => {
            for &m in mods {
                emit(sink, StepInput::Key(m), true);
            }
            emit(sink, StepInput::Key(*key), true);
        }
        Prepared::Mouse(b) => emit(sink, StepInput::Button(*b), true),
        Prepared::Request(r) => {
            // Le démon est arrêté si le canal est fermé : rien à faire.
            let _ = requests.send(r.clone());
        }
        Prepared::Sequence { mode, steps } => {
            let running = slot.task.as_ref().is_some_and(|t| !t.is_finished());
            if let Some(task) = slot.task.take() {
                task.abort();
            }
            let rounds = match mode {
                // Second appui en mode bascule : on vient d'arrêter la boucle.
                SequenceMode::Toggle if running => return,
                SequenceMode::Toggle | SequenceMode::WhileHeld => Rounds::Forever,
                SequenceMode::Times(n) => Rounds::Times(*n),
                _ => Rounds::Times(1),
            };
            let handle = tokio::spawn(sequence::run(sink.clone(), steps.clone(), rounds));
            slot.task = Some(handle.abort_handle());
        }
    }
}

fn release<S: InputSink + 'static>(
    slot: &mut Slot,
    sink: &Arc<Mutex<S>>,
    requests: &UnboundedSender<Request>,
) {
    match &slot.prepared {
        Prepared::Key { key, mods } => {
            emit(sink, StepInput::Key(*key), false);
            for &m in mods.iter().rev() {
                emit(sink, StepInput::Key(m), false);
            }
        }
        Prepared::Mouse(b) => emit(sink, StepInput::Button(*b), false),
        Prepared::Request(Request::DpiShift(_)) => {
            let _ = requests.send(Request::DpiShiftEnd);
        }
        Prepared::Sequence {
            mode: SequenceMode::WhileHeld,
            ..
        } => {
            if let Some(task) = slot.task.take() {
                task.abort();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::{Binding, Modifier, StepKind};
    use std::io;
    use std::time::Duration;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    /// Faux périphérique : note chaque événement (`+KEY_A`, `-KEY_A`, `+back`…).
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<String>>>);

    impl Log {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    impl InputSink for Log {
        fn key(&mut self, key: KeyCode, pressed: bool) -> io::Result<()> {
            let s = if pressed { "+" } else { "-" };
            self.0.lock().unwrap().push(format!("{s}{key}"));
            Ok(())
        }
        fn button(&mut self, b: MouseButton, pressed: bool) -> io::Result<()> {
            let s = if pressed { "+" } else { "-" };
            self.0.lock().unwrap().push(format!("{s}{b:?}"));
            Ok(())
        }
    }

    fn key(n: &str) -> KeyCode {
        n.parse().unwrap()
    }

    fn engine(bindings: &[(Button, Action)]) -> (Engine<Log>, Log, UnboundedReceiver<Request>) {
        let log = Log::default();
        let (tx, rx) = unbounded_channel();
        let mut e = Engine::new(log.clone(), tx);
        let mut l = Loadout::new("t");
        for (b, a) in bindings {
            l.bindings.insert(
                *b,
                Binding {
                    label: String::new(),
                    action: a.clone(),
                },
            );
        }
        e.load(&l);
        (e, log, rx)
    }

    fn seq(mode: SequenceMode, steps: &[(StepKind, &str, u32)]) -> Action {
        Action::Sequence {
            mode,
            steps: steps
                .iter()
                .map(|&(kind, k, delay_ms)| Step {
                    kind,
                    input: StepInput::Key(key(k)),
                    delay_ms,
                })
                .collect(),
        }
    }

    /// Laisse tourner les tâches jusqu'à `ms` millisecondes (horloge simulée).
    async fn advance(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    #[tokio::test]
    async fn unbound_side_buttons_pass_through() {
        let (mut e, log, _rx) = engine(&[]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        e.on_button(Button::Side12, true);
        assert_eq!(log.take(), ["+KEY_1", "-KEY_1", "+KEY_EQUAL"]);
    }

    #[tokio::test]
    async fn key_with_modifiers_presses_in_order_and_releases_in_reverse() {
        let action = Action::Key {
            key: key("KEY_G"),
            modifiers: vec![Modifier::Ctrl, Modifier::Shift],
        };
        let (mut e, log, _rx) = engine(&[(Button::Side1, action)]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, true); // doublon ignoré
        e.on_button(Button::Side1, false);
        assert_eq!(
            log.take(),
            [
                "+KEY_LEFTCTRL",
                "+KEY_LEFTSHIFT",
                "+KEY_G",
                "-KEY_G",
                "-KEY_LEFTSHIFT",
                "-KEY_LEFTCTRL"
            ]
        );
    }

    #[tokio::test]
    async fn disabled_and_mouse_buttons() {
        let back = Action::MouseButton {
            button: MouseButton::Back,
        };
        let (mut e, log, _rx) = engine(&[(Button::Side1, Action::Disabled), (Button::Side2, back)]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        e.on_button(Button::Side2, true);
        e.on_button(Button::Side2, false);
        assert_eq!(log.take(), ["+Back", "-Back"]);
    }

    #[tokio::test]
    async fn requests_go_to_the_daemon() {
        let set = Action::LoadoutSet {
            id: "cs2".parse().unwrap(),
        };
        let exec = Action::Exec {
            program: "obs".into(),
            args: vec!["--startreplaybuffer".into()],
        };
        let (mut e, _log, mut rx) = engine(&[
            (Button::Side1, Action::DpiShift { dpi: Some(400) }),
            (Button::Side2, set),
            (Button::Side3, exec),
        ]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        e.on_button(Button::Side2, true);
        e.on_button(Button::Side2, false);
        // DPI± sans binding : comportement d'origine, rejoué par le démon.
        e.on_button(Button::DpiUp, true);
        assert_eq!(rx.try_recv(), Ok(Request::DpiShift(Some(400))));
        assert_eq!(rx.try_recv(), Ok(Request::DpiShiftEnd));
        assert_eq!(
            rx.try_recv(),
            Ok(Request::LoadoutSet("cs2".parse().unwrap()))
        );
        assert_eq!(rx.try_recv(), Ok(Request::DpiFirst));
        // Une commande par appui, rien au relâchement.
        for _ in 0..2 {
            e.on_button(Button::Side3, true);
            e.on_button(Button::Side3, false);
            let Ok(Request::Exec(c)) = rx.try_recv() else {
                panic!("Exec attendu");
            };
            assert_eq!((c.program.as_str(), c.args.len()), ("obs", 1));
        }
        assert!(rx.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn once_runs_with_delays_to_the_end_even_if_released() {
        let a = seq(
            SequenceMode::Once,
            &[(StepKind::Tap, "KEY_A", 50), (StepKind::Tap, "KEY_B", 0)],
        );
        let (mut e, log, _rx) = engine(&[(Button::Side1, a)]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        advance(10).await;
        assert_eq!(log.take(), ["+KEY_A", "-KEY_A"]);
        advance(100).await;
        assert_eq!(log.take(), ["+KEY_B", "-KEY_B"]);
    }

    #[tokio::test(start_paused = true)]
    async fn times_repeats_n_times() {
        let a = seq(SequenceMode::Times(3), &[(StepKind::Tap, "KEY_A", 0)]);
        let (mut e, log, _rx) = engine(&[(Button::Side1, a)]);
        e.on_button(Button::Side1, true);
        advance(1000).await;
        assert_eq!(log.take().len(), 6);
    }

    #[tokio::test(start_paused = true)]
    async fn while_held_loops_until_release_and_releases_held_keys() {
        let a = seq(
            SequenceMode::WhileHeld,
            &[
                (StepKind::Press, "KEY_A", 30),
                (StepKind::Release, "KEY_A", 20),
            ],
        );
        let (mut e, log, _rx) = engine(&[(Button::Side1, a)]);
        e.on_button(Button::Side1, true);
        advance(110).await; // 2 tours complets (50 ms) + début du 3e
        e.on_button(Button::Side1, false);
        advance(100).await;
        assert_eq!(
            log.take(),
            ["+KEY_A", "-KEY_A", "+KEY_A", "-KEY_A", "+KEY_A", "-KEY_A"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn loops_without_delay_are_throttled() {
        let a = seq(SequenceMode::WhileHeld, &[(StepKind::Tap, "KEY_A", 0)]);
        let (mut e, log, _rx) = engine(&[(Button::Side1, a)]);
        e.on_button(Button::Side1, true);
        advance(95).await;
        e.on_button(Button::Side1, false);
        // Un tour toutes les 10 ms : 10 tours (0, 10, … 90 ms).
        assert_eq!(log.take().len(), 20);
    }

    #[tokio::test(start_paused = true)]
    async fn toggle_starts_and_stops_on_successive_presses() {
        let a = seq(SequenceMode::Toggle, &[(StepKind::Tap, "KEY_A", 40)]);
        let (mut e, log, _rx) = engine(&[(Button::Side1, a)]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        advance(100).await; // tours à 0, 40, 80 ms
        assert_eq!(log.take().len(), 6);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side1, false);
        advance(200).await;
        assert!(log.take().is_empty());
        // Troisième appui : redémarre.
        e.on_button(Button::Side1, true);
        advance(1).await;
        assert_eq!(log.take(), ["+KEY_A", "-KEY_A"]);
    }

    #[tokio::test(start_paused = true)]
    async fn reload_releases_everything_in_progress() {
        let a = seq(
            SequenceMode::Once,
            &[
                (StepKind::Press, "KEY_A", 500),
                (StepKind::Release, "KEY_A", 0),
            ],
        );
        let k = Action::Key {
            key: key("KEY_B"),
            modifiers: vec![],
        };
        let (mut e, log, _rx) = engine(&[(Button::Side1, a), (Button::Side2, k)]);
        e.on_button(Button::Side1, true);
        e.on_button(Button::Side2, true);
        advance(10).await;
        assert_eq!(log.take(), ["+KEY_B", "+KEY_A"]);
        e.load(&Loadout::default());
        advance(10).await;
        let mut released = log.take();
        released.sort();
        assert_eq!(released, ["-KEY_A", "-KEY_B"]);
        // Le relâchement physique qui suit le changement est ignoré.
        e.on_button(Button::Side2, false);
        assert!(log.take().is_empty());
    }
}

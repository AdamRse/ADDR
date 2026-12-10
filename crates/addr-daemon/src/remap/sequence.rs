//! Exécution d'une séquence dans une tâche tokio.
//!
//! La tâche peut être annulée à tout moment (relâchement en mode « maintenu », second appui
//! en mode « bascule », changement de Loadout) : les entrées qu'elle tenait enfoncées sont
//! alors relâchées par [`Held`] à sa destruction. Rien ne reste coincé.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use addr_core::{Step, StepInput, StepKind};
use addr_input::remap::InputSink;
use tokio::time::{Instant, sleep};

/// Durée minimale d'un tour de boucle : une séquence répétée sans délai ne peut pas saturer
/// le processeur ni le système d'entrée (100 tours par seconde au plus).
pub const MIN_ROUND: Duration = Duration::from_millis(10);

/// Nombre de tours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounds {
    /// Exactement N tours (1 = une seule fois, sans durée minimale).
    Times(u32),
    /// Jusqu'à annulation.
    Forever,
}

/// Exécute `steps` selon `rounds`.
pub async fn run<S: InputSink>(sink: Arc<Mutex<S>>, steps: Arc<[Step]>, rounds: Rounds) {
    let mut held = Held::new(sink);
    let mut done = 0u32;
    loop {
        if let Rounds::Times(n) = rounds
            && done >= n
        {
            break;
        }
        let start = Instant::now();
        for step in steps.iter() {
            held.step(step);
            if step.delay_ms > 0 {
                sleep(Duration::from_millis(u64::from(step.delay_ms))).await;
            }
        }
        done = done.saturating_add(1);
        if rounds != Rounds::Times(1) {
            let elapsed = start.elapsed();
            if elapsed < MIN_ROUND {
                sleep(MIN_ROUND - elapsed).await;
            }
        }
    }
}

/// Entrées enfoncées par la séquence, relâchées à la destruction (fin ou annulation).
struct Held<S: InputSink> {
    sink: Arc<Mutex<S>>,
    down: Vec<StepInput>,
}

impl<S: InputSink> Held<S> {
    fn new(sink: Arc<Mutex<S>>) -> Self {
        Self {
            sink,
            down: Vec::new(),
        }
    }

    fn step(&mut self, step: &Step) {
        match step.kind {
            StepKind::Press => {
                emit(&self.sink, step.input, true);
                self.down.push(step.input);
            }
            StepKind::Release => {
                emit(&self.sink, step.input, false);
                self.down.retain(|i| *i != step.input);
            }
            StepKind::Tap => {
                emit(&self.sink, step.input, true);
                emit(&self.sink, step.input, false);
            }
        }
    }
}

impl<S: InputSink> Drop for Held<S> {
    fn drop(&mut self) {
        while let Some(input) = self.down.pop() {
            emit(&self.sink, input, false);
        }
    }
}

/// Émet une entrée ; une erreur d'écriture est journalisée (rare : uinput détruit).
pub fn emit<S: InputSink + ?Sized>(sink: &Mutex<S>, input: StepInput, pressed: bool) {
    let Ok(mut sink) = sink.lock() else {
        return;
    };
    let r = match input {
        StepInput::Key(k) => sink.key(k, pressed),
        StepInput::Button(b) => sink.button(b, pressed),
    };
    if let Err(e) = r {
        log::warn!("émission de {input} : {e}");
    }
}

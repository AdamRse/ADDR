//! Briques du remap logiciel : capture exclusive des boutons ([`GrabbedKeys`]) et
//! périphériques virtuels uinput qui émettent les actions ([`VirtualInput`]).
//!
//! La logique (quel bouton déclenche quoi) vit dans le démon ; elle ne voit que le trait
//! [`InputSink`], ce qui permet de la tester sans matériel.

mod grab;
mod virtual_input;

use std::io;

use addr_core::{KeyCode, MouseButton};

pub use grab::{GrabbedKeys, KeyEvent};
pub use virtual_input::VirtualInput;

/// Destination des événements émis par le remap (périphériques virtuels, ou faux en test).
pub trait InputSink: Send {
    /// Enfonce ou relâche une touche clavier.
    fn key(&mut self, key: KeyCode, pressed: bool) -> io::Result<()>;
    /// Enfonce ou relâche un bouton souris. Pour la molette, l'appui émet un cran et le
    /// relâchement ne fait rien.
    fn button(&mut self, button: MouseButton, pressed: bool) -> io::Result<()>;
}

//! Remap logiciel des boutons : moteur (logique pure) et correspondances avec le matériel.
//!
//! - [`engine`] : bouton appuyé/relâché → touches, clics, séquences ou requêtes au démon.
//! - [`sequence`] : exécution asynchrone des séquences (délais, répétitions, annulation).
//! - [`native`] : comportement d'origine de chaque bouton et codes émis par la souris.

pub mod engine;
pub mod native;
pub mod sequence;

pub use engine::{Engine, Request};

//! Erreurs de validation et limites d'un Loadout.

use crate::button::Button;

/// Limites appliquées par [`crate::Loadout::validate`].
pub struct Limits;

impl Limits {
    /// Longueur max. du nom (caractères).
    pub const NAME_MAX: usize = 64;
    /// Longueur max. d'un label (caractères).
    pub const LABEL_MAX: usize = 64;
    /// Nombre max. de classes de fenêtre.
    pub const WINDOW_CLASSES_MAX: usize = 64;
    /// Longueur max. d'une classe de fenêtre (octets).
    pub const WINDOW_CLASS_MAX: usize = 256;
    /// Nombre max. de pas dans une séquence.
    pub const STEPS_MAX: usize = 256;
    /// Délai max. après un pas (ms).
    pub const DELAY_MAX_MS: u32 = 60_000;
    /// Répétitions max. (`mode = { times = N }`).
    pub const TIMES_MAX: u32 = 1_000;
    /// Nombre max. d'arguments d'une commande (`Exec`).
    pub const ARGS_MAX: usize = 64;
    /// Longueur max. d'une commande, programme et arguments compris (octets).
    pub const COMMAND_MAX: usize = 4096;
    /// DPI minimal.
    pub const DPI_MIN: u32 = 100;
    /// DPI maximal.
    pub const DPI_MAX: u32 = 18_000;
    /// Pas des valeurs DPI.
    pub const DPI_STEP: u32 = 50;
    /// Nombre max. de paliers DPI (hors sniper).
    pub const DPI_STAGES_MAX: usize = 5;
    /// Hauteur de décollage minimale.
    pub const LIFT_MIN: u8 = 1;
    /// Hauteur de décollage maximale.
    pub const LIFT_MAX: u8 = 5;
}

/// Règle non respectée par un Loadout.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ValidationError {
    /// Nom invalide.
    #[error("nom invalide : {reason}")]
    Name {
        /// Raison.
        reason: &'static str,
    },
    /// Clic gauche ou droit remappé (interdit).
    #[error("le bouton {0} ne peut pas être remappé (clic gauche et droit protégés)")]
    ProtectedButton(Button),
    /// Label invalide.
    #[error("label de {button} invalide : {reason}")]
    Label {
        /// Bouton concerné.
        button: Button,
        /// Raison.
        reason: &'static str,
    },
    /// Action invalide.
    #[error("action de {button} invalide : {reason}")]
    Action {
        /// Bouton concerné.
        button: Button,
        /// Raison.
        reason: String,
    },
    /// Classe de fenêtre vide, trop longue ou avec caractère de contrôle.
    #[error("classe de fenêtre invalide : {0:?}")]
    WindowClass(String),
    /// Classe de fenêtre en double.
    #[error("classe de fenêtre en double : {0}")]
    DuplicateWindowClass(String),
    /// Réglages DPI invalides.
    #[error("DPI : {0}")]
    Dpi(String),
    /// Trop de classes de fenêtre.
    #[error("plus de {} classes de fenêtre", Limits::WINDOW_CLASSES_MAX)]
    TooManyWindowClasses,
}

/// Liste d'erreurs de validation (au moins une), affichée une par ligne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationErrors(pub Vec<ValidationError>);

impl std::fmt::Display for ValidationErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Loadout invalide :")?;
        for e in &self.0 {
            write!(f, "\n  - {e}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationErrors {}

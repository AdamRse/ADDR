//! Page DPI : modification de la section `[dpi]` d'un Loadout et lecture de la saisie.
//! Logique pure (testée) ; le lien avec Slint est dans `pages/dpi.rs`, l'écriture dans `edit.rs`.
//!
//! L'interface ne gère qu'un DPI par palier (mêmes valeurs en X et Y) : modifier un palier
//! retire son éventuel DPI vertical distinct.

use addr_core::dpi::dpi_in_range;
use addr_core::validate::Limits;
use addr_core::{Color, DpiSettings, DpiStage};

/// Paliers proposés quand on personnalise les DPI d'un Loadout.
pub const DEFAULT_STAGES: [u32; 5] = [400, 800, 1600, 3200, 6400];

/// Palier par défaut proposé (à partir de 1) : 800 DPI.
pub const DEFAULT_START: u8 = 2;

/// DPI d'un palier ajouté à une liste vide.
const FIRST_STAGE: u32 = 800;

/// Réglages proposés quand on personnalise les DPI d'un Loadout.
pub fn defaults() -> DpiSettings {
    DpiSettings {
        stages: DEFAULT_STAGES.into_iter().map(DpiStage::new).collect(),
        start_stage: Some(DEFAULT_START),
        ..DpiSettings::default()
    }
}

/// Une modification de la section `[dpi]` (index de palier à partir de 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// DPI d'un palier (X et Y).
    Stage {
        /// Palier.
        index: usize,
        /// Nouvelle valeur.
        dpi: u32,
    },
    /// Couleur de l'indicateur pour un palier (`None` : celle de la souris).
    Color {
        /// Palier.
        index: usize,
        /// Nouvelle couleur.
        color: Option<Color>,
    },
    /// Ajoute un palier après le dernier (double du dernier).
    Add,
    /// Retire un palier (le dernier restant est gardé).
    Remove(usize),
    /// Palier par défaut, choisi à l'application du Loadout.
    Start(usize),
    /// DPI du sniper (`None` : celui de la souris).
    Sniper(Option<u32>),
    /// Hauteur de décollage (`None` : celle de la souris).
    Lift(Option<u8>),
    /// Correction d'angle (`None` : celle de la souris).
    Snap(Option<bool>),
}

/// Lit une valeur DPI saisie (100 à 18000 par 50).
fn parse_dpi(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|&d| dpi_in_range(d))
}

/// Modification demandée par la page (`field` : identifiant partagé avec `dpi.slint`).
/// `None` si la saisie est invalide : rien n'est écrit.
pub fn parse(field: &str, index: i32, value: &str) -> Option<Change> {
    let index = usize::try_from(index).ok();
    let value = value.trim();
    let optional = |v: &str| (!v.is_empty()).then(|| v.to_owned());
    Some(match field {
        "stage" => Change::Stage {
            index: index?,
            dpi: parse_dpi(value)?,
        },
        "color" => Change::Color {
            index: index?,
            color: match optional(value) {
                Some(v) => Some(v.parse().ok()?),
                None => None,
            },
        },
        "add" => Change::Add,
        "remove" => Change::Remove(index?),
        "start" => Change::Start(index?),
        "sniper" => Change::Sniper(match optional(value) {
            Some(v) => Some(parse_dpi(&v)?),
            None => None,
        }),
        "lift" => Change::Lift(match optional(value) {
            Some(v) => Some(
                v.parse()
                    .ok()
                    .filter(|l| (Limits::LIFT_MIN..=Limits::LIFT_MAX).contains(l))?,
            ),
            None => None,
        }),
        "snap" => Change::Snap(match value {
            "on" => Some(true),
            "off" => Some(false),
            "" => None,
            _ => return None,
        }),
        _ => return None,
    })
}

/// Palier par défaut effectif (à partir de 0), tel que le démon l'appliquera : celui choisi,
/// sinon le premier si des paliers sont définis.
pub fn start_index(dpi: &DpiSettings) -> Option<usize> {
    match dpi.start_stage {
        Some(s) => usize::from(s).checked_sub(1),
        None => (!dpi.stages.is_empty()).then_some(0),
    }
}

/// Applique une modification. Un index hors limites ne change rien.
pub fn apply(dpi: &mut DpiSettings, change: Change) {
    let len = dpi.stages.len();
    match change {
        Change::Stage { index, dpi: value } => {
            if let Some(s) = dpi.stages.get_mut(index) {
                s.dpi = value;
                s.dpi_y = None;
            }
        }
        Change::Color { index, color } => {
            if let Some(s) = dpi.stages.get_mut(index) {
                s.color = color;
            }
        }
        Change::Add => {
            if len < Limits::DPI_STAGES_MAX {
                let next = dpi
                    .stages
                    .last()
                    .map_or(FIRST_STAGE, |s| (s.dpi.max(s.y()) * 2).min(Limits::DPI_MAX));
                dpi.stages.push(DpiStage::new(next));
            }
        }
        Change::Remove(index) => {
            if len > 1 && index < len {
                dpi.stages.remove(index);
                // Le palier par défaut suit son palier ; s'il est retiré, on prend le précédent.
                if let Some(s) = dpi.start_stage {
                    let s = usize::from(s);
                    let s = if s > index + 1 || (s == index + 1 && s > 1) {
                        s - 1
                    } else {
                        s
                    };
                    dpi.start_stage = u8::try_from(s.min(len - 1)).ok();
                }
            }
        }
        Change::Start(index) => {
            let max = if len == 0 {
                Limits::DPI_STAGES_MAX
            } else {
                len
            };
            if index < max {
                dpi.start_stage = u8::try_from(index + 1).ok();
            }
        }
        Change::Sniper(v) => dpi.sniper = v,
        Change::Lift(v) => dpi.lift = v,
        Change::Snap(v) => dpi.angle_snap = v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(d: &DpiSettings) -> Vec<u32> {
        d.stages.iter().map(|s| s.dpi).collect()
    }

    #[test]
    fn defaults_are_valid() {
        let d = defaults();
        assert!(d.problems().is_empty());
        assert_eq!(start_index(&d), Some(1));
    }

    #[test]
    fn input_is_parsed() {
        assert_eq!(
            parse("stage", 1, " 1250 "),
            Some(Change::Stage {
                index: 1,
                dpi: 1250
            })
        );
        assert_eq!(parse("stage", 1, "1234"), None);
        assert_eq!(parse("stage", 1, "50"), None);
        assert_eq!(parse("stage", -1, "800"), None);
        assert_eq!(
            parse("color", 0, "#ff0000"),
            Some(Change::Color {
                index: 0,
                color: Some(Color::new(255, 0, 0))
            })
        );
        assert_eq!(
            parse("color", 0, ""),
            Some(Change::Color {
                index: 0,
                color: None
            })
        );
        assert_eq!(parse("color", 0, "#ff00"), None);
        assert_eq!(parse("sniper", -1, "400"), Some(Change::Sniper(Some(400))));
        assert_eq!(parse("sniper", -1, ""), Some(Change::Sniper(None)));
        assert_eq!(parse("lift", -1, "3"), Some(Change::Lift(Some(3))));
        assert_eq!(parse("lift", -1, "6"), None);
        assert_eq!(parse("snap", -1, "off"), Some(Change::Snap(Some(false))));
        assert_eq!(parse("snap", -1, ""), Some(Change::Snap(None)));
        assert_eq!(parse("start", 2, ""), Some(Change::Start(2)));
        assert_eq!(parse("unknown", 0, ""), None);
    }

    #[test]
    fn stage_edit_drops_the_vertical_value() {
        let mut d = DpiSettings {
            stages: vec!["800x1600".parse().unwrap()],
            ..DpiSettings::default()
        };
        apply(
            &mut d,
            Change::Stage {
                index: 0,
                dpi: 1000,
            },
        );
        assert_eq!(d.stages[0], DpiStage::new(1000));
        // Index hors limites : rien ne change.
        apply(&mut d, Change::Stage { index: 3, dpi: 400 });
        assert_eq!(values(&d), [1000]);
    }

    #[test]
    fn stages_are_added_up_to_the_limit() {
        let mut d = DpiSettings::default();
        apply(&mut d, Change::Add);
        assert_eq!(values(&d), [800]);
        for _ in 0..10 {
            apply(&mut d, Change::Add);
        }
        assert_eq!(values(&d), [800, 1600, 3200, 6400, 12800]);
        assert!(d.problems().is_empty());
        let mut d = DpiSettings {
            stages: vec![DpiStage::new(12000)],
            ..DpiSettings::default()
        };
        apply(&mut d, Change::Add);
        assert_eq!(values(&d), [12000, 18000]);
    }

    #[test]
    fn default_stage_follows_removals() {
        let mut d = defaults(); // 400 800* 1600 3200 6400
        apply(&mut d, Change::Remove(0));
        assert_eq!(
            (values(&d), d.start_stage),
            (vec![800, 1600, 3200, 6400], Some(1))
        );
        apply(&mut d, Change::Start(2)); // 3200
        apply(&mut d, Change::Remove(3));
        assert_eq!(d.start_stage, Some(3));
        // Palier par défaut retiré : le précédent le remplace.
        apply(&mut d, Change::Remove(2));
        assert_eq!((values(&d), d.start_stage), (vec![800, 1600], Some(2)));
        apply(&mut d, Change::Start(0));
        apply(&mut d, Change::Remove(0));
        assert_eq!((values(&d), d.start_stage), (vec![1600], Some(1)));
        // Le dernier palier reste.
        apply(&mut d, Change::Remove(0));
        assert_eq!(values(&d), [1600]);
        apply(&mut d, Change::Start(4));
        assert_eq!(d.start_stage, Some(1));
        assert!(d.problems().is_empty());
    }

    #[test]
    fn start_index_matches_the_daemon() {
        let mut d = DpiSettings::default();
        assert_eq!(start_index(&d), None);
        apply(&mut d, Change::Add);
        assert_eq!(start_index(&d), Some(0));
        apply(&mut d, Change::Add);
        apply(&mut d, Change::Start(1));
        assert_eq!(start_index(&d), Some(1));
    }
}

//! DPI des souris Bragi (Scimitar RGB Elite 1be3), en mode logiciel uniquement.
//!
//! La souris n'expose que le DPI **courant** (X/Y) : ses paliers enregistrés ne sont pas
//! lisibles. Le démon tient donc lui-même la liste des paliers : ceux du Loadout, sinon
//! [`STANDARD_STAGES`]. Au passage en mode logiciel, la souris garde le DPI de son palier
//! courant ; le premier appui DPI rejoint la liste. Tout est volatile : le retour au mode
//! matériel rend les réglages de la souris.
//!
//! Non pris en charge (aucune commande connue) : lift-off, couleur des paliers dans
//! l'indicateur hors éclairage du Loadout.

use addr_core::{Color, DpiSettings as LoadoutDpi};
use addr_device::bragi::{self, Transport};
use addr_device::nxp::Error;

use crate::dpi::Direction;

/// Paliers utilisés quand le Loadout n'en définit pas.
pub const STANDARD_STAGES: [u16; 5] = [400, 800, 1600, 3200, 6400];

/// Un palier : DPI X, DPI Y, couleur de l'indicateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stage {
    x: u16,
    y: u16,
    color: Option<Color>,
}

/// État DPI d'une souris Bragi en mode logiciel.
#[derive(Debug, Default)]
pub struct BragiDpi {
    stages: Vec<Stage>,
    /// DPI courant `(x, y)` (lu au passage en mode logiciel, puis écrit par ADDR).
    current: (u16, u16),
    /// DPI à rétablir à la fin du DPI temporaire.
    shift_back: Option<(u16, u16)>,
    /// DPI du sniper du Loadout.
    sniper: Option<u32>,
    /// Correction d'angle écrite par ADDR.
    snap: Option<bool>,
    /// Lift-off déjà signalé comme non pris en charge.
    lift_warned: bool,
    /// Réglages déjà appliqués (`Some(None)` : Loadout sans `[dpi]`) : les réappliquer ne
    /// change rien, le palier courant est conservé.
    applied: Option<Option<LoadoutDpi>>,
}

fn to16(v: u32) -> u16 {
    u16::try_from(v).unwrap_or(u16::MAX)
}

/// Paliers voulus : ceux du Loadout, sinon les paliers standard.
fn stages_of(wanted: Option<&LoadoutDpi>) -> Vec<Stage> {
    match wanted {
        Some(w) if !w.stages.is_empty() => w
            .stages
            .iter()
            .map(|s| Stage {
                x: to16(s.dpi),
                y: to16(s.y()),
                color: s.color,
            })
            .collect(),
        _ => STANDARD_STAGES
            .iter()
            .map(|&d| Stage {
                x: d,
                y: d,
                color: None,
            })
            .collect(),
    }
}

/// Palier suivant dans `stages` depuis le DPI `current`. Si `current` est un palier de la
/// liste, on se déplace d'un rang ; sinon on rejoint le palier le plus proche dans le sens
/// demandé.
fn next(stages: &[(u16, u16)], current: (u16, u16), dir: Direction) -> Option<(u16, u16)> {
    let (&first, &last) = (stages.first()?, stages.last()?);
    if dir == Direction::First {
        return Some(first);
    }
    if let Some(i) = stages.iter().position(|&s| s == current) {
        let n = stages.len();
        let j = match dir {
            Direction::Up => (i + 1).min(n - 1),
            Direction::Down => i.saturating_sub(1),
            Direction::Cycle => (i + 1) % n,
            Direction::First => 0,
        };
        return stages.get(j).copied();
    }
    let x = current.0;
    Some(match dir {
        Direction::Down => stages
            .iter()
            .rev()
            .find(|s| s.0 < x)
            .copied()
            .unwrap_or(first),
        Direction::Up => stages.iter().find(|s| s.0 > x).copied().unwrap_or(last),
        _ => stages.iter().find(|s| s.0 > x).copied().unwrap_or(first),
    })
}

impl BragiDpi {
    /// La souris vient de passer en mode logiciel : relève le DPI courant.
    pub fn enter<T: Transport + ?Sized>(&mut self, t: &mut T) -> Result<(), Error> {
        let lift_warned = self.lift_warned;
        *self = Self {
            current: bragi::read_dpi(t)?,
            stages: stages_of(None),
            lift_warned,
            ..Self::default()
        };
        Ok(())
    }

    /// Applique les réglages `[dpi]` du Loadout : paliers, palier de départ, snap, sniper.
    /// Sans paliers ni palier de départ, le DPI courant est conservé.
    pub fn apply_loadout<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        wanted: Option<&LoadoutDpi>,
    ) -> Result<(), Error> {
        let key = wanted.cloned();
        if self.applied.as_ref() == Some(&key) {
            return Ok(());
        }
        // En cas d'échec, l'état est inconnu : tout sera réappliqué la prochaine fois.
        self.applied = None;
        self.stages = stages_of(wanted);
        self.sniper = wanted.and_then(|w| w.sniper);
        let start = wanted.and_then(|w| {
            w.start_stage
                .or_else(|| (!w.stages.is_empty()).then_some(1))
        });
        if let Some(n) = start {
            let i = usize::from(n.max(1) - 1).min(self.stages.len().saturating_sub(1));
            if let Some(s) = self.stages.get(i) {
                let to = (s.x, s.y);
                if self.shift_back.is_some() {
                    self.shift_back = Some(to);
                } else {
                    self.write(t, to)?;
                }
            }
        }
        let snap = wanted.and_then(|w| w.angle_snap);
        if let Some(on) = snap
            && self.snap != Some(on)
        {
            bragi::set_angle_snap(t, on)?;
            self.snap = Some(on);
        }
        if wanted.is_some_and(|w| w.lift.is_some()) && !self.lift_warned {
            log::warn!("lift-off non pris en charge par cette souris : réglage ignoré");
            self.lift_warned = true;
        }
        self.applied = Some(key);
        Ok(())
    }

    /// Change de palier.
    pub fn step<T: Transport + ?Sized>(&mut self, t: &mut T, dir: Direction) -> Result<(), Error> {
        let list: Vec<(u16, u16)> = self.stages.iter().map(|s| (s.x, s.y)).collect();
        // Pendant un DPI temporaire, on change seulement le palier rétabli à la fin.
        let from = self.shift_back.unwrap_or(self.current);
        let Some(to) = next(&list, from, dir) else {
            return Ok(());
        };
        if self.shift_back.is_some() {
            self.shift_back = Some(to);
            return Ok(());
        }
        self.write(t, to)
    }

    /// Début du DPI temporaire : `dpi`, sinon le sniper du Loadout, sinon le plus petit palier.
    pub fn shift_start<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        dpi: Option<u32>,
    ) -> Result<(), Error> {
        let d = dpi
            .or(self.sniper)
            .map(to16)
            .or_else(|| self.stages.iter().map(|s| s.x).min());
        let Some(d) = d else {
            return Ok(());
        };
        let back = self.shift_back.unwrap_or(self.current);
        self.write(t, (d, d))?;
        self.shift_back = Some(back);
        Ok(())
    }

    /// Fin du DPI temporaire.
    pub fn shift_end<T: Transport + ?Sized>(&mut self, t: &mut T) -> Result<(), Error> {
        match self.shift_back.take() {
            Some(back) => self.write(t, back),
            None => Ok(()),
        }
    }

    /// Vrai pendant un DPI temporaire.
    pub fn shifting(&self) -> bool {
        self.shift_back.is_some()
    }

    /// Couleur du palier courant (pour l'indicateur DPI), si le Loadout en définit une.
    pub fn current_color(&self) -> Option<Color> {
        self.stages
            .iter()
            .find(|s| (s.x, s.y) == self.current)
            .and_then(|s| s.color)
    }

    fn write<T: Transport + ?Sized>(&mut self, t: &mut T, to: (u16, u16)) -> Result<(), Error> {
        if to != self.current {
            bragi::set_dpi(t, to.0, to.1)?;
            self.current = to;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::DpiStage;
    use addr_device::bragi::{PACKET_LEN, Packet};
    use std::time::Duration;

    /// Souris simulée : mémorise le DPI écrit, répond à tout.
    struct Fake {
        dpi: (u16, u16),
        snap: bool,
        writes: usize,
        last: Packet,
    }

    impl Fake {
        fn new(dpi: u16) -> Self {
            Self {
                dpi: (dpi, dpi),
                snap: false,
                writes: 0,
                last: [0; PACKET_LEN],
            }
        }
    }

    impl Transport for Fake {
        fn send(&mut self, p: &Packet) -> Result<(), Error> {
            let v = u16::from_le_bytes([p[4], p[5]]);
            if p[1] == bragi::cmd::SET {
                self.writes += 1;
                match p[2] {
                    bragi::prop::DPI_X => self.dpi.0 = v,
                    bragi::prop::DPI_Y => self.dpi.1 = v,
                    bragi::prop::ANGLE_SNAP => self.snap = v != 0,
                    _ => {}
                }
            }
            self.last = *p;
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, Error> {
            let mut r = [0u8; PACKET_LEN];
            r[1] = self.last[1];
            let v = match self.last[2] {
                bragi::prop::DPI_X => self.dpi.0,
                bragi::prop::DPI_Y => self.dpi.1,
                _ => 0,
            };
            r[3..5].copy_from_slice(&v.to_le_bytes());
            Ok(Some(r))
        }
    }

    fn entered(dpi: u16) -> (Fake, BragiDpi) {
        let mut t = Fake::new(dpi);
        let mut d = BragiDpi::default();
        d.enter(&mut t).unwrap();
        (t, d)
    }

    #[test]
    fn next_moves_by_rank_or_joins_list() {
        let s = [(400, 400), (800, 800), (1600, 1600)];
        assert_eq!(next(&s, (800, 800), Direction::Up), Some((1600, 1600)));
        assert_eq!(next(&s, (1600, 1600), Direction::Up), Some((1600, 1600)));
        assert_eq!(next(&s, (1600, 1600), Direction::Cycle), Some((400, 400)));
        assert_eq!(next(&s, (400, 400), Direction::Down), Some((400, 400)));
        // DPI hors liste (réglage de la souris) : palier le plus proche dans le sens voulu.
        assert_eq!(next(&s, (1500, 1500), Direction::Up), Some((1600, 1600)));
        assert_eq!(next(&s, (1500, 1500), Direction::Down), Some((800, 800)));
        assert_eq!(next(&s, (4500, 4500), Direction::Cycle), Some((400, 400)));
        assert_eq!(next(&s, (4500, 4500), Direction::First), Some((400, 400)));
        assert_eq!(next(&[], (400, 400), Direction::Up), None);
    }

    #[test]
    fn without_stages_keeps_current_dpi_then_uses_standard() {
        let (mut t, mut d) = entered(1500);
        d.apply_loadout(&mut t, None).unwrap();
        assert_eq!(t.writes, 0);
        d.step(&mut t, Direction::Up).unwrap();
        assert_eq!(t.dpi, (1600, 1600));
        d.step(&mut t, Direction::Up).unwrap();
        assert_eq!(t.dpi, (3200, 3200));
    }

    #[test]
    fn loadout_stages_start_at_requested_stage() {
        let (mut t, mut d) = entered(400);
        let w = LoadoutDpi {
            stages: vec![DpiStage::new(1000), DpiStage::new(2000)],
            start_stage: Some(2),
            angle_snap: Some(true),
            ..LoadoutDpi::default()
        };
        d.apply_loadout(&mut t, Some(&w)).unwrap();
        assert_eq!(t.dpi, (2000, 2000));
        assert!(t.snap);
        // Réappliquer ne réécrit rien et garde le palier choisi entre-temps.
        d.step(&mut t, Direction::Down).unwrap();
        let writes = t.writes;
        d.apply_loadout(&mut t, Some(&w)).unwrap();
        assert_eq!(t.writes, writes);
        assert_eq!(t.dpi, (1000, 1000));
    }

    #[test]
    fn shift_restores_previous_dpi_and_tracks_navigation() {
        let (mut t, mut d) = entered(800);
        d.apply_loadout(&mut t, None).unwrap();
        d.shift_start(&mut t, None).unwrap();
        assert_eq!(t.dpi, (400, 400));
        assert!(d.shifting());
        d.step(&mut t, Direction::Up).unwrap();
        assert_eq!(t.dpi, (400, 400));
        d.shift_end(&mut t).unwrap();
        assert_eq!(t.dpi, (1600, 1600));
        d.shift_start(&mut t, Some(200)).unwrap();
        assert_eq!(t.dpi, (200, 200));
        d.shift_end(&mut t).unwrap();
        assert_eq!(t.dpi, (1600, 1600));
    }

    #[test]
    fn current_color_follows_stage() {
        let (mut t, mut d) = entered(400);
        let red = Color { r: 255, g: 0, b: 0 };
        let w = LoadoutDpi {
            stages: vec![DpiStage {
                color: Some(red),
                ..DpiStage::new(1000)
            }],
            ..LoadoutDpi::default()
        };
        d.apply_loadout(&mut t, Some(&w)).unwrap();
        assert_eq!(d.current_color(), Some(red));
    }
}

//! Actions DPI déclenchées par les boutons : palier suivant/précédent, cycle, sniper.
//!
//! Tout passe par les **valeurs actives** de la souris (aucune écriture dans la mémoire
//! interne, donc aucune usure) : au rebranchement, la souris revient à ses réglages
//! enregistrés. Le palier courant est relu à chaque action, car les boutons DPI d'origine
//! peuvent l'avoir changé entre-temps.

use addr_device::nxp::{self, DpiStage, Storage, Transport, mouse};

/// Palier sniper.
const SNIPER: u8 = 0;

/// Sens d'un changement de palier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Palier supérieur, sans dépasser le dernier.
    Up,
    /// Palier inférieur, sans descendre sous le premier.
    Down,
    /// Palier supérieur, puis retour au premier.
    Cycle,
    /// Premier palier activé.
    First,
}

/// Palier suivant parmi les paliers 1 à 5 activés dans `mask` (bit n = palier n).
/// Depuis le sniper (0), on rejoint le premier palier activé.
pub fn next_stage(current: u8, mask: u8, dir: Direction) -> u8 {
    let enabled: Vec<u8> = (1..nxp::DPI_STAGES)
        .filter(|s| mask & (1 << s) != 0)
        .collect();
    let (Some(&first), Some(&last)) = (enabled.first(), enabled.last()) else {
        return current;
    };
    if current == SNIPER || !enabled.contains(&current) {
        return first;
    }
    match dir {
        Direction::First => first,
        Direction::Up => enabled
            .iter()
            .copied()
            .find(|&s| s > current)
            .unwrap_or(last),
        Direction::Down => enabled
            .iter()
            .rev()
            .copied()
            .find(|&s| s < current)
            .unwrap_or(first),
        Direction::Cycle => enabled
            .iter()
            .copied()
            .find(|&s| s > current)
            .unwrap_or(first),
    }
}

/// DPI temporaire en cours : ce qu'il faut restaurer au relâchement.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Shift {
    /// Palier courant au début du DPI temporaire.
    origin: u8,
    /// Palier à rétablir à la fin (change si l'on navigue pendant le DPI temporaire).
    back_to: u8,
    /// Valeur d'origine du palier `origin`, si elle a été remplacée.
    saved: Option<DpiStage>,
}

/// État DPI piloté par le démon pour une souris.
#[derive(Debug, Default)]
pub struct Dpi {
    shift: Option<Shift>,
}

impl Dpi {
    /// Change de palier. Pendant un DPI temporaire, c'est le palier de retour qui change.
    pub fn step<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        dir: Direction,
    ) -> Result<(), nxp::Error> {
        let mask = nxp::read_mouse_byte(t, mouse::DPI_MASK, Storage::Current)?;
        if let Some(shift) = &mut self.shift {
            shift.back_to = next_stage(shift.back_to, mask, dir);
            return Ok(());
        }
        let current = nxp::read_mouse_byte(t, mouse::DPI_CURRENT, Storage::Current)?;
        let next = next_stage(current, mask, dir);
        if next != current {
            nxp::set_current_dpi_stage(t, next)?;
        }
        Ok(())
    }

    /// Début du DPI temporaire. Sans valeur : palier sniper. Avec `dpi` : la valeur active du
    /// palier courant est remplacée (le firmware refuse de modifier la valeur du sniper en
    /// mode matériel, cf. `protocol.md`). Un second appui pendant un DPI temporaire est ignoré.
    pub fn shift_start<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        dpi: Option<u32>,
    ) -> Result<(), nxp::Error> {
        if self.shift.is_some() {
            return Ok(());
        }
        let origin = nxp::read_mouse_byte(t, mouse::DPI_CURRENT, Storage::Current)?;
        let mut shift = Shift {
            origin,
            back_to: origin,
            saved: None,
        };
        match dpi {
            Some(d) => {
                let d = u16::try_from(d).map_err(|_| nxp::Error::Invalid(format!("DPI {d}")))?;
                let saved = nxp::read_dpi_stage(t, origin, Storage::Current)?;
                shift.saved = Some(saved);
                // Enregistré avant l'écriture : si elle échoue à moitié, le relâchement restaure.
                self.shift = Some(shift);
                nxp::set_current_dpi_stage_value(
                    t,
                    origin,
                    &DpiStage {
                        x: d,
                        y: d,
                        ..saved
                    },
                )
            }
            None => {
                self.shift = Some(shift);
                nxp::set_current_dpi_stage(t, SNIPER)
            }
        }
    }

    /// Fin du DPI temporaire : valeur et palier d'avant.
    pub fn shift_end<T: Transport + ?Sized>(&mut self, t: &mut T) -> Result<(), nxp::Error> {
        let Some(shift) = self.shift.take() else {
            return Ok(());
        };
        if let Some(v) = &shift.saved {
            nxp::set_current_dpi_stage_value(t, shift.origin, v)?;
        }
        if shift.saved.is_none() || shift.back_to != shift.origin {
            nxp::set_current_dpi_stage(t, shift.back_to)?;
        }
        Ok(())
    }

    /// Vrai si un DPI temporaire est en cours (à restaurer au détachement).
    pub fn shifting(&self) -> bool {
        self.shift.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_device::nxp::{Error, PACKET_LEN, Packet};
    use std::time::Duration;

    #[test]
    fn stage_navigation() {
        let all = 0b11_1111;
        assert_eq!(next_stage(1, all, Direction::Up), 2);
        assert_eq!(next_stage(5, all, Direction::Up), 5);
        assert_eq!(next_stage(1, all, Direction::Down), 1);
        assert_eq!(next_stage(3, all, Direction::Down), 2);
        assert_eq!(next_stage(5, all, Direction::Cycle), 1);
        // Paliers 2 et 4 seulement.
        let some = 0b01_0100;
        assert_eq!(next_stage(2, some, Direction::Up), 4);
        assert_eq!(next_stage(4, some, Direction::Cycle), 2);
        assert_eq!(next_stage(0, some, Direction::Down), 2);
        assert_eq!(next_stage(3, 0, Direction::Up), 3);
        assert_eq!(next_stage(4, some, Direction::First), 2);
    }

    /// Souris simulée : état DPI actif, répond aux lectures et applique les écritures.
    struct FakeMouse {
        current: u8,
        mask: u8,
        stages: [DpiStage; 6],
        pending: Option<Packet>,
        writes: Vec<[u8; 5]>,
    }

    impl FakeMouse {
        fn new(current: u8) -> Self {
            Self {
                current,
                mask: 0b11_1111,
                stages: [0, 800, 1500, 3000, 6000, 12000].map(|v| DpiStage {
                    x: v.max(400),
                    y: v.max(400),
                    color: nxp::Rgb(1, 2, 3),
                }),
                pending: None,
                writes: Vec::new(),
            }
        }
    }

    impl Transport for FakeMouse {
        fn send(&mut self, p: &Packet) -> Result<(), Error> {
            let mut r = [0u8; PACKET_LEN];
            r[..4].copy_from_slice(&p[..4]);
            match (p[0], p[2]) {
                (0x0E, mouse::DPI_MASK) => r[4] = self.mask,
                (0x0E, mouse::DPI_CURRENT) => r[4] = self.current,
                (0x0E, sub) if sub >= mouse::DPI_STAGE => {
                    let v = self.stages[usize::from(sub - mouse::DPI_STAGE)];
                    r[5..7].copy_from_slice(&v.x.to_le_bytes());
                    r[7..9].copy_from_slice(&v.y.to_le_bytes());
                    r[9..12].copy_from_slice(&[v.color.0, v.color.1, v.color.2]);
                }
                (0x07, mouse::DPI_CURRENT) => self.current = p[4],
                // Comme la vraie souris : la valeur du sniper n'est pas modifiable.
                (0x07, sub) if sub > mouse::DPI_STAGE => {
                    let v = &mut self.stages[usize::from(sub - mouse::DPI_STAGE)];
                    v.x = u16::from_le_bytes([p[5], p[6]]);
                    v.y = u16::from_le_bytes([p[7], p[8]]);
                    v.color = nxp::Rgb(p[9], p[10], p[11]);
                }
                _ => {}
            }
            if p[0] == 0x07 {
                self.writes.push([p[0], p[1], p[2], p[3], p[4]]);
            } else {
                self.pending = Some(r);
            }
            Ok(())
        }
        fn recv(&mut self, _: Duration) -> Result<Option<Packet>, Error> {
            Ok(self.pending.take())
        }
    }

    #[test]
    fn step_reads_then_writes_the_active_stage_only() {
        let mut m = FakeMouse::new(2);
        let mut d = Dpi::default();
        d.step(&mut m, Direction::Up).unwrap();
        assert_eq!(m.current, 3);
        // Toutes les écritures visent la valeur active (octet 3 = 0).
        assert!(m.writes.iter().all(|w| w[3] == 0));
        // Déjà au maximum : aucune écriture.
        m.current = 5;
        m.writes.clear();
        d.step(&mut m, Direction::Up).unwrap();
        assert!(m.writes.is_empty());
    }

    #[test]
    fn shift_with_value_overrides_the_current_stage_then_restores_it() {
        let mut m = FakeMouse::new(3);
        let original = m.stages[3];
        let mut d = Dpi::default();
        d.shift_start(&mut m, Some(800)).unwrap();
        assert_eq!((m.current, m.stages[3].x), (3, 800));
        assert!(d.shifting());
        // Second appui ignoré.
        d.shift_start(&mut m, Some(1000)).unwrap();
        assert_eq!(m.stages[3].x, 800);
        d.shift_end(&mut m).unwrap();
        assert_eq!((m.current, m.stages[3]), (3, original));
        assert!(!d.shifting());
        // Relâchement en trop : sans effet.
        m.writes.clear();
        d.shift_end(&mut m).unwrap();
        assert!(m.writes.is_empty());
    }

    #[test]
    fn stage_change_during_shift_applies_on_release() {
        let mut m = FakeMouse::new(3);
        let original = m.stages[3];
        let mut d = Dpi::default();
        d.shift_start(&mut m, Some(800)).unwrap();
        d.step(&mut m, Direction::Up).unwrap();
        assert_eq!(m.current, 3);
        d.shift_end(&mut m).unwrap();
        assert_eq!((m.current, m.stages[3]), (4, original));
    }

    #[test]
    fn shift_without_value_uses_the_sniper_stage() {
        let mut m = FakeMouse::new(1);
        let mut d = Dpi::default();
        d.shift_start(&mut m, None).unwrap();
        assert_eq!(m.current, 0);
        d.shift_end(&mut m).unwrap();
        assert_eq!(m.current, 1);
    }
}

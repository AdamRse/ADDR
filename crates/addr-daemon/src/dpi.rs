//! DPI : réglages du Loadout (paliers, couleurs, lift, snap) et actions des boutons
//! (palier suivant/précédent, cycle, sniper).
//!
//! Tout passe par les **valeurs actives** de la souris (aucune écriture dans la mémoire
//! interne, donc aucune usure) : au rebranchement, la souris revient à ses réglages
//! d'origine. Le palier courant est relu à chaque action, car les boutons DPI d'origine
//! peuvent l'avoir changé entre-temps.
//!
//! Réglages d'origine : relevés juste avant la première écriture d'un Loadout, rétablis
//! pour un Loadout sans `[dpi]` et au détachement. Le passage en mode matériel (`07 04 01`)
//! les rétablit aussi de lui-même : voir [`Dpi::hardware_reset`].

use addr_core::DpiSettings as LoadoutDpi;
use addr_device::nxp::{self, DpiSettings, DpiStage, Rgb, Storage, Transport, mouse};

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
    /// Réglages actifs d'origine, relevés avant la première écriture.
    native: Option<DpiSettings>,
    /// Réglages écrits par ADDR (`None` : ceux d'origine). Le palier courant n'y est pas suivi.
    written: Option<DpiSettings>,
    /// Une écriture a échoué en cours de route : état de la souris inconnu, tout réécrire.
    dirty: bool,
    /// DPI du sniper du Loadout (valeur de `dpi_shift` sans DPI).
    sniper: Option<u32>,
}

/// Réglages actifs voulus : ceux d'origine, modifiés par le Loadout. Le palier courant reste
/// celui d'origine (il est traité à part, cf. [`start_stage`]).
pub fn target(native: &DpiSettings, wanted: &LoadoutDpi) -> DpiSettings {
    let mut t = native.clone();
    if !wanted.stages.is_empty() {
        let mut mask = native.enabled_mask & 1;
        for (i, s) in wanted.stages.iter().enumerate() {
            let n = i + 1;
            let Some(slot) = t.stages.get_mut(n) else {
                break;
            };
            let to16 = |v: u32| u16::try_from(v).unwrap_or(u16::MAX);
            *slot = DpiStage {
                x: to16(s.dpi),
                y: to16(s.y()),
                color: s.color.map_or(slot.color, |c| Rgb(c.r, c.g, c.b)),
            };
            mask |= 1 << n;
        }
        t.enabled_mask = mask;
    }
    if let Some(l) = wanted.lift {
        t.lift = l;
    }
    if let Some(s) = wanted.angle_snap {
        t.snap = s;
    }
    t
}

/// Palier à sélectionner à l'application : celui demandé, sinon le premier si le Loadout
/// définit ses paliers, sinon aucun changement.
pub fn start_stage(wanted: &LoadoutDpi) -> Option<u8> {
    wanted
        .start_stage
        .or_else(|| (!wanted.stages.is_empty()).then_some(1))
}

/// Vrai si ces réglages modifient la souris (le sniper seul ne sert qu'aux boutons).
fn writes_something(w: &LoadoutDpi) -> bool {
    !w.stages.is_empty() || w.start_stage.is_some() || w.lift.is_some() || w.angle_snap.is_some()
}

/// Écrit les différences entre `from` et `to` (paliers 1 à 5, masque, lift, snap) ; tout si
/// `from` est inconnu.
fn write_diff<T: Transport + ?Sized>(
    t: &mut T,
    from: Option<&DpiSettings>,
    to: &DpiSettings,
) -> Result<(), nxp::Error> {
    for n in 1..nxp::DPI_STAGES {
        let i = usize::from(n);
        if let Some(v) = to.stages.get(i)
            && from.and_then(|f| f.stages.get(i)) != Some(v)
        {
            nxp::set_current_dpi_stage_value(t, n, v)?;
        }
    }
    if from.map(|f| f.enabled_mask) != Some(to.enabled_mask) {
        nxp::set_current_dpi_mask(t, to.enabled_mask)?;
    }
    if from.map(|f| f.lift) != Some(to.lift) {
        nxp::set_current_lift(t, to.lift)?;
    }
    if from.map(|f| f.snap) != Some(to.snap) {
        nxp::set_current_angle_snap(t, to.snap)?;
    }
    Ok(())
}

impl Dpi {
    /// Vrai si appliquer `wanted` demande de parler à la souris (sinon : aucune I/O).
    pub fn needs_io(&self, wanted: Option<&LoadoutDpi>) -> bool {
        self.written.is_some()
            || self.dirty
            || self.shift.is_some()
            || wanted.is_some_and(writes_something)
    }

    /// Applique les réglages DPI d'un Loadout (`None` : ceux d'origine). N'écrit que ce qui
    /// diffère de l'état connu de la souris ; sans `[dpi]` ni écriture passée, ne fait rien.
    pub fn apply_loadout<T: Transport + ?Sized>(
        &mut self,
        t: &mut T,
        wanted: Option<&LoadoutDpi>,
    ) -> Result<(), nxp::Error> {
        self.set_sniper(wanted);
        let wanted = wanted.filter(|w| writes_something(w));
        if !self.needs_io(wanted) {
            return Ok(());
        }
        // Un sniper en cours se termine avant de changer les réglages sous lui.
        self.shift_end(t)?;
        let native = match &self.native {
            Some(n) => n.clone(),
            None => {
                let n = nxp::read_dpi(t, Storage::Current)?;
                self.native = Some(n.clone());
                n
            }
        };
        let to = wanted.map_or_else(|| native.clone(), |w| target(&native, w));
        let from = if self.dirty {
            None
        } else {
            Some(self.written.as_ref().unwrap_or(&native))
        };
        // Remis à faux seulement si tout réussit.
        self.dirty = true;
        write_diff(t, from, &to)?;
        let stage = match wanted {
            Some(w) => start_stage(w),
            // Retour aux réglages d'origine : palier d'origine aussi.
            None => Some(native.current),
        };
        if let Some(s) = stage {
            nxp::set_current_dpi_stage(t, s)?;
        }
        self.written = (to != native).then_some(to);
        self.dirty = false;
        Ok(())
    }

    /// Retient le sniper du Loadout sans parler à la souris (quand [`Dpi::needs_io`] est faux).
    pub fn set_sniper(&mut self, wanted: Option<&LoadoutDpi>) {
        self.sniper = wanted.and_then(|w| w.sniper);
    }

    /// La souris vient de repasser en mode matériel (`07 04 01`) : elle a d'elle-même
    /// rétabli ses réglages d'origine, et un DPI temporaire n'a plus rien à restaurer.
    pub fn hardware_reset(&mut self) {
        self.written = None;
        self.dirty = false;
        self.shift = None;
    }

    /// Vrai si des réglages d'ADDR sont en place (à défaire au détachement).
    pub fn modified(&self) -> bool {
        self.written.is_some() || self.dirty || self.shift.is_some()
    }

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

    /// Début du DPI temporaire. Sans valeur : sniper du Loadout s'il est défini, sinon palier
    /// sniper de la souris. Avec une valeur : la valeur active du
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
        let dpi = dpi.or(self.sniper);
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
        lift: u8,
        snap: bool,
        stages: [DpiStage; 6],
        pending: Option<Packet>,
        writes: Vec<[u8; 5]>,
    }

    impl FakeMouse {
        fn new(current: u8) -> Self {
            Self {
                current,
                mask: 0b11_1111,
                lift: 3,
                snap: false,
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
                (0x0E, mouse::LIFT) => r[4] = self.lift,
                (0x0E, mouse::SNAP) => r[4] = u8::from(self.snap),
                (0x07, mouse::DPI_MASK) => self.mask = p[4],
                (0x07, mouse::LIFT) => self.lift = p[4],
                (0x07, mouse::SNAP) => self.snap = p[4] != 0,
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

    fn loadout_dpi(text: &str) -> LoadoutDpi {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn target_overrides_only_what_the_loadout_sets() {
        let m = FakeMouse::new(2);
        let native = DpiSettings {
            enabled_mask: 0b11_1111,
            current: 2,
            lift: 3,
            snap: false,
            stages: m.stages.to_vec(),
        };
        let w = loadout_dpi(
            r##"stages = [{ dpi = 400, color = "#00ff00" }, { dpi = 800, dpi_y = 1600 }]
lift = 1"##,
        );
        let t = target(&native, &w);
        assert_eq!(t.enabled_mask, 0b00_0111);
        assert_eq!(t.stages[1].color, nxp::Rgb(0, 255, 0));
        assert_eq!((t.stages[2].x, t.stages[2].y), (800, 1600));
        // Couleur absente : celle de la souris ; paliers au-delà : inchangés.
        assert_eq!(t.stages[2].color, native.stages[2].color);
        assert_eq!(t.stages[3], native.stages[3]);
        assert_eq!((t.lift, t.snap, t.current), (1, false, 2));
        assert_eq!(start_stage(&w), Some(1));
        assert_eq!(start_stage(&loadout_dpi("lift = 2")), None);
    }

    #[test]
    fn applies_a_loadout_then_restores_the_native_settings() {
        let mut m = FakeMouse::new(4);
        let native = m.stages;
        let mut d = Dpi::default();
        // Aucun réglage, rien écrit : aucune I/O.
        d.apply_loadout(&mut m, None).unwrap();
        assert!(m.writes.is_empty() && m.pending.is_none());

        let w = loadout_dpi(
            "stages = [{ dpi = 400 }, { dpi = 1200 }]\nstart_stage = 2\nangle_snap = true",
        );
        d.apply_loadout(&mut m, Some(&w)).unwrap();
        assert_eq!((m.current, m.mask, m.snap), (2, 0b00_0111, true));
        assert_eq!((m.stages[1].x, m.stages[2].x), (400, 1200));
        assert!(m.writes.iter().all(|w| w[3] == 0));
        assert!(d.modified());

        // Même Loadout réappliqué : seul le palier de départ est réécrit.
        m.writes.clear();
        d.apply_loadout(&mut m, Some(&w)).unwrap();
        assert_eq!(m.writes, [[0x07, 0x13, mouse::DPI_CURRENT, 0, 2]]);

        // Loadout sans `[dpi]` : retour aux réglages d'origine.
        d.apply_loadout(&mut m, None).unwrap();
        assert_eq!(
            (m.current, m.mask, m.snap, m.stages),
            (4, 0b11_1111, false, native)
        );
        assert!(!d.modified());
        m.writes.clear();
        d.apply_loadout(&mut m, None).unwrap();
        assert!(m.writes.is_empty());
    }

    #[test]
    fn hardware_reset_forgets_written_settings() {
        let mut m = FakeMouse::new(1);
        let mut d = Dpi::default();
        let w = loadout_dpi("lift = 1");
        d.apply_loadout(&mut m, Some(&w)).unwrap();
        assert_eq!(m.lift, 1);
        // La souris repasse en mode matériel : elle reprend son lift d'origine.
        m.lift = 3;
        d.hardware_reset();
        d.apply_loadout(&mut m, Some(&w)).unwrap();
        assert_eq!(m.lift, 1);
    }

    #[test]
    fn loadout_sniper_is_used_by_shift_without_value() {
        let mut m = FakeMouse::new(3);
        let original = m.stages[3];
        let mut d = Dpi::default();
        d.apply_loadout(&mut m, Some(&loadout_dpi("sniper = 450")))
            .unwrap();
        // Le sniper seul ne touche pas à la souris.
        assert!(m.writes.is_empty() && m.pending.is_none());
        d.shift_start(&mut m, None).unwrap();
        assert_eq!((m.current, m.stages[3].x), (3, 450));
        d.shift_end(&mut m).unwrap();
        assert_eq!(m.stages[3], original);
    }
}

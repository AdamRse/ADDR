//! Réglages DPI et capteur d'un Loadout (section `[dpi]`).
//!
//! Tout est optionnel : un réglage absent garde celui de la souris. Le démon applique ces
//! réglages en **valeurs actives** (aucune écriture dans la mémoire interne, D46).

use serde::{Deserialize, Serialize};

use crate::color::Color;
use crate::validate::Limits;

/// Section `[dpi]` d'un Loadout.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DpiSettings {
    /// Paliers 1 à 5, dans l'ordre. Vide = paliers de la souris.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<DpiStage>,
    /// Palier choisi à l'application du Loadout (à partir de 1). Absent : le premier si
    /// `stages` est donné, sinon le palier courant de la souris.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_stage: Option<u8>,
    /// DPI du sniper : valeur de `dpi_shift` sans DPI. Absent : palier sniper de la souris.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sniper: Option<u32>,
    /// Hauteur de décollage, 1 (bas) à 5 (haut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lift: Option<u8>,
    /// Correction d'angle (lignes droites lissées).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_snap: Option<bool>,
}

/// Un palier DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DpiStage {
    /// DPI (horizontal, et vertical si `dpi_y` est absent).
    pub dpi: u32,
    /// DPI vertical, s'il diffère.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi_y: Option<u32>,
    /// Couleur de l'indicateur DPI. Absente : celle de la souris pour ce palier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

impl DpiStage {
    /// Palier aux mêmes DPI sur les deux axes, sans couleur.
    pub const fn new(dpi: u32) -> Self {
        Self {
            dpi,
            dpi_y: None,
            color: None,
        }
    }

    /// DPI vertical effectif.
    pub fn y(&self) -> u32 {
        self.dpi_y.unwrap_or(self.dpi)
    }
}

impl std::fmt::Display for DpiStage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.dpi)?;
        if let Some(y) = self.dpi_y {
            write!(f, "x{y}")?;
        }
        if let Some(c) = self.color {
            write!(f, ":{c}")?;
        }
        Ok(())
    }
}

impl std::str::FromStr for DpiStage {
    type Err = String;

    /// `800`, `800x1600`, `800:#ff0000` ou `800x1600:#ff0000` (valeurs vérifiées par
    /// [`DpiSettings::problems`]).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (values, color) = match s.split_once(':') {
            Some((v, c)) => (v, Some(c.parse::<Color>().map_err(|e| e.to_string())?)),
            None => (s, None),
        };
        let number = |v: &str| {
            v.trim()
                .parse::<u32>()
                .map_err(|_| format!("palier invalide « {s} » (ex. 800, 800x1600, 800:#ff0000)"))
        };
        let (dpi, dpi_y) = match values.split_once(['x', 'X']) {
            Some((x, y)) => (number(x)?, Some(number(y)?)),
            None => (number(values)?, None),
        };
        Ok(Self {
            dpi,
            dpi_y: dpi_y.filter(|y| *y != dpi),
            color,
        })
    }
}

/// Valeur DPI acceptée : 100 à 18000 par pas de 50.
pub fn dpi_in_range(dpi: u32) -> bool {
    (Limits::DPI_MIN..=Limits::DPI_MAX).contains(&dpi) && dpi.is_multiple_of(Limits::DPI_STEP)
}

/// Texte d'erreur commun pour une valeur DPI hors limites.
pub fn dpi_range_error(dpi: u32) -> String {
    format!(
        "DPI {dpi} hors de {}..={} par pas de {}",
        Limits::DPI_MIN,
        Limits::DPI_MAX,
        Limits::DPI_STEP
    )
}

impl DpiSettings {
    /// Vrai si la section ne change rien (équivaut à son absence).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Règles non respectées (liste vide si tout va bien).
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.stages.len() > Limits::DPI_STAGES_MAX {
            out.push(format!("plus de {} paliers", Limits::DPI_STAGES_MAX));
        }
        for s in &self.stages {
            for v in [s.dpi, s.y()] {
                if !dpi_in_range(v) {
                    out.push(dpi_range_error(v));
                }
            }
        }
        if let Some(n) = self.start_stage {
            let max = if self.stages.is_empty() {
                Limits::DPI_STAGES_MAX
            } else {
                self.stages.len()
            };
            if n == 0 || usize::from(n) > max {
                out.push(format!("palier de départ {n} hors de 1..={max}"));
            }
        }
        if let Some(d) = self.sniper
            && !dpi_in_range(d)
        {
            out.push(format!("sniper : {}", dpi_range_error(d)));
        }
        if let Some(l) = self.lift
            && !(Limits::LIFT_MIN..=Limits::LIFT_MAX).contains(&l)
        {
            out.push(format!(
                "lift {l} hors de {}..={}",
                Limits::LIFT_MIN,
                Limits::LIFT_MAX
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stage_shorthand() {
        assert_eq!("800".parse(), Ok(DpiStage::new(800)));
        let s: DpiStage = "800x1600:#FF0000".parse().unwrap();
        assert_eq!(
            (s.dpi, s.y(), s.color),
            (800, 1600, Some(Color::new(255, 0, 0)))
        );
        assert_eq!(s.to_string(), "800x1600:#ff0000");
        // X = Y : pas de valeur verticale séparée.
        assert_eq!("800x800".parse(), Ok(DpiStage::new(800)));
        for bad in ["", "x800", "800:", "800:red", "abc"] {
            assert!(bad.parse::<DpiStage>().is_err(), "{bad}");
        }
    }

    #[test]
    fn validation_rules() {
        assert!(DpiSettings::default().problems().is_empty());
        let ok = DpiSettings {
            stages: vec![DpiStage::new(800), "1600x3200".parse().unwrap()],
            start_stage: Some(2),
            sniper: Some(400),
            lift: Some(1),
            angle_snap: Some(true),
        };
        assert!(ok.problems().is_empty());
        let bad = DpiSettings {
            stages: vec![DpiStage::new(825); 6],
            start_stage: Some(0),
            sniper: Some(50),
            lift: Some(6),
            angle_snap: None,
        };
        // 6 paliers, 12 valeurs hors pas, palier 0, sniper, lift.
        assert_eq!(bad.problems().len(), 1 + 12 + 1 + 1 + 1);
        // Sans paliers, le palier de départ désigne ceux de la souris (1 à 5).
        let mouse_stage = DpiSettings {
            start_stage: Some(5),
            ..DpiSettings::default()
        };
        assert!(mouse_stage.problems().is_empty());
        let two = DpiSettings {
            stages: vec![DpiStage::new(800); 2],
            start_stage: Some(3),
            ..DpiSettings::default()
        };
        assert_eq!(two.problems().len(), 1);
    }
}

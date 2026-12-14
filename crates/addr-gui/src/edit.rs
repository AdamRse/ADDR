//! Modifications des Loadouts demandées par l'interface, appliquées aux fichiers par
//! `addr_core::Store` (validation, écriture atomique). Le client prévient ensuite le démon
//! (`Reload`) : la GUI modifie les fichiers exactement comme la CLI.

use crate::dpi;
use addr_core::store::{ImportOptions, ImportReport};
use addr_core::{
    Binding, Brightness, Button, Lighting, LoadoutId, RgbSettings, Store, StoreError, WindowRule,
    Zone,
};

/// Une modification de Loadout.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Edit {
    /// Crée un Loadout vide.
    Create {
        /// Nom du nouveau Loadout.
        name: String,
    },
    /// Copie un Loadout sous un autre nom.
    Duplicate {
        /// Loadout copié.
        id: String,
        /// Nom de la copie.
        name: String,
    },
    /// Renomme un Loadout (l'identifiant ne change pas, D20).
    Rename {
        /// Loadout renommé.
        id: String,
        /// Nouveau nom.
        name: String,
    },
    /// Supprime un Loadout (« Défaut » est protégé).
    Remove {
        /// Loadout supprimé.
        id: String,
    },
    /// Épingle ou désépingle un Loadout (ordre des listes).
    SetPinned {
        /// Loadout modifié.
        id: String,
        /// Épinglé.
        on: bool,
    },
    /// Ajoute ou retire un Loadout des favoris (ordre des listes).
    SetFavorite {
        /// Loadout modifié.
        id: String,
        /// Favori.
        on: bool,
    },
    /// Remplace l'image de profil par ce fichier (PNG ou JPEG, réduit), ou la retire (`None`).
    SetImage {
        /// Loadout modifié.
        id: String,
        /// Image choisie.
        path: Option<std::path::PathBuf>,
    },
    /// Ajoute une règle de fenêtre.
    AddRule {
        /// Loadout modifié.
        id: String,
        /// Règle ajoutée.
        rule: WindowRule,
    },
    /// Remplace la règle n° `index`.
    SetRule {
        /// Loadout modifié.
        id: String,
        /// Position de la règle.
        index: usize,
        /// Nouvelle règle.
        rule: WindowRule,
    },
    /// Retire la règle n° `index`.
    RemoveRule {
        /// Loadout modifié.
        id: String,
        /// Position de la règle.
        index: usize,
    },
    /// Pose (ou retire avec `None`) le binding d'un bouton.
    SetBinding {
        /// Loadout modifié.
        id: String,
        /// Bouton physique.
        button: Button,
        /// Nouveau binding ; `None` = comportement d'origine.
        binding: Option<Binding>,
    },
    /// Règle l'éclairage de zones (`None` : retire leur réglage). Un Loadout sans couleurs
    /// part de `base` (celles qu'il affiche : couleurs de la souris). Une section `[rgb]`
    /// qui devient vide est supprimée.
    SetLighting {
        /// Loadout modifié.
        id: String,
        /// Zone → effet ; `None` = zone non réglée.
        changes: Vec<(Zone, Option<Lighting>)>,
        /// Couleurs de départ d'un Loadout sans section `[rgb]`.
        base: RgbSettings,
        /// Vrai : une couleur fixe qui en remplace une autre garde son intensité (saisie) ;
        /// faux : réglage recopié tel quel (import).
        keep_brightness: bool,
    },
    /// Intensité des zones `zones` qui ont une couleur fixe (les autres sont inchangées).
    SetBrightness {
        /// Loadout modifié.
        id: String,
        /// Zones visées.
        zones: Vec<Zone>,
        /// Intensité.
        brightness: Brightness,
        /// Couleurs de départ d'un Loadout sans section `[rgb]`.
        base: RgbSettings,
    },
    /// Personnalise les DPI du Loadout (paliers proposés par [`dpi::defaults`]).
    CustomizeDpi {
        /// Loadout modifié.
        id: String,
    },
    /// Modifie la section `[dpi]` ; une section qui devient vide est supprimée.
    ChangeDpi {
        /// Loadout modifié.
        id: String,
        /// Modification.
        change: dpi::Change,
    },
    /// Rend au Loadout les réglages DPI de la souris (section `[dpi]` supprimée).
    ClearDpi {
        /// Loadout modifié.
        id: String,
    },
}

impl Edit {
    /// Vrai si `newer`, arrivé juste après, rend cette modification inutile (même intensité
    /// réglée sur les mêmes zones) : pendant le glissé d'un curseur, seule la dernière
    /// valeur est écrite.
    pub fn superseded_by(&self, newer: &Edit) -> bool {
        match (self, newer) {
            (
                Edit::SetBrightness { id, zones, .. },
                Edit::SetBrightness {
                    id: id2, zones: z2, ..
                },
            ) => id == id2 && zones == z2,
            _ => false,
        }
    }
}

/// Résultat d'une modification réussie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// Fichier modifié.
    Saved,
    /// Nouveau Loadout (création, copie, import) : à sélectionner dans l'interface.
    Created(LoadoutId),
}

/// Erreur d'une modification (message lisible, affiché tel quel dans le bandeau d'erreur).
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    /// Erreur du stockage (validation, fichier, nom pris…).
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Identifiant mal formé.
    #[error(transparent)]
    Id(#[from] addr_core::id::InvalidId),
    /// Règle inexistante (liste modifiée entre-temps).
    #[error("règle n° {0} introuvable")]
    NoRule(usize),
    /// Image de profil illisible.
    #[error("image illisible : {0}")]
    Picture(#[from] crate::picture::PictureError),
}

/// Lit une image choisie (taille bornée) et la prépare pour `Store::set_image`.
fn read_picture(path: &std::path::Path) -> Result<Vec<u8>, EditError> {
    use std::io::Read;
    let io = |error| StoreError::Io {
        path: path.to_owned(),
        error,
    };
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(io)?
        .take(crate::picture::MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(io)?;
    if data.len() as u64 > crate::picture::MAX_FILE {
        return Err(EditError::Store(StoreError::InvalidImage));
    }
    Ok(crate::picture::prepare(&data)?)
}

/// Applique une modification.
pub fn apply(store: &Store, edit: Edit) -> Result<Done, EditError> {
    let id_of = |s: &str| s.parse::<LoadoutId>();
    Ok(match edit {
        Edit::Create { name } => Done::Created(store.create(name.trim())?),
        Edit::Duplicate { id, name } => Done::Created(store.duplicate(&id_of(&id)?, name.trim())?),
        Edit::Rename { id, name } => {
            store.rename(&id_of(&id)?, name.trim())?;
            Done::Saved
        }
        Edit::Remove { id } => {
            store.remove(&id_of(&id)?)?;
            Done::Saved
        }
        Edit::SetPinned { id, on } => {
            modify(store, &id, |l| {
                l.pinned = on;
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetFavorite { id, on } => {
            modify(store, &id, |l| {
                l.favorite = on;
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetImage { id, path } => {
            let png = path.as_deref().map(read_picture).transpose()?;
            store.set_image(&id_of(&id)?, png.as_deref())?;
            Done::Saved
        }
        Edit::AddRule { id, rule } => {
            modify(store, &id, |l| {
                l.window_classes.push(trimmed(rule));
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetRule { id, index, rule } => {
            modify(store, &id, |l| {
                let slot = l
                    .window_classes
                    .get_mut(index)
                    .ok_or(EditError::NoRule(index))?;
                *slot = trimmed(rule);
                Ok(())
            })?;
            Done::Saved
        }
        Edit::RemoveRule { id, index } => {
            modify(store, &id, |l| {
                if index >= l.window_classes.len() {
                    return Err(EditError::NoRule(index));
                }
                l.window_classes.remove(index);
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetBinding {
            id,
            button,
            binding,
        } => {
            modify(store, &id, |l| {
                match binding {
                    Some(b) => l.bindings.insert(button, b),
                    None => l.bindings.remove(&button),
                };
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetLighting {
            id,
            changes,
            base,
            keep_brightness,
        } => {
            modify(store, &id, |l| {
                let mut rgb = l.rgb.take().filter(|r| !r.is_empty()).unwrap_or(base);
                for (zone, lighting) in changes {
                    match lighting {
                        Some(x) if keep_brightness => rgb.set_keeping_brightness(zone, x),
                        Some(x) => {
                            rgb.zones.insert(zone, x);
                        }
                        None => {
                            rgb.zones.remove(&zone);
                        }
                    }
                }
                l.rgb = (!rgb.is_empty()).then_some(rgb);
                Ok(())
            })?;
            Done::Saved
        }
        Edit::SetBrightness {
            id,
            zones,
            brightness,
            base,
        } => {
            modify(store, &id, |l| {
                let mut rgb = l.rgb.take().filter(|r| !r.is_empty()).unwrap_or(base);
                rgb.set_brightness(&zones, brightness);
                l.rgb = (!rgb.is_empty()).then_some(rgb);
                Ok(())
            })?;
            Done::Saved
        }
        Edit::CustomizeDpi { id } => {
            modify(store, &id, |l| {
                l.dpi = Some(dpi::defaults());
                Ok(())
            })?;
            Done::Saved
        }
        Edit::ChangeDpi { id, change } => {
            modify(store, &id, |l| {
                let mut d = l.dpi.take().unwrap_or_default();
                dpi::apply(&mut d, change);
                l.dpi = (!d.is_empty()).then_some(d);
                Ok(())
            })?;
            Done::Saved
        }
        Edit::ClearDpi { id } => {
            modify(store, &id, |l| {
                l.dpi = None;
                Ok(())
            })?;
            Done::Saved
        }
    })
}

/// Importe un fichier ADDR, ckb-next ou iCue ; un nom déjà pris est suffixé (« Nom (2) », D22).
/// Sans `allow_commands`, un Loadout qui lance des commandes est refusé
/// ([`StoreError::CommandsNeedConfirmation`]) : l'humain doit d'abord les voir.
pub fn import(
    store: &Store,
    path: &std::path::Path,
    allow_commands: bool,
) -> Result<ImportReport, StoreError> {
    let opts = ImportOptions {
        allow_commands,
        ..ImportOptions::default()
    };
    store.import_any_file(path, &opts)
}

/// Écrit l'export d'un Loadout : `.toml` autonome, ou archive `.zip` avec son image (extension
/// corrigée si besoin). Renvoie le chemin écrit.
pub fn export(
    store: &Store,
    id: &str,
    path: &std::path::Path,
) -> Result<std::path::PathBuf, EditError> {
    let bundle = store.export_bundle(&id.parse()?)?;
    let path = if path.extension().is_some_and(|e| e == bundle.extension()) {
        path.to_owned()
    } else {
        path.with_extension(bundle.extension())
    };
    std::fs::write(&path, bundle.bytes()).map_err(|error| StoreError::Io {
        path: path.clone(),
        error,
    })?;
    Ok(path)
}

/// Lit, modifie et réenregistre un Loadout (validé par `Store::save`).
fn modify(
    store: &Store,
    id: &str,
    change: impl FnOnce(&mut addr_core::Loadout) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let id: LoadoutId = id.parse()?;
    let mut loadout = store.load(&id)?;
    change(&mut loadout)?;
    store.save(&id, &loadout)?;
    Ok(())
}

/// Règle sans espaces en bordure (saisie au clavier).
fn trimmed(mut rule: WindowRule) -> WindowRule {
    rule.class = rule.class.trim().to_owned();
    rule
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use addr_core::{Action, Color, MatchKind};

    use super::*;

    /// Dossier temporaire supprimé à la fin du test.
    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub(crate) fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir =
                std::env::temp_dir().join(format!("addr-gui-test-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn store() -> (TempDir, Store) {
        let tmp = TempDir::new();
        let store = Store::open(&tmp.0).unwrap();
        (tmp, store)
    }

    fn load(store: &Store, id: &str) -> addr_core::Loadout {
        store.load(&id.parse().unwrap()).unwrap()
    }

    #[test]
    fn pin_and_favorite_are_saved() {
        let (_t, s) = store();
        let id = "default".to_owned();
        let set = |e| apply(&s, e).unwrap();
        set(Edit::SetPinned {
            id: id.clone(),
            on: true,
        });
        set(Edit::SetFavorite {
            id: id.clone(),
            on: true,
        });
        let l = load(&s, &id);
        assert!(l.pinned && l.favorite);
        set(Edit::SetPinned {
            id: id.clone(),
            on: false,
        });
        assert!(!load(&s, &id).pinned);
    }

    #[test]
    fn create_duplicate_rename_remove() {
        let (_t, s) = store();
        let created = apply(
            &s,
            Edit::Create {
                name: " Counter-Strike 2 ".into(),
            },
        )
        .unwrap();
        assert_eq!(created, Done::Created("counter-strike-2".parse().unwrap()));
        let copy = apply(
            &s,
            Edit::Duplicate {
                id: "counter-strike-2".into(),
                name: "CS2 bis".into(),
            },
        )
        .unwrap();
        assert_eq!(copy, Done::Created("cs2-bis".parse().unwrap()));
        apply(
            &s,
            Edit::Rename {
                id: "cs2-bis".into(),
                name: "Autre".into(),
            },
        )
        .unwrap();
        assert_eq!(load(&s, "cs2-bis").name, "Autre");
        // Nom déjà pris (insensible à la casse) : refusé.
        assert!(
            apply(
                &s,
                Edit::Rename {
                    id: "cs2-bis".into(),
                    name: "counter-strike 2".into(),
                },
            )
            .is_err()
        );
        apply(
            &s,
            Edit::Remove {
                id: "cs2-bis".into(),
            },
        )
        .unwrap();
        assert!(
            apply(
                &s,
                Edit::Remove {
                    id: "default".into()
                }
            )
            .is_err()
        );
        assert_eq!(s.ids().unwrap().len(), 2);
    }

    #[test]
    fn window_rules_are_added_edited_and_removed() {
        let (_t, s) = store();
        let add = |class: &str| Edit::AddRule {
            id: "default".into(),
            rule: WindowRule::exact(class),
        };
        apply(&s, add(" cs2 ")).unwrap();
        apply(&s, add("steam_app_730")).unwrap();
        // Doublon : la validation le refuse.
        assert!(apply(&s, add("cs2")).is_err());
        apply(
            &s,
            Edit::SetRule {
                id: "default".into(),
                index: 1,
                rule: WindowRule {
                    class: "steam_app_".into(),
                    match_kind: MatchKind::Contains,
                    case_sensitive: true,
                },
            },
        )
        .unwrap();
        let rules = load(&s, "default").window_classes;
        assert_eq!(rules[0], WindowRule::exact("cs2"));
        assert_eq!(rules[1].match_kind, MatchKind::Contains);
        apply(
            &s,
            Edit::RemoveRule {
                id: "default".into(),
                index: 0,
            },
        )
        .unwrap();
        assert_eq!(load(&s, "default").window_classes.len(), 1);
        assert!(matches!(
            apply(
                &s,
                Edit::RemoveRule {
                    id: "default".into(),
                    index: 5
                }
            ),
            Err(EditError::NoRule(5))
        ));
    }

    #[test]
    fn bindings_are_set_and_cleared() {
        let (_t, s) = store();
        let set = |binding| Edit::SetBinding {
            id: "default".into(),
            button: Button::Side1,
            binding,
        };
        apply(
            &s,
            set(Some(Binding {
                label: "Grenade".into(),
                action: Action::DpiUp,
            })),
        )
        .unwrap();
        assert_eq!(
            load(&s, "default").bindings[&Button::Side1].label,
            "Grenade"
        );
        apply(&s, set(None)).unwrap();
        assert!(load(&s, "default").bindings.is_empty());
        // Clic gauche : refusé par la validation du modèle.
        let left = Edit::SetBinding {
            id: "default".into(),
            button: Button::Left,
            binding: Some(Binding {
                label: String::new(),
                action: Action::Disabled,
            }),
        };
        assert!(apply(&s, left).is_err());
    }

    #[test]
    fn lighting_starts_from_the_base_colors() {
        let (_t, s) = store();
        let base = RgbSettings::default_colors();
        let set = |changes: &[(Zone, Option<Lighting>)]| Edit::SetLighting {
            id: "default".into(),
            changes: changes.to_vec(),
            base: base.clone(),
            keep_brightness: true,
        };
        // Loadout sans couleurs : les 4 zones de départ, plus la zone réglée.
        apply(&s, set(&[(Zone::Dpi, Some(Lighting::Off))])).unwrap();
        let rgb = load(&s, "default").rgb.unwrap();
        assert_eq!(rgb.zones.len(), 5);
        assert_eq!(rgb.zones[&Zone::Front], base.zones[&Zone::Front]);
        // Ensuite, seules les zones touchées changent.
        apply(
            &s,
            set(&[(Zone::Front, Some(Lighting::Off)), (Zone::Dpi, None)]),
        )
        .unwrap();
        let rgb = load(&s, "default").rgb.unwrap();
        assert_eq!(rgb.zones.len(), 4);
        assert_eq!(rgb.zones[&Zone::Front], Lighting::Off);
        assert_eq!(rgb.zones[&Zone::Logo], base.zones[&Zone::Logo]);
        // Intensité : zones en couleur fixe seulement ; gardée par une nouvelle couleur,
        // pas par un import.
        let half = Brightness::new(50).unwrap();
        let dim = |zones: Vec<Zone>| Edit::SetBrightness {
            id: "default".into(),
            zones,
            brightness: half,
            base: base.clone(),
        };
        apply(&s, dim(Zone::ALL.to_vec())).unwrap();
        let rgb = load(&s, "default").rgb.unwrap();
        assert_eq!(rgb.zones[&Zone::Front], Lighting::Off);
        assert_eq!(rgb.zones[&Zone::Logo].color(), Color::new(128, 128, 128));
        let red = Lighting::fixed(Color::new(255, 0, 0));
        apply(&s, set(&[(Zone::Logo, Some(red))])).unwrap();
        assert_eq!(
            load(&s, "default").rgb.unwrap().zones[&Zone::Logo].color(),
            Color::new(128, 0, 0)
        );
        let import = Edit::SetLighting {
            id: "default".into(),
            changes: vec![(Zone::Logo, Some(red))],
            base: base.clone(),
            keep_brightness: false,
        };
        apply(&s, import).unwrap();
        assert_eq!(load(&s, "default").rgb.unwrap().zones[&Zone::Logo], red);
        // Glissé : seule la dernière intensité des mêmes zones compte.
        assert!(dim(vec![Zone::Logo]).superseded_by(&dim(vec![Zone::Logo])));
        assert!(!dim(vec![Zone::Logo]).superseded_by(&dim(vec![Zone::Side])));
        assert!(!dim(vec![Zone::Logo]).superseded_by(&set(&[])));
    }

    #[test]
    fn dpi_is_customized_changed_and_given_back_to_the_mouse() {
        let (_t, s) = store();
        let id = || "default".to_owned();
        apply(&s, Edit::CustomizeDpi { id: id() }).unwrap();
        assert_eq!(load(&s, "default").dpi, Some(dpi::defaults()));
        let change = |change| Edit::ChangeDpi { id: id(), change };
        apply(&s, change(dpi::Change::Start(3))).unwrap();
        apply(&s, change(dpi::Change::Sniper(Some(400)))).unwrap();
        let d = load(&s, "default").dpi.unwrap();
        assert_eq!((d.start_stage, d.sniper), (Some(4), Some(400)));
        apply(&s, Edit::ClearDpi { id: id() }).unwrap();
        assert!(load(&s, "default").dpi.is_none());
        // Section devenue vide : supprimée.
        apply(&s, change(dpi::Change::Lift(Some(2)))).unwrap();
        apply(&s, change(dpi::Change::Lift(None))).unwrap();
        assert!(load(&s, "default").dpi.is_none());
    }

    #[test]
    fn export_then_import_renames_on_conflict() {
        let (t, s) = store();
        let file = t.0.join("export.toml");
        export(&s, "default", &file).unwrap();
        let report = import(&s, &file, false).unwrap();
        let [imported] = report.imported.as_slice() else {
            panic!("{report:?}")
        };
        assert!(imported.renamed);
        assert_ne!(imported.id.as_str(), "default");
        assert!(import(&s, &t.0.join("absent.toml"), false).is_err());
    }
}

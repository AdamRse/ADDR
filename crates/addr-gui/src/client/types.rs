//! Messages échangés entre l'interface et le client, et état publié.

use std::path::PathBuf;
use std::sync::Arc;

use addr_core::Loadout;
use addr_core::config::Config;
use addr_input::layout::Keymap;

use crate::edit::Edit;
use crate::settings::Setting;
use crate::tray::{TrayEvent, TrayLabels};

/// Demande de l'interface au client.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    /// Démarre le service utilisateur `addrd`.
    StartDaemon,
    /// Redémarre le service utilisateur `addrd` (le démarre s'il est arrêté).
    RestartDaemon,
    /// Arrête le service utilisateur `addrd`.
    StopDaemon,
    /// Rend un Loadout actif (identifiant).
    SelectLoadout(String),
    /// Modifie les fichiers des Loadouts.
    Edit(Edit),
    /// Importe un fichier choisi dans le dialogue natif.
    Import {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Importe un fichier dont l'humain a accepté les commandes (action `Exec`).
    ImportWithCommands(PathBuf),
    /// Choisit l'image de profil d'un Loadout dans le dialogue natif.
    ChooseImage {
        /// Loadout modifié.
        id: String,
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Exporte des Loadouts dans une archive `.addr` choisie dans le dialogue natif.
    Export {
        /// Loadouts exportés.
        ids: Vec<String>,
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Sauvegarde tous les Loadouts et réglages dans un fichier choisi dans le dialogue.
    Backup {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Remplace tous les Loadouts et réglages par une sauvegarde choisie dans le dialogue.
    Restore {
        /// Titre du dialogue (traduit).
        title: String,
    },
    /// Ajoute à ce Loadout une règle pour la prochaine fenêtre activée (hors ADDR).
    CaptureWindow(String),
    /// Abandonne la capture en cours.
    CancelCapture,
    /// Modifie un réglage global (`config.toml`).
    SetSetting(Setting),
    /// Enregistre dans la mémoire de la souris les couleurs de ce Loadout (par le démon).
    SaveLighting(String),
    /// Active ou coupe le démarrage du démon à l'ouverture de session.
    SetAutostart(bool),
    /// Publie l'icône de la zone de notification avec ces textes, ou la retire (`None`).
    SetTray(Option<TrayLabels>),
}

/// Erreur à afficher (le texte est rédigé et traduit côté Slint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Démarrage du démon raté.
    StartDaemon,
    /// Choix du Loadout raté.
    SelectLoadout,
    /// Lecture des Loadouts ratée.
    ReadLoadouts,
    /// Modification refusée ou ratée.
    Edit,
    /// Import raté.
    Import,
    /// Export raté.
    Export,
    /// Dialogue de fichier indisponible.
    FileDialog,
    /// Réglage non enregistré.
    Settings,
    /// Sauvegarde ratée.
    Backup,
    /// Restauration refusée ou ratée.
    Restore,
    /// Couleurs non enregistrées dans la souris.
    SaveLighting,
    /// Redémarrage du démon raté.
    RestartDaemon,
    /// Arrêt du démon raté.
    StopDaemon,
}

/// Information à afficher (succès).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Notice {
    /// Loadout importé (nom final, renommé pour éviter un doublon).
    Imported {
        /// Nom final.
        name: String,
        /// Vrai si le nom a été changé (« Nom (2) »).
        renamed: bool,
    },
    /// Export ckb-next ou iCue importé.
    ImportedForeign {
        /// Logiciel d'origine (« ckb-next »).
        source: String,
        /// Noms finaux des Loadouts créés.
        names: Vec<String>,
        /// Éléments ignorés ou à vérifier.
        warnings: Vec<String>,
    },
    /// Export écrit (chemin).
    Exported(String),
    /// Règle ajoutée par la capture (classe).
    Captured(String),
    /// Sauvegarde écrite.
    BackedUp {
        /// Fichier écrit.
        path: String,
        /// Loadouts illisibles, non sauvegardés.
        skipped: Vec<String>,
    },
    /// Sauvegarde restaurée ; l'état d'avant est copié dans ce fichier.
    Restored(String),
    /// Couleurs enregistrées dans la souris.
    LightingSaved,
    /// Démon redémarré : un nouveau processus a pris le nom D-Bus.
    DaemonRestarted,
}

/// Un Loadout du dossier, lisible ou non.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadoutEntry {
    /// Identifiant (nom du fichier).
    pub id: String,
    /// Contenu, ou le message d'erreur qui empêche de le lire.
    pub loadout: Result<Loadout, String>,
    /// Image de profil décodée (`None` : image par défaut).
    pub image: Option<crate::picture::Pixels>,
}

impl LoadoutEntry {
    /// Nom affiché (l'identifiant si le fichier est illisible).
    pub fn name(&self) -> &str {
        match &self.loadout {
            Ok(l) => &l.name,
            Err(_) => &self.id,
        }
    }
}

/// Ordre des listes de l'interface : `default` en tête, favoris, puis les autres (fichiers illisibles
/// compris) ; dans chaque groupe, par nom sans tenir compte de la casse.
pub fn display_order(loadouts: &mut [LoadoutEntry]) {
    loadouts.sort_by_cached_key(|e| {
        let group = match &e.loadout {
            _ if e.id == "default" => 0,
            Ok(l) if l.favorite => 1,
            _ => 2,
        };
        (group, e.name().to_lowercase(), e.id.clone())
    });
}

/// État complet à afficher.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Bus de session joignable.
    pub bus_available: bool,
    /// Démon présent sur le bus.
    pub daemon_running: bool,
    /// Souris branchée (connu seulement avec le démon).
    pub mouse_connected: bool,
    /// Boutons non remappables sur la souris branchée (identifiants).
    pub fixed_buttons: Vec<String>,
    /// Couleurs enregistrées dans la souris branchée (`None` : inconnues ou illisibles).
    pub mouse_lighting: Option<addr_core::RgbSettings>,
    /// Identifiant du Loadout actif.
    pub active: String,
    /// Tous les Loadouts du dossier, dans l'ordre d'affichage ([`display_order`]).
    pub loadouts: Vec<LoadoutEntry>,
    /// Classe de la fenêtre active (vide = inconnue ou bureau).
    pub window_class: String,
    /// Backend de détection de fenêtre (vide = aucun).
    pub window_backend: String,
    /// Version du démon (vide si absent).
    pub version: String,
    /// Interface périmée : ADDR a été mis à jour depuis son lancement (à relancer).
    pub gui_outdated: bool,
}

/// Layout clavier actif, compilé.
#[derive(Debug, Clone)]
pub struct LayoutInfo {
    /// Traductions keycode ↔ libellé ↔ caractère.
    pub keymap: Arc<Keymap>,
    /// Origine (« KDE Plasma », « réglage manuel »…).
    pub source: String,
}

/// Message du client vers l'interface.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Update {
    /// Nouvel état.
    State(Snapshot),
    /// Démarrage du démon en cours (vrai) ou terminé (faux).
    Starting(bool),
    /// Redémarrage du démon en cours (vrai) ou terminé (faux).
    Restarting(bool),
    /// Arrêt du démon en cours (vrai) ou terminé (faux).
    Stopping(bool),
    /// Erreur et son détail technique.
    Error(ErrorKind, String),
    /// Succès à signaler.
    Notice(Notice),
    /// Nouveau Loadout créé (à sélectionner dans la page).
    Created(String),
    /// Le fichier à importer lance des commandes : à confirmer, sans rien écrire avant.
    ConfirmCommands {
        /// Fichier choisi (réimporté par [`Command::ImportWithCommands`]).
        path: PathBuf,
        /// Commandes, une par ligne (« side_3 : obs --startreplaybuffer »).
        commands: Vec<String>,
    },
    /// Capture de fenêtre en cours (vrai) ou terminée (faux).
    Capturing(bool),
    /// Layout clavier (au démarrage et à chaque changement).
    Layout(LayoutInfo),
    /// Réglages globaux (à chaque modification de `config.toml`).
    Config(Box<Config>),
    /// Préférence clair/sombre du bureau (vrai = sombre), au démarrage et à chaque changement.
    ColorScheme(bool),
    /// Démarrage du démon à l'ouverture de session (`None` : inconnu).
    Autostart(Option<bool>),
    /// Icône de la zone de notification publiée (vrai) ou absente.
    TrayActive(bool),
    /// Action demandée depuis l'icône ou par une seconde instance.
    Window(TrayEvent),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_then_others_by_name() {
        let entry = |id: &str, name: &str, favorite: bool| {
            let mut l = Loadout::new(name);
            l.favorite = favorite;
            LoadoutEntry {
                id: id.into(),
                loadout: Ok(l),
                image: None,
            }
        };
        let mut list = vec![
            entry("default", "Défaut", false),
            LoadoutEntry {
                id: "broken".into(),
                loadout: Err("x".into()),
                image: None,
            },
            entry("zz", "zz", true),
            entry("b", "B", true),
            entry("a", "a", false),
            entry("c", "C", false),
            entry("aa", "AA", true),
        ];
        display_order(&mut list);
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["default", "aa", "b", "zz", "a", "broken", "c"]);
    }

    #[test]
    fn unreadable_entry_is_named_by_its_id() {
        let ok = LoadoutEntry {
            id: "cs2".into(),
            loadout: Ok(Loadout::new("Counter-Strike 2")),
            image: None,
        };
        let broken = LoadoutEntry {
            id: "broken".into(),
            loadout: Err("illisible".into()),
            image: None,
        };
        assert_eq!(ok.name(), "Counter-Strike 2");
        assert_eq!(broken.name(), "broken");
    }
}

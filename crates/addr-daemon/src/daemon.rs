//! État du démon : Loadout actif, souris branchée, fenêtre active, application.
//!
//! Aucune I/O asynchrone ici : les événements (udev, D-Bus, signaux) appellent ces méthodes.
//!
//! Deux Loadouts sont suivis :
//! - le Loadout **de base**, choisi à la main (`config.toml`), qui revient quand on quitte
//!   la fenêtre d'un jeu ;
//! - le Loadout **actif**, appliqué à la souris : celui de la fenêtre active si une règle
//!   la reconnaît, sinon celui de base. Il n'est jamais écrit sur disque (aucune écriture
//!   à chaque changement de fenêtre).
//!
//! Un choix manuel pendant qu'une règle s'applique (bouton `loadout_next`…) est temporaire :
//! il dure jusqu'au prochain changement de fenêtre.

use addr_core::{LoadoutId, Store, StoreError, WindowInfo, WindowRules};
use addr_device::sysfs::DetectedDevice;

use crate::apply::Applier;
use crate::presence::{Presence, Transition};
use crate::remap::Request;

/// Erreur renvoyée aux clients D-Bus.
#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    /// Identifiant mal formé ou Loadout inconnu.
    #[error("{0}")]
    InvalidLoadout(String),
    /// Fichiers illisibles ou invalides.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// La souris a refusé ou n'a pas répondu.
    #[error("souris : {0:#}")]
    Device(anyhow::Error),
}

/// Cœur du démon.
pub struct Daemon {
    store: Store,
    /// Choisi à la main, enregistré dans `config.toml`.
    base: LoadoutId,
    /// Appliqué à la souris.
    active: LoadoutId,
    /// Dernière fenêtre active signalée.
    window: WindowInfo,
    /// Vrai si une règle reconnaît la fenêtre active.
    window_matched: bool,
    /// Règles de tous les Loadouts, relues au chargement et à chaque `reload`.
    rules: WindowRules,
    presence: Presence,
    device: Option<DetectedDevice>,
    attached: bool,
    applier: Box<dyn Applier>,
}

impl Daemon {
    /// Crée le démon sur ce stockage. Le Loadout actif est lu dans `config.toml`.
    pub fn new(store: Store, applier: Box<dyn Applier>) -> Result<Self, DaemonError> {
        let base = store.active()?;
        let rules = store.window_rules()?;
        Ok(Self {
            store,
            active: base.clone(),
            base,
            window: WindowInfo::default(),
            window_matched: false,
            rules,
            presence: Presence::default(),
            device: None,
            attached: false,
            applier,
        })
    }

    /// Identifiant du Loadout actif.
    pub fn active(&self) -> &LoadoutId {
        &self.active
    }

    /// Dernière fenêtre active signalée (vide si inconnue).
    pub fn window(&self) -> &WindowInfo {
        &self.window
    }

    /// Vrai si la souris est branchée et prête.
    pub fn connected(&self) -> bool {
        self.presence.connected()
    }

    /// Boutons non remappables sur la souris branchée (identifiants), vide si aucune.
    pub fn fixed_buttons(&self) -> Vec<String> {
        self.device
            .as_ref()
            .map(|d| {
                crate::apply::fixed_buttons(&d.model)
                    .iter()
                    .map(|b| b.id().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Prend en compte une relecture de sysfs (`ready` = souris prête, ou `None`).
    /// Renvoie `true` si l'état « branchée » a changé.
    pub fn on_scan(&mut self, ready: Option<DetectedDevice>) -> bool {
        let key = ready.as_ref().map(device_key);
        let transition = self.presence.update(key.as_deref());
        match transition {
            Transition::None => return false,
            Transition::Disconnected => {
                log::info!("souris débranchée");
                self.release();
            }
            Transition::Connected | Transition::Replaced => {
                if transition == Transition::Replaced {
                    self.release();
                }
                log::info!("souris branchée ({})", key.unwrap_or_default());
                self.device = ready;
                if let Err(e) = self.apply_active() {
                    log::error!("{e}");
                }
            }
        }
        transition != Transition::Replaced
    }

    /// Choix manuel du Loadout : enregistré comme Loadout de base et appliqué. Si une règle
    /// de fenêtre s'applique, le choix est seulement temporaire (jusqu'au changement de fenêtre).
    pub fn set_active(&mut self, id: &str) -> Result<(), DaemonError> {
        let id: LoadoutId = id
            .parse()
            .map_err(|e| DaemonError::InvalidLoadout(format!("{e}")))?;
        if !self.store.exists(&id) {
            return Err(DaemonError::InvalidLoadout(format!(
                "Loadout « {id} » introuvable"
            )));
        }
        // Valide le fichier avant de l'enregistrer comme actif.
        self.store.load(&id)?;
        if self.window_matched {
            log::info!("Loadout {id} jusqu'au prochain changement de fenêtre");
        } else {
            self.store.set_active(&id)?;
            self.base = id.clone();
        }
        self.active = id;
        self.apply_active()
    }

    /// Nouvelle fenêtre active : applique le Loadout dont une règle la reconnaît, sinon
    /// celui de base. Rien n'est fait si la fenêtre ou le Loadout ne change pas.
    pub fn on_window(&mut self, window: WindowInfo) -> Result<(), DaemonError> {
        if window == self.window {
            return Ok(());
        }
        log::debug!("fenêtre active : {} / {}", window.class, window.name);
        self.window = window;
        let target = self.target();
        if target == self.active {
            return Ok(());
        }
        log::info!("Loadout {target} (fenêtre {})", self.window.class);
        self.active = target;
        self.apply_active()
    }

    /// Relit les fichiers (Loadout de base, règles) et réapplique le Loadout voulu.
    /// Un choix temporaire est abandonné.
    pub fn reload(&mut self) -> Result<(), DaemonError> {
        self.base = self.store.active()?;
        self.rules = self.store.window_rules()?;
        self.active = self.target();
        self.apply_active()
    }

    /// Loadout voulu pour la fenêtre active (met à jour `window_matched`).
    fn target(&mut self) -> LoadoutId {
        let matched = self.rules.resolve(&self.window).cloned();
        self.window_matched = matched.is_some();
        matched.unwrap_or_else(|| self.base.clone())
    }

    /// Exécute une requête émise par un bouton : changement de Loadout (traité ici) ou
    /// commande matérielle (transmise à l'applicateur).
    pub fn handle_request(&mut self, request: &Request) -> Result<(), DaemonError> {
        let target = match request {
            Request::LoadoutSet(id) => id.clone(),
            Request::LoadoutNext => self.neighbour(1)?,
            Request::LoadoutPrev => self.neighbour(-1)?,
            other => {
                if self.attached {
                    self.applier.request(other).map_err(DaemonError::Device)?;
                }
                return Ok(());
            }
        };
        if target == self.active {
            return Ok(());
        }
        self.set_active(target.as_str())
    }

    /// Loadout voisin de l'actif dans l'ordre des identifiants (en boucle).
    fn neighbour(&self, step: isize) -> Result<LoadoutId, DaemonError> {
        let ids = self.store.ids()?;
        let Some(pos) = ids.iter().position(|i| *i == self.active) else {
            return Ok(self.active.clone());
        };
        let len = ids.len().cast_signed();
        let next = (pos.cast_signed() + step).rem_euclid(len).cast_unsigned();
        Ok(ids
            .get(next)
            .cloned()
            .unwrap_or_else(|| self.active.clone()))
    }

    /// Libère la souris (arrêt du démon).
    pub fn shutdown(&mut self) {
        self.release();
    }

    /// Applique le Loadout actif si la souris est branchée (en l'attachant si besoin).
    fn apply_active(&mut self) -> Result<(), DaemonError> {
        let Some(device) = &self.device else {
            log::info!("Loadout actif : {} (souris absente)", self.active);
            return Ok(());
        };
        let loadout = self.store.load(&self.active)?;
        let polling = self.store.read_config()?.polling_rate;
        if !self.attached {
            self.applier.attach(device).map_err(DaemonError::Device)?;
            self.attached = true;
        }
        match self.applier.set_polling_rate(polling) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            // Sans conséquence pour le reste : le Loadout est appliqué quand même.
            Err(e) => log::warn!("polling rate : {e:#}"),
        }
        self.applier
            .apply(&self.active, &loadout)
            .map_err(DaemonError::Device)
    }

    fn release(&mut self) {
        if std::mem::take(&mut self.attached) {
            self.applier.detach();
        }
        self.device = None;
    }
}

/// Clé qui identifie un branchement : bus/numéro USB (change à chaque rebranchement) + série.
fn device_key(d: &DetectedDevice) -> String {
    format!("{} {}", d.usb.bus_dev, d.usb.serial)
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::{Loadout, PollingRate};
    use addr_device::sysfs::UsbInfo;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    /// Applicateur factice qui note les appels.
    #[derive(Clone, Default)]
    struct Recorder {
        calls: Arc<Mutex<Vec<String>>>,
        fail_attach: Arc<Mutex<bool>>,
        polling_done: Arc<Mutex<bool>>,
    }

    impl Recorder {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.lock().unwrap())
        }
    }

    impl Applier for Recorder {
        fn attach(&mut self, d: &DetectedDevice) -> anyhow::Result<()> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("attach {}", d.usb.bus_dev));
            if *self.fail_attach.lock().unwrap() {
                anyhow::bail!("accès refusé");
            }
            Ok(())
        }
        fn set_polling_rate(&mut self, rate: Option<PollingRate>) -> anyhow::Result<bool> {
            let Some(rate) = rate else { return Ok(false) };
            self.calls.lock().unwrap().push(format!("polling {rate}"));
            // Première fois : la souris « se reconnecte ».
            Ok(!std::mem::replace(
                &mut *self.polling_done.lock().unwrap(),
                true,
            ))
        }
        fn apply(&mut self, id: &LoadoutId, _: &Loadout) -> anyhow::Result<()> {
            self.calls.lock().unwrap().push(format!("apply {id}"));
            Ok(())
        }
        fn request(&mut self, r: &Request) -> anyhow::Result<()> {
            self.calls.lock().unwrap().push(format!("request {r:?}"));
            Ok(())
        }
        fn detach(&mut self) {
            self.calls.lock().unwrap().push("detach".into());
        }
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("addrd-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn mouse(bus_dev: &str) -> DetectedDevice {
        DetectedDevice {
            model: addr_device::SCIMITAR_RGB_ELITE,
            usb: UsbInfo {
                bus_dev: bus_dev.into(),
                serial: "S".into(),
                ..UsbInfo::default()
            },
            hidraw: Vec::new(),
        }
    }

    fn daemon(tag: &str) -> (TempDir, Daemon, Recorder) {
        let dir = TempDir::new(tag);
        let store = Store::open(&dir.0).unwrap();
        store.create("Counter-Strike 2").unwrap();
        let rec = Recorder::default();
        let d = Daemon::new(store, Box::new(rec.clone())).unwrap();
        (dir, d, rec)
    }

    #[test]
    fn applies_on_plug_and_releases_on_unplug() {
        let (_dir, mut d, rec) = daemon("plug");
        assert!(!d.on_scan(None));
        assert!(d.on_scan(Some(mouse("001:004"))));
        assert!(d.connected());
        assert_eq!(rec.take(), ["attach 001:004", "apply default"]);
        // Rafale d'événements pour la même souris : rien de plus.
        assert!(!d.on_scan(Some(mouse("001:004"))));
        assert!(rec.take().is_empty());
        assert!(d.on_scan(None));
        assert!(!d.connected());
        assert_eq!(rec.take(), ["detach"]);
    }

    #[test]
    fn replug_without_seen_unplug_reattaches() {
        let (_dir, mut d, rec) = daemon("replug");
        d.on_scan(Some(mouse("001:004")));
        rec.take();
        assert!(!d.on_scan(Some(mouse("001:009"))));
        assert_eq!(rec.take(), ["detach", "attach 001:009", "apply default"]);
    }

    #[test]
    fn set_active_persists_and_applies() {
        let (dir, mut d, rec) = daemon("active");
        // Souris absente : enregistré, rien appliqué.
        d.set_active("counter-strike-2").unwrap();
        assert!(rec.take().is_empty());
        assert_eq!(d.active().as_str(), "counter-strike-2");
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.active().unwrap().as_str(), "counter-strike-2");
        // Branchement : c'est le Loadout actif qui est appliqué.
        d.on_scan(Some(mouse("001:004")));
        assert_eq!(rec.take(), ["attach 001:004", "apply counter-strike-2"]);
        d.set_active("default").unwrap();
        assert_eq!(rec.take(), ["apply default"]);
    }

    #[test]
    fn set_active_rejects_unknown_or_invalid() {
        let (dir, mut d, _rec) = daemon("invalid");
        assert!(matches!(
            d.set_active("nope"),
            Err(DaemonError::InvalidLoadout(_))
        ));
        assert!(matches!(
            d.set_active("../x"),
            Err(DaemonError::InvalidLoadout(_))
        ));
        let broken = dir.0.join("loadouts/broken.toml");
        std::fs::write(&broken, "schema_version = 1\nname = 3\n").unwrap();
        assert!(matches!(d.set_active("broken"), Err(DaemonError::Store(_))));
        assert_eq!(d.active().as_str(), "default");
    }

    #[test]
    fn reload_reads_config_written_by_others() {
        let (dir, mut d, rec) = daemon("reload");
        d.on_scan(Some(mouse("001:004")));
        rec.take();
        Store::open(&dir.0)
            .unwrap()
            .set_active(&"counter-strike-2".parse().unwrap())
            .unwrap();
        d.reload().unwrap();
        assert_eq!(rec.take(), ["apply counter-strike-2"]);
    }

    #[test]
    fn loadout_requests_cycle_in_id_order() {
        let (dir, mut d, rec) = daemon("cycle");
        Store::open(&dir.0).unwrap().create("Apex").unwrap();
        d.on_scan(Some(mouse("001:004")));
        rec.take();
        // Ordre : apex, counter-strike-2, default.
        d.handle_request(&Request::LoadoutNext).unwrap();
        assert_eq!(d.active().as_str(), "apex");
        d.handle_request(&Request::LoadoutPrev).unwrap();
        assert_eq!(d.active().as_str(), "default");
        d.handle_request(&Request::LoadoutSet("counter-strike-2".parse().unwrap()))
            .unwrap();
        assert_eq!(
            rec.take(),
            ["apply apex", "apply default", "apply counter-strike-2"]
        );
        // Requête matérielle : transmise à l'applicateur.
        d.handle_request(&Request::DpiUp).unwrap();
        assert_eq!(rec.take(), ["request DpiUp"]);
    }

    #[test]
    fn polling_rate_change_defers_the_loadout_to_the_reconnection() {
        let (dir, mut d, rec) = daemon("polling");
        Store::open(&dir.0)
            .unwrap()
            .set_polling_rate(Some(PollingRate::Hz500))
            .unwrap();
        d.on_scan(Some(mouse("001:004")));
        assert_eq!(rec.take(), ["attach 001:004", "polling 500 Hz"]);
        // La souris revient sous un autre numéro : polling déjà bon, Loadout appliqué.
        d.on_scan(None);
        d.on_scan(Some(mouse("001:005")));
        assert_eq!(
            rec.take(),
            [
                "detach",
                "attach 001:005",
                "polling 500 Hz",
                "apply default"
            ]
        );
    }

    fn win(class: &str) -> WindowInfo {
        WindowInfo {
            class: class.into(),
            name: String::new(),
        }
    }

    /// Ajoute la règle `class` (exacte) au Loadout `id`.
    fn add_rule(dir: &TempDir, id: &str, class: &str) {
        let store = Store::open(&dir.0).unwrap();
        let id: LoadoutId = id.parse().unwrap();
        let mut l = store.load(&id).unwrap();
        l.window_classes.push(addr_core::WindowRule::exact(class));
        store.save(&id, &l).unwrap();
    }

    #[test]
    fn window_rules_switch_and_fall_back_to_the_base() {
        let (dir, mut d, rec) = daemon("window");
        Store::open(&dir.0).unwrap().create("Bureau").unwrap();
        add_rule(&dir, "counter-strike-2", "cs2");
        d.reload().unwrap();
        d.set_active("bureau").unwrap();
        d.on_scan(Some(mouse("001:004")));
        rec.take();

        d.on_window(win("cs2")).unwrap();
        assert_eq!(d.active().as_str(), "counter-strike-2");
        // Même fenêtre ou fenêtre sans règle mais même Loadout : rien n'est réappliqué.
        d.on_window(win("cs2")).unwrap();
        assert_eq!(rec.take(), ["apply counter-strike-2"]);

        // On quitte le jeu : retour au Loadout choisi à la main, jamais écrit par les règles.
        d.on_window(win("firefox")).unwrap();
        d.on_window(win("konsole")).unwrap();
        assert_eq!(d.active().as_str(), "bureau");
        assert_eq!(rec.take(), ["apply bureau"]);
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.active().unwrap().as_str(), "bureau");

        // Bureau vide (aucune fenêtre) : Loadout de base.
        d.on_window(win("cs2")).unwrap();
        d.on_window(WindowInfo::default()).unwrap();
        assert_eq!(rec.take(), ["apply counter-strike-2", "apply bureau"]);
    }

    #[test]
    fn manual_choice_in_a_matched_window_is_temporary() {
        let (dir, mut d, rec) = daemon("override");
        add_rule(&dir, "counter-strike-2", "cs2");
        d.reload().unwrap();
        d.on_scan(Some(mouse("001:004")));
        d.on_window(win("cs2")).unwrap();
        rec.take();

        // Bouton « Loadout suivant » en jeu : appliqué, mais pas enregistré.
        d.handle_request(&Request::LoadoutNext).unwrap();
        assert_eq!(d.active().as_str(), "default");
        let store = Store::open(&dir.0).unwrap();
        assert_eq!(store.active().unwrap().as_str(), "default");
        d.handle_request(&Request::LoadoutPrev).unwrap();
        assert_eq!(d.active().as_str(), "counter-strike-2");
        assert_eq!(store.active().unwrap().as_str(), "default");
        // Choix manuel hors jeu : devient le Loadout de base.
        d.on_window(win("firefox")).unwrap();
        d.set_active("counter-strike-2").unwrap();
        assert_eq!(store.active().unwrap().as_str(), "counter-strike-2");
        assert_eq!(
            rec.take(),
            [
                "apply default",
                "apply counter-strike-2",
                "apply default",
                "apply counter-strike-2"
            ]
        );
    }

    #[test]
    fn reload_picks_up_new_rules_for_the_current_window() {
        let (dir, mut d, rec) = daemon("rules-reload");
        d.on_scan(Some(mouse("001:004")));
        d.on_window(win("steam_app_730")).unwrap();
        assert_eq!(d.active().as_str(), "default");
        rec.take();
        add_rule(&dir, "counter-strike-2", "STEAM_APP_730");
        d.reload().unwrap();
        assert_eq!(d.active().as_str(), "counter-strike-2");
        assert_eq!(rec.take(), ["apply counter-strike-2"]);
        // Souris absente : la fenêtre change quand même le Loadout actif.
        d.on_scan(None);
        d.on_window(win("firefox")).unwrap();
        assert_eq!(d.active().as_str(), "default");
        assert_eq!(rec.take(), ["detach"]);
    }

    #[test]
    fn failed_attach_is_retried_on_reload() {
        let (_dir, mut d, rec) = daemon("retry");
        *rec.fail_attach.lock().unwrap() = true;
        d.on_scan(Some(mouse("001:004")));
        assert_eq!(rec.take(), ["attach 001:004"]);
        *rec.fail_attach.lock().unwrap() = false;
        d.reload().unwrap();
        assert_eq!(rec.take(), ["attach 001:004", "apply default"]);
        d.shutdown();
        assert_eq!(rec.take(), ["detach"]);
    }
}

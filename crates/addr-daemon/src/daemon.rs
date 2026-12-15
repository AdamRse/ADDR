//! État du démon : Loadout actif, souris branchée, fenêtre active, application.
//!
//! Aucune I/O asynchrone ici : les événements (udev, D-Bus, signaux) appellent ces méthodes.
//!
//! Deux Loadouts sont suivis :
//! - le Loadout **de base**, choisi à la main (`config.toml`), qui revient quand on quitte
//!   la fenêtre d'un jeu ; si un Loadout de repli est réglé (`fallback_loadout`), c'est lui
//!   qui devient le Loadout de base en quittant le jeu (enregistré une fois, pas à chaque
//!   fenêtre) ;
//! - le Loadout **actif**, appliqué à la souris : celui de la fenêtre active si une règle
//!   la reconnaît, sinon celui de base. Il n'est jamais écrit sur disque.
//!
//! Un choix manuel pendant qu'une règle s'applique (bouton `loadout_next`…) est temporaire :
//! il dure jusqu'au prochain changement de fenêtre.
//!
//! Éclairage : un Loadout sans couleurs reçoit celles enregistrées dans la souris, lues à
//! l'attachement et à chaque `reload` (blanc si illisibles, cf. `RgbSettings::resolve`).

use std::collections::HashMap;

use addr_core::{LoadoutId, RgbSettings, Store, StoreError, WindowInfo, WindowRules};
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
    /// Aucune souris branchée.
    #[error("souris absente")]
    NoMouse,
    /// Opération impossible sur la souris branchée.
    #[error("non pris en charge par cette souris")]
    Unsupported,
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
    /// Noms des Loadouts lisibles (notifications), relus avec les règles.
    names: HashMap<LoadoutId, String>,
    /// Loadout de repli (`fallback_loadout`), relu avec les règles.
    fallback: Option<LoadoutId>,
    /// Réglage `notifications`, relu avec les règles.
    notifications: bool,
    presence: Presence,
    device: Option<DetectedDevice>,
    attached: bool,
    /// Couleurs enregistrées dans la souris attachée (`None` : inconnues).
    mouse_rgb: Option<RgbSettings>,
    applier: Box<dyn Applier>,
}

impl Daemon {
    /// Crée le démon sur ce stockage. Le Loadout actif est lu dans `config.toml`.
    pub fn new(store: Store, applier: Box<dyn Applier>) -> Result<Self, DaemonError> {
        let base = store.active()?;
        let mut daemon = Self {
            store,
            active: base.clone(),
            base,
            window: WindowInfo::default(),
            window_matched: false,
            rules: WindowRules::default(),
            names: HashMap::new(),
            fallback: None,
            notifications: false,
            presence: Presence::default(),
            device: None,
            attached: false,
            mouse_rgb: None,
            applier,
        };
        daemon.read_files()?;
        Ok(daemon)
    }

    /// Relit ce qui sert au changement de fenêtre (règles, noms, repli, notifications), pour
    /// ne lire aucun fichier au changement de fenêtre (D51).
    fn read_files(&mut self) -> Result<(), DaemonError> {
        let entries = self.store.list()?;
        self.names = entries
            .iter()
            .filter_map(|e| Some((e.id.parse().ok()?, e.loadout.as_ref().ok()?.name.clone())))
            .collect();
        self.rules = WindowRules::new(
            entries
                .into_iter()
                .filter_map(|e| Some((e.id.parse().ok()?, e.loadout.ok()?.window_classes)))
                .collect(),
        );
        let config = self.store.read_config()?;
        self.fallback = config
            .fallback_loadout
            .filter(|id| self.names.contains_key(id));
        self.notifications = config.notifications;
        Ok(())
    }

    /// Vrai si une bulle doit signaler les changements de Loadout dus à la fenêtre.
    pub fn notifies(&self) -> bool {
        self.notifications
    }

    /// Nom du Loadout actif (son identifiant si le nom est inconnu).
    pub fn active_name(&self) -> &str {
        self.names
            .get(&self.active)
            .map_or(self.active.as_str(), String::as_str)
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
                d.model
                    .fixed_buttons
                    .iter()
                    .map(|b| b.id().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Couleurs enregistrées dans la souris branchée, `None` si inconnues (souris absente
    /// ou modèle qui ne les expose pas).
    pub fn mouse_lighting(&self) -> Option<&RgbSettings> {
        self.mouse_rgb.as_ref()
    }

    /// Enregistre dans la mémoire de la souris les couleurs du Loadout `id` (celles qu'il
    /// affiche), puis réapplique le Loadout actif : ceux sans couleurs prennent les nouvelles.
    pub fn save_lighting(&mut self, id: &str) -> Result<(), DaemonError> {
        let id: LoadoutId = id
            .parse()
            .map_err(|e| DaemonError::InvalidLoadout(format!("{e}")))?;
        let loadout = self.store.load(&id)?;
        if !self.attached {
            return Err(DaemonError::NoMouse);
        }
        let rgb = RgbSettings::resolve(loadout.rgb.as_ref(), self.mouse_rgb.as_ref());
        if !self
            .applier
            .save_lighting(&rgb)
            .map_err(DaemonError::Device)?
        {
            return Err(DaemonError::Unsupported);
        }
        self.read_mouse_lighting();
        self.apply_active()
    }

    /// Relit les couleurs enregistrées dans la souris attachée.
    fn read_mouse_lighting(&mut self) {
        self.mouse_rgb = match self.applier.stored_lighting() {
            Ok(rgb) => rgb,
            Err(e) => {
                log::warn!("couleurs enregistrées illisibles : {e:#}");
                None
            }
        };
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
    /// celui de base (le repli, s'il est réglé, en quittant une fenêtre à règle). Rien n'est
    /// fait si la fenêtre ou le Loadout ne change pas. Renvoie `true` si le Loadout a changé.
    pub fn on_window(&mut self, window: WindowInfo) -> Result<bool, DaemonError> {
        if window == self.window {
            return Ok(false);
        }
        log::debug!("fenêtre active : {} / {}", window.class, window.name);
        self.window = window;
        let was_matched = self.window_matched;
        let mut target = self.target();
        if was_matched
            && !self.window_matched
            && let Some(fallback) = self.fallback.clone()
        {
            self.use_fallback(&fallback);
            target = fallback;
        }
        if target == self.active {
            return Ok(false);
        }
        log::info!("Loadout {target} (fenêtre {})", self.window.class);
        self.active = target;
        self.apply_active().map(|()| true)
    }

    /// Le repli devient le Loadout de base (enregistré seulement s'il change).
    fn use_fallback(&mut self, fallback: &LoadoutId) {
        if *fallback == self.base {
            return;
        }
        match self.store.set_active(fallback) {
            Ok(()) => self.base = fallback.clone(),
            Err(e) => log::warn!("Loadout de repli {fallback} : {e}"),
        }
    }

    /// Relit les fichiers (Loadout de base, règles) et réapplique le Loadout voulu.
    /// Un choix temporaire est abandonné.
    pub fn reload(&mut self) -> Result<(), DaemonError> {
        self.base = self.store.active()?;
        self.read_files()?;
        self.active = self.target();
        // Une autre application (CLI) a pu les changer.
        if self.attached {
            self.read_mouse_lighting();
        }
        self.apply_active()
    }

    /// Loadout voulu pour la fenêtre active (met à jour `window_matched`).
    fn target(&mut self) -> LoadoutId {
        let matched = self.rules.resolve(&self.window).cloned();
        self.window_matched = matched.is_some();
        matched.unwrap_or_else(|| self.base.clone())
    }

    /// Exécute une requête émise par un bouton : changement de Loadout ou lancement d'une
    /// commande (traités ici), ou commande matérielle (transmise à l'applicateur).
    pub fn handle_request(&mut self, request: &Request) -> Result<(), DaemonError> {
        let target = match request {
            Request::LoadoutSet(id) => id.clone(),
            Request::LoadoutNext => self.neighbour(1)?,
            Request::LoadoutPrev => self.neighbour(-1)?,
            Request::Exec(cmd) => {
                crate::exec::launch(cmd);
                return Ok(());
            }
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

    /// Sortie de veille : la souris a été réinitialisée sans être débranchée (état actif
    /// perdu, mêmes nœuds). Elle est libérée puis rattachée, et le Loadout actif réappliqué.
    pub fn on_resume(&mut self) {
        if !std::mem::take(&mut self.attached) {
            return;
        }
        log::info!("sortie de veille : Loadout réappliqué");
        self.applier.detach();
        if let Err(e) = self.apply_active() {
            log::error!("{e}");
        }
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
        let mut loadout = self.store.load(&self.active)?;
        let polling = self.store.read_config()?.polling_rate;
        if !self.attached {
            self.applier.attach(device).map_err(DaemonError::Device)?;
            self.attached = true;
            self.read_mouse_lighting();
        }
        // Couleurs toujours fixées : celles du Loadout, sinon celles de la souris.
        loadout.rgb = Some(RgbSettings::resolve(
            loadout.rgb.as_ref(),
            self.mouse_rgb.as_ref(),
        ));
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
        self.mouse_rgb = None;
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
        /// Couleurs enregistrées dans la souris factice (`None` : modèle sans lecture).
        stored: Arc<Mutex<Option<RgbSettings>>>,
        /// Éclairage du dernier Loadout appliqué.
        shown: Arc<Mutex<Option<RgbSettings>>>,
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
        fn apply(&mut self, id: &LoadoutId, l: &Loadout) -> anyhow::Result<()> {
            self.calls.lock().unwrap().push(format!("apply {id}"));
            *self.shown.lock().unwrap() = l.rgb.clone();
            Ok(())
        }
        fn stored_lighting(&mut self) -> anyhow::Result<Option<RgbSettings>> {
            Ok(self.stored.lock().unwrap().clone())
        }
        fn save_lighting(&mut self, rgb: &RgbSettings) -> anyhow::Result<bool> {
            let mut stored = self.stored.lock().unwrap();
            if stored.is_none() {
                return Ok(false);
            }
            *stored = Some(rgb.clone());
            Ok(true)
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
    fn loadouts_without_colors_show_and_follow_the_mouse_colors() {
        use addr_core::{Color, Zone};
        let (dir, mut d, rec) = daemon("rgb");
        let red = RgbSettings::fixed([(Zone::Front, Color::new(255, 0, 0))]);
        let blue = RgbSettings::fixed([(Zone::Logo, Color::new(0, 0, 255))]);
        *rec.stored.lock().unwrap() = Some(red.clone());
        assert!(matches!(
            d.save_lighting("default"),
            Err(DaemonError::NoMouse)
        ));
        d.on_scan(Some(mouse("001:004")));
        assert_eq!(d.mouse_lighting(), Some(&red));
        assert_eq!(*rec.shown.lock().unwrap(), Some(red.clone()));
        // Le Loadout « cs » a ses couleurs : enregistrées, elles deviennent celles de la
        // souris, donc aussi celles du Loadout actif sans couleurs.
        let store = Store::open(&dir.0).unwrap();
        let mut cs = store.load(&"counter-strike-2".parse().unwrap()).unwrap();
        cs.rgb = Some(blue.clone());
        store
            .save(&"counter-strike-2".parse().unwrap(), &cs)
            .unwrap();
        d.save_lighting("counter-strike-2").unwrap();
        assert_eq!(d.mouse_lighting(), Some(&blue));
        assert_eq!(*rec.shown.lock().unwrap(), Some(blue));
        d.on_scan(None);
        assert_eq!(d.mouse_lighting(), None);
        // Modèle sans couleurs enregistrées lisibles : blanc, enregistrement impossible.
        *rec.stored.lock().unwrap() = None;
        d.on_scan(Some(mouse("001:005")));
        assert_eq!(
            *rec.shown.lock().unwrap(),
            Some(RgbSettings::default_colors())
        );
        assert!(matches!(
            d.save_lighting("default"),
            Err(DaemonError::Unsupported)
        ));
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
    fn resume_from_sleep_reattaches_and_reapplies() {
        let (_dir, mut d, rec) = daemon("resume");
        // Souris absente : rien à faire.
        d.on_resume();
        assert!(rec.take().is_empty());
        d.on_scan(Some(mouse("001:004")));
        rec.take();
        d.on_resume();
        assert_eq!(rec.take(), ["detach", "attach 001:004", "apply default"]);
        assert!(d.connected());
        // Les événements udev de la reprise (même souris) ne rattachent pas une seconde fois.
        assert!(!d.on_scan(Some(mouse("001:004"))));
        assert!(rec.take().is_empty());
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

    /// Écrit `fallback_loadout` (et active les notifications) puis relit.
    fn set_fallback(dir: &TempDir, d: &mut Daemon, id: Option<&str>) {
        let store = Store::open(&dir.0).unwrap();
        store
            .update_config(|c| {
                c.fallback_loadout = id.map(|i| i.parse().unwrap());
                c.notifications = true;
            })
            .unwrap();
        d.reload().unwrap();
    }

    #[test]
    fn fallback_comes_back_when_leaving_a_game_only() {
        let (dir, mut d, rec) = daemon("fallback");
        let store = Store::open(&dir.0).unwrap();
        store.create("Bureau").unwrap();
        store.create("Musique").unwrap();
        add_rule(&dir, "counter-strike-2", "cs2");
        set_fallback(&dir, &mut d, Some("bureau"));
        assert!(d.notifies());
        d.on_scan(Some(mouse("001:004")));
        d.set_active("musique").unwrap();
        rec.take();

        // Hors jeu, le choix manuel reste en place d'une fenêtre à l'autre.
        assert!(!d.on_window(win("firefox")).unwrap());
        assert_eq!(d.active().as_str(), "musique");
        // En jeu puis en quittant le jeu : le repli revient et devient la base.
        assert!(d.on_window(win("cs2")).unwrap());
        assert_eq!(d.active_name(), "Counter-Strike 2");
        assert!(d.on_window(win("konsole")).unwrap());
        assert_eq!(d.active().as_str(), "bureau");
        assert_eq!(store.active().unwrap().as_str(), "bureau");
        assert_eq!(rec.take(), ["apply counter-strike-2", "apply bureau"]);
        // Choix manuel hors jeu, puis autre fenêtre sans règle : il reste.
        d.set_active("musique").unwrap();
        d.on_window(win("dolphin")).unwrap();
        assert_eq!(d.active().as_str(), "musique");
    }

    #[test]
    fn missing_fallback_keeps_the_manual_choice() {
        let (dir, mut d, _rec) = daemon("fallback-missing");
        Store::open(&dir.0).unwrap().create("Bureau").unwrap();
        add_rule(&dir, "counter-strike-2", "cs2");
        set_fallback(&dir, &mut d, Some("disparu"));
        d.set_active("bureau").unwrap();
        d.on_window(win("cs2")).unwrap();
        d.on_window(win("firefox")).unwrap();
        assert_eq!(d.active().as_str(), "bureau");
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

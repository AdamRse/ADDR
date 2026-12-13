//! Application d'un Loadout à la souris.
//!
//! [`Applier`] est le seul point de contact entre le démon et la souris : remap (étape 5),
//! DPI (étape 6), éclairage (étape 10). [`RemapApplier`] est l'implémentation réelle.

use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use addr_core::{Action, Button, Loadout, LoadoutId, PollingRate, RgbSettings};
use addr_device::hid::HidrawTransport;
use addr_device::nxp::{self, ButtonMode, Route, Storage, mouse};
use addr_device::sysfs::DetectedDevice;
use addr_input::remap::{GrabbedKeys, VirtualInput};
use anyhow::Context;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::corsair::CorsairReports;
use crate::dpi::{Direction, Dpi};
use crate::link::{Lease, Link};
use crate::remap::native::{corsair_bits, is_side, side_button};
use crate::remap::{Engine, Request};
use crate::rgb::Rgb;

/// Applique les Loadouts à une souris branchée.
///
/// Contrat : [`attach`](Applier::attach) puis un ou plusieurs [`apply`](Applier::apply), puis
/// [`detach`](Applier::detach). `detach` doit **tout** libérer (grab, mode logiciel) et ne
/// jamais échouer : il est appelé au débranchement et à l'arrêt du démon.
pub trait Applier: Send + Sync {
    /// La souris vient d'être branchée et ses nœuds sont prêts (droits posés par udev).
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()>;
    /// Impose le polling rate global (`None` : celui de la souris). Appelé avant chaque
    /// [`apply`](Applier::apply). Renvoie `true` si la souris va se reconnecter pour l'adopter :
    /// le Loadout sera appliqué au rebranchement.
    fn set_polling_rate(&mut self, rate: Option<PollingRate>) -> anyhow::Result<bool> {
        let _ = rate;
        Ok(false)
    }
    /// Applique un Loadout (déjà validé) à la souris attachée.
    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()>;
    /// Exécute une requête matérielle émise par le remap (DPI). Les requêtes de Loadout sont
    /// traitées par le démon lui-même.
    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        log::debug!("requête ignorée : {request:?}");
        Ok(())
    }
    /// Couleurs enregistrées dans la mémoire de la souris attachée ; `None` : illisibles
    /// sur ce modèle.
    fn stored_lighting(&mut self) -> anyhow::Result<Option<RgbSettings>> {
        Ok(None)
    }
    /// Enregistre ces couleurs dans la mémoire de la souris (elles restent sans le démon).
    /// `Ok(false)` : impossible sur ce modèle.
    fn save_lighting(&mut self, rgb: &RgbSettings) -> anyhow::Result<bool> {
        let _ = rgb;
        Ok(false)
    }
    /// La souris est partie ou le démon s'arrête : tout libérer.
    fn detach(&mut self);
}

pub(crate) type SharedEngine = Arc<Mutex<Engine<VirtualInput>>>;

/// Ce qu'il faut intercepter pour appliquer un Loadout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Plan {
    /// Capturer le nœud « Keyboard » (latéraux remappés, mode matériel).
    side: bool,
    /// Mode logiciel : DPI± ou clic molette remappés, ou couleurs fixes (les latéraux passent
    /// alors aussi par le rapport Corsair). Les couleurs n'apparaissent qu'en mode logiciel :
    /// `07 05 02` éteint les LED (D76).
    software: bool,
    /// Router le clic molette vers le rapport Corsair (il est remappé).
    wheel_click: bool,
}

impl Plan {
    fn of(loadout: &Loadout) -> Self {
        let remapped = |b: Button| {
            loadout
                .bindings
                .get(&b)
                .is_some_and(|x| x.action != Action::Default)
        };
        let side = loadout
            .bindings
            .iter()
            .any(|(&b, x)| is_side(b) && x.action != Action::Default);
        let wheel_click = remapped(Button::WheelClick);
        let lighting = loadout.rgb.as_ref().is_some_and(|r| !r.is_empty());
        let software =
            wheel_click || remapped(Button::DpiUp) || remapped(Button::DpiDown) || lighting;
        Self {
            side: side && !software,
            software,
            wheel_click,
        }
    }
}

/// Mode logiciel actif.
struct Software {
    /// Tâche qui lit les rapports Corsair.
    reader: AbortHandle,
    /// Routage courant du clic molette.
    wheel_click: bool,
}

/// Applicateur réel. Deux modes d'interception, choisis selon le Loadout :
/// - **matériel** (latéraux seulement) : grab du nœud « Keyboard », rien n'est écrit à la souris ;
/// - **logiciel** (DPI± ou clic molette remappés, couleurs fixes) : la souris envoie ces
///   boutons et les latéraux dans un rapport Corsair lu par le démon (D38, D76).
///
/// Les actions sortent par des périphériques virtuels uinput. Rien n'est capturé ni créé tant
/// que le Loadout ne remappe aucun bouton : avec « Défaut » vide, la souris fonctionne
/// exactement comme sans ADDR.
pub struct RemapApplier {
    requests: UnboundedSender<Request>,
    device: Option<DetectedDevice>,
    /// Canal de commande, gardé ouvert tant que la souris est attachée.
    link: Link<HidrawTransport>,
    /// Créé au premier Loadout qui en a besoin, détruit au détachement.
    engine: Option<SharedEngine>,
    /// Tâche qui lit le nœud capturé ; l'annuler relâche le grab.
    side_reader: Option<AbortHandle>,
    software: Option<Software>,
    dpi: Dpi,
    rgb: Rgb,
    /// Dernière écriture du polling rate (conservée d'un branchement à l'autre : garde-fou
    /// contre une boucle de reconnexions si la souris refusait la valeur).
    polling_written: Option<(PollingRate, Instant)>,
}

/// Délai avant de retenter le même polling rate qui n'a pas été adopté.
const POLLING_RETRY: Duration = Duration::from_secs(30);

impl RemapApplier {
    /// `requests` reçoit les actions DPI et Loadout déclenchées par les boutons.
    pub fn new(requests: UnboundedSender<Request>) -> Self {
        Self {
            requests,
            device: None,
            link: Link::default(),
            engine: None,
            side_reader: None,
            software: None,
            dpi: Dpi::default(),
            rgb: Rgb::default(),
            polling_written: None,
        }
    }

    /// Canal de commande de la souris attachée (ouvert au premier usage puis conservé).
    fn transport(&self) -> anyhow::Result<Lease<HidrawTransport>> {
        let device = self.device.as_ref().context("souris non attachée")?;
        self.link.lease(|| open_transport(device))
    }

    fn engine(&mut self) -> anyhow::Result<SharedEngine> {
        if let Some(e) = &self.engine {
            return Ok(e.clone());
        }
        let sink = VirtualInput::new().context("création des périphériques virtuels (uinput)")?;
        let e = Arc::new(Mutex::new(Engine::new(sink, self.requests.clone())));
        self.engine = Some(e.clone());
        Ok(e)
    }

    /// Capture les boutons latéraux si ce n'est pas déjà fait.
    fn grab_side(&mut self, engine: SharedEngine) -> anyhow::Result<()> {
        if self.side_reader.as_ref().is_some_and(|t| !t.is_finished()) {
            return Ok(());
        }
        let node = self
            .device
            .as_ref()
            .and_then(DetectedDevice::keyboard_node)
            .context("nœud des boutons latéraux introuvable")?;
        let keys = GrabbedKeys::open(&node.dev_path)
            .with_context(|| format!("capture de {}", node.dev_path.display()))?;
        log::info!("boutons latéraux capturés ({})", node.dev_path.display());
        let task = tokio::spawn(read_side(keys, engine));
        self.side_reader = Some(task.abort_handle());
        Ok(())
    }

    fn release_side(&mut self) {
        if let Some(task) = self.side_reader.take() {
            task.abort();
            log::info!("boutons latéraux relâchés");
        }
    }

    /// Passe en mode logiciel (ou met à jour le routage du clic molette).
    fn enter_software(&mut self, engine: SharedEngine, wheel_click: bool) -> anyhow::Result<()> {
        if let Some(sw) = &self.software
            && !sw.reader.is_finished()
        {
            if sw.wheel_click != wheel_click {
                nxp::set_button_routing(&mut self.transport()?, &routing(wheel_click))?;
                if let Some(sw) = &mut self.software {
                    sw.wheel_click = wheel_click;
                }
            }
            return Ok(());
        }
        let device = self.device.as_ref().context("souris non attachée")?;
        let node = device
            .response_node(nxp::CMD_GET)
            .context("interface des rapports introuvable")?;
        // Lecteur ouvert avant le changement de mode : aucun appui perdu, et en cas d'échec
        // la souris n'est pas touchée.
        let reports = CorsairReports::open(&node.dev_path, nxp::corsair_buttons)
            .with_context(|| format!("lecture de {}", node.dev_path.display()))?;
        let mut t = self.transport()?;
        nxp::set_button_mode(&mut t, ButtonMode::Software)?;
        if let Err(e) = nxp::set_button_routing(&mut t, &routing(wheel_click)) {
            let _ = nxp::set_button_mode(&mut t, ButtonMode::Hardware);
            return Err(e.into());
        }
        let task = tokio::spawn(read_corsair(reports, engine, 0));
        self.software = Some(Software {
            reader: task.abort_handle(),
            wheel_click,
        });
        log::info!("mode logiciel activé (DPI±, clic molette et éclairage gérés par ADDR)");
        Ok(())
    }

    /// Revient au mode matériel en gardant le palier DPI courant.
    fn leave_software(&mut self) {
        let Some(sw) = self.software.take() else {
            return;
        };
        sw.reader.abort();
        match self.transport() {
            Ok(mut t) => match hardware_mode_keeping_stage(&mut t) {
                // Le mode matériel a remis les réglages DPI et l'éclairage d'origine.
                Ok(()) => {
                    self.dpi.hardware_reset();
                    self.rgb.hardware_reset();
                }
                Err(e) => log::warn!("retour au mode matériel : {e}"),
            },
            // Souris débranchée : elle repartira d'elle-même en mode matériel.
            Err(e) => log::debug!("retour au mode matériel : {e:#}"),
        }
        log::info!("mode matériel rétabli");
    }

    /// Rend l'éclairage du profil de la souris : seul le mode matériel des boutons le fait
    /// (il remet aussi les DPI actifs, réappliqués ensuite par `apply`). Le mode logiciel
    /// éventuel est aussitôt rétabli.
    fn restore_profile_lighting(&mut self) -> anyhow::Result<()> {
        let mut t = self.transport()?;
        hardware_mode_keeping_stage(&mut t)?;
        self.dpi.hardware_reset();
        self.rgb.hardware_reset();
        if let Some(sw) = &self.software {
            nxp::set_button_mode(&mut t, ButtonMode::Software)?;
            nxp::set_button_routing(&mut t, &routing(sw.wheel_click))?;
        }
        Ok(())
    }
}

/// Routage du mode logiciel : celui d'origine, plus le clic molette s'il est remappé.
fn routing(wheel_click: bool) -> [Route; nxp::ROUTED_BUTTONS] {
    let mut r = nxp::default_routing();
    if wheel_click {
        r[usize::from(nxp::button_bit::MIDDLE)] = Route::Corsair;
    }
    r
}

/// Mode matériel, puis restauration du palier DPI (le changement de mode remet le palier
/// enregistré en mémoire).
fn hardware_mode_keeping_stage<T: nxp::Transport + ?Sized>(t: &mut T) -> Result<(), nxp::Error> {
    let stage = nxp::read_mouse_byte(t, mouse::DPI_CURRENT, Storage::Current)?;
    nxp::set_button_mode(t, ButtonMode::Hardware)?;
    nxp::set_current_dpi_stage(t, stage)
}

impl Applier for RemapApplier {
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()> {
        // Canal d'une souris précédente éventuelle fermé.
        self.link.close();
        // Simple vérification de l'accès : un échec (souris encore en démarrage, ckb-next
        // qui occupe l'interface…) est signalé sans empêcher d'appliquer le Loadout.
        match read_firmware(&self.link, device) {
            Ok(fw) => {
                log::info!("souris prête ({}, firmware {fw})", device.usb.bus_dev);
                // Un démon précédent a pu s'arrêter brutalement en mode logiciel : on part
                // toujours du mode matériel (commande volatile, sans usure).
                if let Err(e) = self
                    .link
                    .lease(|| open_transport(device))
                    .and_then(|mut t| Ok(hardware_mode_keeping_stage(&mut t)?))
                {
                    log::warn!("remise en mode matériel : {e:#}");
                }
            }
            Err(e) => log::warn!(
                "souris prête ({}), firmware illisible : {e:#}",
                device.usb.bus_dev
            ),
        }
        self.device = Some(device.clone());
        self.dpi = Dpi::default();
        self.rgb = Rgb::default();
        Ok(())
    }

    fn set_polling_rate(&mut self, rate: Option<PollingRate>) -> anyhow::Result<bool> {
        let Some(rate) = rate else {
            return Ok(false);
        };
        let mut t = self.transport()?;
        let current = nxp::read_firmware(&mut t)?.poll_interval_ms;
        if current == rate.interval_ms() {
            return Ok(false);
        }
        if let Some((last, at)) = self.polling_written
            && last == rate
            && at.elapsed() < POLLING_RETRY
        {
            log::warn!("la souris n'a pas adopté le polling rate {rate} (intervalle {current} ms)");
            return Ok(false);
        }
        nxp::set_poll_interval(&mut t, rate.interval_ms())?;
        self.polling_written = Some((rate, Instant::now()));
        log::info!("polling rate {rate} : la souris se reconnecte");
        Ok(true)
    }

    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()> {
        // Un sniper tenu pendant le changement de Loadout se termine d'abord.
        if self.dpi.shifting() {
            self.dpi.shift_end(&mut self.transport()?)?;
        }
        let remapped = loadout
            .bindings
            .iter()
            .filter(|(_, b)| b.action != Action::Default)
            .count();
        let plan = Plan::of(loadout);

        // Le moteur sert aussi aux boutons non remappés en mode logiciel (comportement
        // d'origine rejoué).
        let engine = if remapped > 0 || plan.software {
            let engine = self.engine()?;
            engine
                .lock()
                .map_err(|_| anyhow::anyhow!("moteur de remap indisponible"))?
                .load(loadout);
            Some(engine)
        } else {
            if let Some(engine) = &self.engine
                && let Ok(mut e) = engine.lock()
            {
                e.load(loadout);
            }
            None
        };
        if !plan.side {
            self.release_side();
        }
        match engine {
            Some(engine) if plan.software => self.enter_software(engine, plan.wheel_click)?,
            Some(engine) => {
                self.leave_software();
                if plan.side {
                    self.grab_side(engine)?;
                }
            }
            None => self.leave_software(),
        }
        // Avant le DPI : rendre l'éclairage du profil remet aussi les DPI actifs.
        let rgb = loadout.rgb.as_ref();
        if self.rgb.needs_profile(rgb) {
            self.restore_profile_lighting()
                .context("retour à l'éclairage de la souris")?;
            log::info!("éclairage de la souris rétabli");
        }
        // Après le remap : un retour au mode matériel efface les réglages DPI actifs.
        let dpi = loadout.dpi.as_ref();
        if self.dpi.needs_io(dpi) {
            self.dpi
                .apply_loadout(&mut self.transport()?, dpi)
                .context("réglages DPI")?;
            if dpi.is_some_and(|d| !d.is_empty()) {
                log::info!("réglages DPI du Loadout appliqués");
            } else {
                log::info!("réglages DPI d'origine rétablis");
            }
        } else {
            self.dpi.set_sniper(dpi);
        }
        // Après le DPI : l'éclairage ne dépend pas des réglages DPI, mais un retour au mode
        // matériel ci-dessus l'aurait effacé.
        if self
            .rgb
            .apply(&mut self.transport()?, rgb)
            .context("éclairage")?
        {
            log::info!("éclairage du Loadout appliqué");
        }
        log::info!(
            "Loadout « {} » ({id}) appliqué : {remapped} bouton(s) remappé(s)",
            loadout.name
        );
        Ok(())
    }

    fn stored_lighting(&mut self) -> anyhow::Result<Option<RgbSettings>> {
        Ok(Some(crate::rgb::read_stored(&mut self.transport()?)?))
    }

    fn save_lighting(&mut self, rgb: &RgbSettings) -> anyhow::Result<bool> {
        crate::rgb::save_stored(&mut self.transport()?, rgb)?;
        log::info!("couleurs enregistrées dans la souris");
        Ok(true)
    }

    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        let mut t = self.transport()?;
        let r = match request {
            Request::DpiUp => self.dpi.step(&mut t, Direction::Up),
            Request::DpiDown => self.dpi.step(&mut t, Direction::Down),
            Request::DpiCycle => self.dpi.step(&mut t, Direction::Cycle),
            Request::DpiFirst => self.dpi.step(&mut t, Direction::First),
            Request::DpiShift(dpi) => self.dpi.shift_start(&mut t, *dpi),
            Request::DpiShiftEnd => self.dpi.shift_end(&mut t),
            _ => Ok(()),
        };
        Ok(r?)
    }

    fn detach(&mut self) {
        self.release_side();
        self.leave_software();
        // Éclairage du profil rendu (avant le DPI : le mode matériel remet aussi les DPI).
        if self.rgb.modified()
            && let Ok(mut t) = self.transport()
        {
            match hardware_mode_keeping_stage(&mut t) {
                Ok(()) => self.dpi.hardware_reset(),
                Err(e) => log::debug!("restauration de l'éclairage : {e}"),
            }
        }
        self.rgb = Rgb::default();
        // Arrêt du démon : sniper terminé et réglages DPI d'origine rétablis (la souris peut
        // déjà être débranchée, l'échec est alors sans conséquence).
        if self.dpi.modified()
            && let Ok(mut t) = self.transport()
            && let Err(e) = self.dpi.apply_loadout(&mut t, None)
        {
            log::debug!("restauration du DPI : {e}");
        }
        self.dpi = Dpi::default();
        if let Some(engine) = self.engine.take()
            && let Ok(mut e) = engine.lock()
        {
            e.release_all();
        }
        self.link.close();
        if self.device.take().is_some() {
            log::info!("souris libérée");
        }
    }
}

/// Lit les boutons latéraux capturés et les transmet au moteur. S'arrête quand le nœud
/// disparaît (débranchement) ; le grab est relâché à la destruction de `keys`.
pub(crate) async fn read_side(mut keys: GrabbedKeys, engine: SharedEngine) {
    loop {
        match keys.next().await {
            Ok(ev) => {
                if let Some(button) = side_button(ev.code)
                    && let Ok(mut e) = engine.lock()
                {
                    e.on_button(button, ev.pressed);
                }
            }
            Err(e) => {
                log_read_end("boutons latéraux", &e);
                return;
            }
        }
    }
}

/// Lit les boutons du rapport Corsair (mode logiciel) et transmet les changements au moteur,
/// sauf ceux de `ignored` (bits `nxp::button_bit`).
pub(crate) async fn read_corsair(mut reports: CorsairReports, engine: SharedEngine, ignored: u32) {
    let mut previous = 0u32;
    loop {
        match reports.next().await {
            Ok(bits) => {
                let changed = bits ^ previous;
                previous = bits;
                if changed == 0 {
                    continue;
                }
                if let Ok(mut e) = engine.lock() {
                    for (bit, button) in corsair_bits() {
                        let mask = 1u32 << bit;
                        if changed & mask != 0 && ignored & mask == 0 {
                            e.on_button(button, bits & mask != 0);
                        }
                    }
                }
            }
            Err(e) => {
                log_read_end("boutons (mode logiciel)", &e);
                return;
            }
        }
    }
}

/// Fin d'un lecteur de boutons : normale au débranchement (`ENODEV`), anormale sinon.
pub(crate) fn log_read_end(what: &str, e: &std::io::Error) {
    if e.raw_os_error() == Some(libc::ENODEV) {
        log::debug!("lecture des {what} terminée : souris débranchée");
    } else {
        log::warn!("lecture des {what} interrompue : {e}");
    }
}

/// Lit la version du firmware (commande de lecture seule). Bloquant : < 10 ms d'ordinaire,
/// ~0,5 s juste après un branchement (la souris démarre), 1 s au plus (timeout).
fn read_firmware(link: &Link<HidrawTransport>, device: &DetectedDevice) -> anyhow::Result<String> {
    let mut t = link.lease(|| open_transport(device))?;
    Ok(nxp::read_firmware(&mut t)?.firmware_string())
}

fn open_transport(device: &DetectedDevice) -> anyhow::Result<HidrawTransport> {
    let (Some(cmd), Some(resp)) = (device.command_node(), device.response_node(nxp::CMD_GET))
    else {
        anyhow::bail!("interfaces de commande introuvables");
    };
    Ok(HidrawTransport::open(&cmd.dev_path, &resp.dev_path)?)
}

/// Boutons qu'un modèle ne permet pas de remapper (en plus de ceux qui ne le sont sur
/// aucun : clics gauche/droit, molette haut/bas).
pub fn fixed_buttons(model: &addr_device::Model) -> &'static [Button] {
    match model.protocol {
        addr_device::Protocol::Nxp => &[],
        // Le clic molette reste sur le pointeur (cf. `apply_bragi`).
        addr_device::Protocol::Bragi => &[Button::WheelClick],
    }
}

/// Applicateur réel : délègue à celui du protocole de la souris attachée. Les deux restent
/// en vie (leur mémoire du polling rate écrit survit aux reconnexions).
pub struct ModelApplier {
    nxp: RemapApplier,
    bragi: crate::apply_bragi::BragiApplier,
    active: addr_device::Protocol,
}

impl ModelApplier {
    /// `requests` reçoit les actions DPI et Loadout déclenchées par les boutons.
    pub fn new(requests: UnboundedSender<Request>) -> Self {
        Self {
            nxp: RemapApplier::new(requests.clone()),
            bragi: crate::apply_bragi::BragiApplier::new(requests),
            active: addr_device::Protocol::Nxp,
        }
    }

    fn inner(&mut self) -> &mut dyn Applier {
        match self.active {
            addr_device::Protocol::Nxp => &mut self.nxp,
            addr_device::Protocol::Bragi => &mut self.bragi,
        }
    }
}

impl Applier for ModelApplier {
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()> {
        self.active = device.model.protocol;
        self.inner().attach(device)
    }
    fn set_polling_rate(&mut self, rate: Option<PollingRate>) -> anyhow::Result<bool> {
        self.inner().set_polling_rate(rate)
    }
    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()> {
        self.inner().apply(id, loadout)
    }
    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        self.inner().request(request)
    }
    fn stored_lighting(&mut self) -> anyhow::Result<Option<RgbSettings>> {
        self.inner().stored_lighting()
    }
    fn save_lighting(&mut self, rgb: &RgbSettings) -> anyhow::Result<bool> {
        self.inner().save_lighting(rgb)
    }
    fn detach(&mut self) {
        self.inner().detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::Binding;

    fn loadout(bindings: &[(Button, Action)]) -> Loadout {
        let mut l = Loadout::new("t");
        for (b, a) in bindings {
            l.bindings.insert(
                *b,
                Binding {
                    label: String::new(),
                    action: a.clone(),
                },
            );
        }
        l
    }

    #[test]
    fn plan_picks_the_lightest_interception() {
        assert_eq!(Plan::of(&loadout(&[])), Plan::default());
        // `default` explicite : rien à intercepter.
        assert_eq!(
            Plan::of(&loadout(&[(Button::DpiUp, Action::Default)])),
            Plan::default()
        );
        let side = Plan::of(&loadout(&[(Button::Side3, Action::Disabled)]));
        assert_eq!(
            side,
            Plan {
                side: true,
                ..Plan::default()
            }
        );
        // DPI remappé : mode logiciel, qui prend aussi les latéraux (pas de grab).
        let sw = Plan::of(&loadout(&[
            (Button::Side3, Action::Disabled),
            (Button::DpiDown, Action::DpiCycle),
        ]));
        assert_eq!(
            sw,
            Plan {
                side: false,
                software: true,
                wheel_click: false
            }
        );
        let wheel = Plan::of(&loadout(&[(Button::WheelClick, Action::Disabled)]));
        assert!(wheel.software && wheel.wheel_click);
        // Couleurs fixes : mode logiciel, seul mode où la souris les affiche.
        let mut lit = loadout(&[(Button::Side3, Action::Disabled)]);
        let mut rgb = addr_core::RgbSettings::default();
        rgb.zones
            .insert(addr_core::Zone::Logo, addr_core::Lighting::Off);
        lit.rgb = Some(rgb);
        assert_eq!(
            Plan::of(&lit),
            Plan {
                side: false,
                software: true,
                wheel_click: false
            }
        );
        // Section vide : éclairage de la souris, rien à intercepter.
        let mut empty = loadout(&[]);
        empty.rgb = Some(addr_core::RgbSettings::default());
        assert_eq!(Plan::of(&empty), Plan::default());
    }

    #[test]
    fn routing_only_moves_the_wheel_click_when_remapped() {
        let mid = usize::from(nxp::button_bit::MIDDLE);
        assert_eq!(routing(false)[mid], Route::Hid);
        assert_eq!(routing(true)[mid], Route::Corsair);
        assert_eq!(
            routing(true)[usize::from(nxp::button_bit::LEFT)],
            Route::Hid
        );
    }
}

//! Application d'un Loadout à une souris Bragi (Scimitar RGB Elite 1be3).
//!
//! Deux modes, choisis selon le Loadout (cf. `protocol.md`, section Bragi) :
//! - **matériel** (rien, ou seulement des latéraux remappés) : la souris applique son profil
//!   enregistré ; les latéraux remappés sont capturés sur le nœud « Keyboard », comme sur
//!   la 1b8b ;
//! - **logiciel** (`[dpi]`, `[rgb]`, DPI± remappés ou actions DPI) : DPI, snap et couleurs
//!   sont fixés par le démon (volatiles) ; DPI± et latéraux n'arrivent plus que dans le
//!   rapport de l'interface 2, lu par le démon. Pointeur, clics et molette restent en HID.
//!
//! Le clic molette n'est pas remappable : il reste sur le pointeur dans les deux modes et
//! aucune commande connue ne le détourne. Revenir au mode matériel rend tous les réglages
//! de la souris (DPI, éclairage du profil).

use std::time::{Duration, Instant};

use addr_core::{Action, Button, Color, Loadout, LoadoutId, PollingRate, RgbSettings, Zone};
use addr_device::bragi::{self, Mode};
use addr_device::hid::BragiHidraw;
use addr_device::nxp::{Rgb as DeviceRgb, button_bit};
use addr_device::sysfs::DetectedDevice;
use addr_input::remap::{GrabbedKeys, VirtualInput};
use anyhow::Context;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::apply::{Applier, SharedEngine, read_corsair, read_side};
use crate::corsair::CorsairReports;
use crate::dpi::Direction;
use crate::dpi_bragi::BragiDpi;
use crate::link::{Lease, Link};
use crate::remap::native::is_side;
use crate::remap::{Engine, Request};

/// Couleurs affichées, dans l'ordre de [`Zone::ALL`].
type Frame = Vec<(Zone, Color)>;

/// Boutons du rapport à ne jamais transmettre au moteur : le clic molette arrive aussi sur
/// le pointeur (le remapper doublerait l'action).
const IGNORED: u32 = 1 << button_bit::MIDDLE;

/// Délai avant de retenter le même polling rate qui n'a pas été adopté.
const POLLING_RETRY: Duration = Duration::from_secs(30);

/// Vrai si le Loadout demande le mode logiciel.
fn needs_software(loadout: &Loadout) -> bool {
    let dpi_action = |a: &Action| {
        matches!(
            a,
            Action::DpiUp | Action::DpiDown | Action::DpiCycle | Action::DpiShift { .. }
        )
    };
    let remapped = |b: Button| {
        loadout
            .bindings
            .get(&b)
            .is_some_and(|x| x.action != Action::Default)
    };
    remapped(Button::DpiUp)
        || remapped(Button::DpiDown)
        || loadout.bindings.values().any(|b| dpi_action(&b.action))
        || loadout.dpi.as_ref().is_some_and(|d| !d.is_empty())
        || loadout.rgb.as_ref().is_some_and(|r| !r.is_empty())
}

/// Applicateur des souris Bragi.
pub struct BragiApplier {
    requests: UnboundedSender<Request>,
    device: Option<DetectedDevice>,
    /// Canal de commande, gardé ouvert tant que la souris est attachée.
    link: Link<BragiHidraw>,
    engine: Option<SharedEngine>,
    /// Lecture du nœud « Keyboard » capturé (mode matériel).
    side_reader: Option<AbortHandle>,
    /// Lecture du rapport de boutons (mode logiciel actif).
    software: Option<AbortHandle>,
    dpi: BragiDpi,
    /// Éclairage du Loadout courant.
    rgb: Option<RgbSettings>,
    /// Couleurs affichées par ADDR (handle d'éclairage ouvert) ; `None` : profil.
    shown: Option<[DeviceRgb; bragi::led::COUNT]>,
    /// Clic molette remappé déjà signalé comme ignoré.
    wheel_warned: bool,
    polling_written: Option<(PollingRate, Instant)>,
}

impl BragiApplier {
    /// `requests` reçoit les actions DPI et Loadout déclenchées par les boutons.
    pub fn new(requests: UnboundedSender<Request>) -> Self {
        Self {
            requests,
            device: None,
            link: Link::default(),
            engine: None,
            side_reader: None,
            software: None,
            dpi: BragiDpi::default(),
            rgb: None,
            shown: None,
            wheel_warned: false,
            polling_written: None,
        }
    }

    /// Canal de commande de la souris attachée (ouvert au premier usage puis conservé).
    fn transport(&self) -> anyhow::Result<Lease<BragiHidraw>> {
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
        self.side_reader = Some(tokio::spawn(read_side(keys, engine)).abort_handle());
        Ok(())
    }

    fn release_side(&mut self) {
        if let Some(task) = self.side_reader.take() {
            task.abort();
            log::info!("boutons latéraux relâchés");
        }
    }

    /// Passe en mode logiciel si ce n'est pas déjà fait.
    fn enter_software(&mut self, engine: SharedEngine) -> anyhow::Result<()> {
        if self.software.as_ref().is_some_and(|t| !t.is_finished()) {
            return Ok(());
        }
        let device = self.device.as_ref().context("souris non attachée")?;
        let node = device
            .buttons_node()
            .context("interface des boutons introuvable")?;
        // Lecteur ouvert avant le changement de mode : aucun appui perdu.
        let reports = CorsairReports::open(&node.dev_path, bragi::buttons)
            .with_context(|| format!("lecture de {}", node.dev_path.display()))?;
        let mut t = self.transport()?;
        bragi::set_mode(&mut t, Mode::Software)?;
        self.dpi.enter(&mut t)?;
        self.shown = None;
        self.software = Some(tokio::spawn(read_corsair(reports, engine, IGNORED)).abort_handle());
        log::info!("mode logiciel activé (DPI, éclairage et boutons DPI gérés par ADDR)");
        Ok(())
    }

    /// Revient au mode matériel : la souris reprend tous ses réglages.
    fn leave_software(&mut self) {
        let Some(reader) = self.software.take() else {
            return;
        };
        reader.abort();
        match self.transport() {
            Ok(mut t) => {
                if self.shown.is_some()
                    && let Err(e) = bragi::close_lighting(&mut t)
                {
                    log::debug!("fermeture de l'éclairage : {e}");
                }
                if let Err(e) = bragi::set_mode(&mut t, Mode::Hardware) {
                    log::warn!("retour au mode matériel : {e}");
                }
            }
            Err(e) => log::debug!("retour au mode matériel : {e:#}"),
        }
        self.dpi = BragiDpi::default();
        self.shown = None;
        log::info!("mode matériel rétabli");
    }

    /// Couleurs à afficher : celles du Loadout ; l'indicateur DPI, s'il n'est pas fixé,
    /// prend la couleur du palier courant (éteint sinon).
    fn frame(&self) -> Option<[DeviceRgb; bragi::led::COUNT]> {
        let frame: Frame = self
            .rgb
            .as_ref()
            .map(RgbSettings::frame)
            .unwrap_or_default();
        if frame.is_empty() {
            return None;
        }
        let mut out = [DeviceRgb(0, 0, 0); bragi::led::COUNT];
        let dpi = self.dpi.current_color();
        for zone in Zone::ALL {
            let c = frame
                .iter()
                .find(|(z, _)| *z == zone)
                .map(|(_, c)| *c)
                .or(if zone == Zone::Dpi { dpi } else { None });
            if let (Some(i), Some(c)) = (led_of(zone), c) {
                out[i] = DeviceRgb(c.r, c.g, c.b);
            }
        }
        Some(out)
    }

    /// Affiche les couleurs voulues si elles ont changé.
    fn show_colors(&mut self, t: &mut Lease<BragiHidraw>) -> anyhow::Result<bool> {
        let Some(frame) = self.frame() else {
            return Ok(false);
        };
        if self.shown == Some(frame) {
            return Ok(false);
        }
        if self.shown.is_none() {
            bragi::open_lighting(t)?;
        }
        bragi::write_colors(t, &frame)?;
        self.shown = Some(frame);
        Ok(true)
    }

    /// Rend l'éclairage du profil sans quitter le mode logiciel : seul le mode matériel le
    /// fait, et il remet aussi le DPI (réappliqué ensuite).
    fn restore_profile_lighting(&mut self, t: &mut Lease<BragiHidraw>) -> anyhow::Result<()> {
        bragi::close_lighting(t)?;
        bragi::set_mode(t, Mode::Hardware)?;
        bragi::set_mode(t, Mode::Software)?;
        self.dpi.enter(t)?;
        self.shown = None;
        Ok(())
    }
}

/// Indice de la zone dans les données d'éclairage ; `None` pour une zone absente.
fn led_of(zone: Zone) -> Option<usize> {
    use bragi::led;
    Some(match zone {
        Zone::Front => led::FRONT,
        Zone::Logo => led::LOGO,
        Zone::Dpi => led::DPI,
        Zone::Wheel => led::WHEEL,
        Zone::Side => led::SIDE,
        #[allow(unreachable_patterns)] // `Zone` est extensible.
        _ => return None,
    })
}

fn open_transport(device: &DetectedDevice) -> anyhow::Result<BragiHidraw> {
    let cmd = device
        .command_node()
        .context("interface de commande introuvable")?;
    Ok(BragiHidraw::open(&cmd.dev_path)?)
}

impl Applier for BragiApplier {
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()> {
        // Canal d'une souris précédente éventuelle fermé.
        self.link.close();
        match self
            .link
            .lease(|| open_transport(device))
            .and_then(|mut t| {
                let info = bragi::read_info(&mut t)?;
                // Un démon précédent a pu s'arrêter en mode logiciel : on part du mode matériel.
                if bragi::read_mode(&mut t)? == Mode::Software {
                    let _ = bragi::close_lighting(&mut t);
                    bragi::set_mode(&mut t, Mode::Hardware)?;
                }
                Ok(info)
            }) {
            Ok(info) => log::info!(
                "souris prête ({}, {}, firmware {})",
                device.model.name,
                device.usb.bus_dev,
                info.firmware
            ),
            Err(e) => log::warn!(
                "souris prête ({}), lecture impossible : {e:#}",
                device.usb.bus_dev
            ),
        }
        self.device = Some(device.clone());
        self.dpi = BragiDpi::default();
        self.shown = None;
        Ok(())
    }

    fn set_polling_rate(&mut self, rate: Option<PollingRate>) -> anyhow::Result<bool> {
        let Some(rate) = rate else {
            return Ok(false);
        };
        let mut t = self.transport()?;
        let current = bragi::read_info(&mut t)?.poll_interval_ms;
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
        bragi::set_poll_interval(&mut t, rate.interval_ms())?;
        self.polling_written = Some((rate, Instant::now()));
        log::info!("polling rate {rate} : la souris se reconnecte");
        Ok(true)
    }

    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()> {
        if self.dpi.shifting() && self.software.is_some() {
            self.dpi.shift_end(&mut self.transport()?)?;
        }
        if !self.wheel_warned
            && loadout
                .bindings
                .get(&Button::WheelClick)
                .is_some_and(|b| b.action != Action::Default)
        {
            log::warn!("clic molette non remappable sur cette souris : binding ignoré");
            self.wheel_warned = true;
        }
        let remapped = loadout
            .bindings
            .iter()
            .filter(|(b, x)| **b != Button::WheelClick && x.action != Action::Default)
            .count();
        let side = loadout
            .bindings
            .iter()
            .any(|(&b, x)| is_side(b) && x.action != Action::Default);
        let software = needs_software(loadout);

        // Le moteur sert aussi aux boutons non remappés en mode logiciel (comportement
        // d'origine rejoué).
        let engine = if remapped > 0 || software {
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
        self.rgb = loadout.rgb.clone();
        match engine {
            Some(engine) if software => {
                self.release_side();
                self.enter_software(engine)?;
                let mut t = self.transport()?;
                if self.shown.is_some() && self.frame().is_none() {
                    self.restore_profile_lighting(&mut t)
                        .context("retour à l'éclairage de la souris")?;
                    log::info!("éclairage de la souris rétabli");
                }
                self.dpi
                    .apply_loadout(&mut t, loadout.dpi.as_ref())
                    .context("réglages DPI")?;
                if self.show_colors(&mut t).context("éclairage")? {
                    log::info!("éclairage du Loadout appliqué");
                }
            }
            Some(engine) => {
                self.leave_software();
                if side {
                    self.grab_side(engine)?;
                } else {
                    self.release_side();
                }
            }
            None => {
                self.release_side();
                self.leave_software();
            }
        }
        log::info!(
            "Loadout « {} » ({id}) appliqué : {remapped} bouton(s) remappé(s)",
            loadout.name
        );
        Ok(())
    }

    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        if self.software.is_none() {
            log::debug!("requête DPI hors mode logiciel ignorée : {request:?}");
            return Ok(());
        }
        let mut t = self.transport()?;
        match request {
            Request::DpiUp => self.dpi.step(&mut t, Direction::Up)?,
            Request::DpiDown => self.dpi.step(&mut t, Direction::Down)?,
            Request::DpiCycle => self.dpi.step(&mut t, Direction::Cycle)?,
            Request::DpiFirst => self.dpi.step(&mut t, Direction::First)?,
            Request::DpiShift(dpi) => self.dpi.shift_start(&mut t, *dpi)?,
            Request::DpiShiftEnd => self.dpi.shift_end(&mut t)?,
            _ => return Ok(()),
        }
        // L'indicateur DPI suit la couleur du palier si ADDR gère l'éclairage.
        if self.shown.is_some() {
            self.show_colors(&mut t)?;
        }
        Ok(())
    }

    fn detach(&mut self) {
        self.release_side();
        if self.dpi.shifting()
            && let Ok(mut t) = self.transport()
        {
            let _ = self.dpi.shift_end(&mut t);
        }
        self.leave_software();
        self.rgb = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::{Binding, DpiSettings, Lighting};

    fn with(b: Button, a: Action) -> Loadout {
        let mut l = Loadout::new("t");
        l.bindings.insert(
            b,
            Binding {
                label: String::new(),
                action: a,
            },
        );
        l
    }

    #[test]
    fn hardware_mode_unless_needed() {
        assert!(!needs_software(&Loadout::new("t")));
        let side = with(Button::Side1, Action::Disabled);
        assert!(!needs_software(&side));
        // Clic molette : ignoré, ne justifie pas le mode logiciel.
        assert!(!needs_software(&with(Button::WheelClick, Action::Disabled)));
        assert!(needs_software(&with(Button::DpiUp, Action::Disabled)));
        assert!(needs_software(&with(Button::Side1, Action::DpiCycle)));
        let mut dpi = Loadout::new("t");
        dpi.dpi = Some(DpiSettings {
            angle_snap: Some(true),
            ..DpiSettings::default()
        });
        assert!(needs_software(&dpi));
        let mut rgb = Loadout::new("t");
        let mut s = RgbSettings::default();
        s.zones.insert(Zone::Logo, Lighting::Off);
        rgb.rgb = Some(s);
        assert!(needs_software(&rgb));
    }

    #[test]
    fn every_zone_has_a_slot() {
        let mut slots: Vec<usize> = Zone::ALL.iter().filter_map(|&z| led_of(z)).collect();
        slots.sort_unstable();
        assert_eq!(slots, vec![0, 1, 2, 3, 4]);
    }
}

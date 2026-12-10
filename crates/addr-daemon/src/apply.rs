//! Application d'un Loadout à la souris.
//!
//! [`Applier`] est le seul point de contact entre le démon et la souris : remap (étape 5),
//! DPI (étape 6), RGB (étape 10). [`RemapApplier`] est l'implémentation réelle.

use std::sync::{Arc, Mutex};

use addr_core::{Action, Loadout, LoadoutId};
use addr_device::hid::HidrawTransport;
use addr_device::nxp;
use addr_device::sysfs::DetectedDevice;
use addr_input::remap::{GrabbedKeys, VirtualInput};
use anyhow::Context;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::dpi::{Direction, Dpi};
use crate::remap::native::{is_side, side_button};
use crate::remap::{Engine, Request};

/// Applique les Loadouts à une souris branchée.
///
/// Contrat : [`attach`](Applier::attach) puis un ou plusieurs [`apply`](Applier::apply), puis
/// [`detach`](Applier::detach). `detach` doit **tout** libérer (grab, mode logiciel) et ne
/// jamais échouer : il est appelé au débranchement et à l'arrêt du démon.
pub trait Applier: Send + Sync {
    /// La souris vient d'être branchée et ses nœuds sont prêts (droits posés par udev).
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()>;
    /// Applique un Loadout (déjà validé) à la souris attachée.
    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()>;
    /// Exécute une requête matérielle émise par le remap (DPI). Les requêtes de Loadout sont
    /// traitées par le démon lui-même.
    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        log::debug!("requête ignorée : {request:?}");
        Ok(())
    }
    /// La souris est partie ou le démon s'arrête : tout libérer.
    fn detach(&mut self);
}

type SharedEngine = Arc<Mutex<Engine<VirtualInput>>>;

/// Applicateur réel : remap logiciel des boutons latéraux (grab du nœud « Keyboard » +
/// périphériques virtuels uinput).
///
/// Rien n'est capturé ni créé tant que le Loadout ne remappe aucun bouton : avec « Défaut »
/// vide, la souris fonctionne exactement comme sans ADDR.
pub struct RemapApplier {
    requests: UnboundedSender<Request>,
    device: Option<DetectedDevice>,
    /// Créé au premier Loadout qui en a besoin, détruit au détachement.
    engine: Option<SharedEngine>,
    /// Tâche qui lit le nœud capturé ; l'annuler relâche le grab.
    side_reader: Option<AbortHandle>,
    dpi: Dpi,
}

impl RemapApplier {
    /// `requests` reçoit les actions DPI et Loadout déclenchées par les boutons.
    pub fn new(requests: UnboundedSender<Request>) -> Self {
        Self {
            requests,
            device: None,
            engine: None,
            side_reader: None,
            dpi: Dpi::default(),
        }
    }

    /// Ouvre le canal de commande de la souris attachée (< 1 ms, aucune énumération).
    fn transport(&self) -> anyhow::Result<HidrawTransport> {
        let device = self.device.as_ref().context("souris non attachée")?;
        open_transport(device)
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
}

impl Applier for RemapApplier {
    fn attach(&mut self, device: &DetectedDevice) -> anyhow::Result<()> {
        // Simple vérification de l'accès : un échec (souris encore en démarrage, ckb-next
        // qui occupe l'interface…) est signalé sans empêcher d'appliquer le Loadout.
        match read_firmware(device) {
            Ok(fw) => log::info!("souris prête ({}, firmware {fw})", device.usb.bus_dev),
            Err(e) => log::warn!(
                "souris prête ({}), firmware illisible : {e:#}",
                device.usb.bus_dev
            ),
        }
        self.device = Some(device.clone());
        Ok(())
    }

    fn apply(&mut self, id: &LoadoutId, loadout: &Loadout) -> anyhow::Result<()> {
        let remapped = loadout
            .bindings
            .iter()
            .filter(|(_, b)| b.action != Action::Default)
            .count();
        let needs_side = loadout
            .bindings
            .iter()
            .any(|(&b, x)| is_side(b) && x.action != Action::Default);

        if remapped > 0 {
            let engine = self.engine()?;
            engine
                .lock()
                .map_err(|_| anyhow::anyhow!("moteur de remap indisponible"))?
                .load(loadout);
            if needs_side {
                self.grab_side(engine)?;
            }
        } else if let Some(engine) = &self.engine
            && let Ok(mut e) = engine.lock()
        {
            e.load(loadout);
        }
        if !needs_side {
            self.release_side();
        }
        log::info!(
            "Loadout « {} » ({id}) appliqué : {remapped} bouton(s) remappé(s)",
            loadout.name
        );
        Ok(())
    }

    fn request(&mut self, request: &Request) -> anyhow::Result<()> {
        let mut t = self.transport()?;
        let r = match request {
            Request::DpiUp => self.dpi.step(&mut t, Direction::Up),
            Request::DpiDown => self.dpi.step(&mut t, Direction::Down),
            Request::DpiCycle => self.dpi.step(&mut t, Direction::Cycle),
            Request::DpiShift(dpi) => self.dpi.shift_start(&mut t, *dpi),
            Request::DpiShiftEnd => self.dpi.shift_end(&mut t),
            _ => Ok(()),
        };
        Ok(r?)
    }

    fn detach(&mut self) {
        self.release_side();
        // Arrêt du démon pendant un sniper : on remet le palier d'avant (la souris peut
        // déjà être débranchée, l'échec est alors sans conséquence).
        if self.dpi.shifting()
            && let Ok(mut t) = self.transport()
            && let Err(e) = self.dpi.shift_end(&mut t)
        {
            log::debug!("restauration du DPI : {e}");
        }
        self.dpi = Dpi::default();
        if let Some(engine) = self.engine.take()
            && let Ok(mut e) = engine.lock()
        {
            e.release_all();
        }
        if self.device.take().is_some() {
            log::info!("souris libérée");
        }
    }
}

/// Lit les boutons latéraux capturés et les transmet au moteur. S'arrête quand le nœud
/// disparaît (débranchement) ; le grab est relâché à la destruction de `keys`.
async fn read_side(mut keys: GrabbedKeys, engine: SharedEngine) {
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
                log::warn!("lecture des boutons latéraux interrompue : {e}");
                return;
            }
        }
    }
}

/// Lit la version du firmware (commande de lecture seule). Bloquant : < 10 ms d'ordinaire,
/// ~0,5 s juste après un branchement (la souris démarre), 1 s au plus (timeout).
fn read_firmware(device: &DetectedDevice) -> anyhow::Result<String> {
    let mut t = open_transport(device)?;
    Ok(nxp::read_firmware(&mut t)?.firmware_string())
}

fn open_transport(device: &DetectedDevice) -> anyhow::Result<HidrawTransport> {
    let (Some(cmd), Some(resp)) = (device.command_node(), device.response_node(nxp::CMD_GET))
    else {
        anyhow::bail!("interfaces de commande introuvables");
    };
    Ok(HidrawTransport::open(&cmd.dev_path, &resp.dev_path)?)
}

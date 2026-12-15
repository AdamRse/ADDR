//! Réglages globaux, démarrage automatique, zone de notification et layout clavier.

use std::sync::Arc;

use addr_input::layout::Keymap;

use super::daemon::reload;
use super::{Client, ErrorKind, LayoutInfo, Session, Update};
use crate::autostart;
use crate::settings::Setting;
use crate::tray::{Tray, TrayLabels};

impl<F: Fn(Update)> Client<F> {
    pub(super) async fn set_tray(&self, s: &mut Session, labels: Option<TrayLabels>) {
        if let Some(t) = s.tray.take() {
            t.stop().await;
        }
        if let (Some(labels), Some(b)) = (labels, &s.bus) {
            match Tray::start(&b.conn, labels, s.window_tx.clone()).await {
                Ok(t) => s.tray = Some(t),
                Err(e) => log::warn!("{e}"),
            }
        }
        (self.notify)(Update::TrayActive(s.tray.is_some()));
    }

    pub(super) async fn set_autostart(&self, s: &Session, on: bool) {
        if let Some(b) = &s.bus {
            if let Err(e) = autostart::set(&b.conn, on).await {
                self.error(ErrorKind::Settings, addr_ipc::error_message(&e));
            }
            (self.notify)(Update::Autostart(autostart::state(&b.conn).await));
        }
    }

    pub(super) async fn set_setting(&self, s: &Session, setting: Setting) {
        let daemon = setting.concerns_daemon();
        match self.store.update_config(|c| setting.apply(c)) {
            Ok(config) => {
                (self.notify)(Update::Config(Box::new(config)));
                if daemon {
                    reload(s.bus.as_ref(), s.snap.daemon_running).await;
                }
            }
            Err(e) => self.error(ErrorKind::Settings, e.to_string()),
        }
    }

    /// Relit `config.toml` et l'envoie (fichier illisible : rien, l'erreur est journalisée).
    pub(super) fn send_config(&self) {
        match self.store.read_config() {
            Ok(config) => (self.notify)(Update::Config(Box::new(config))),
            Err(e) => log::warn!("{e}"),
        }
    }

    /// Détecte le layout (réglage manuel, KDE, puis repli), le compile et l'envoie.
    pub(super) async fn send_layout(&self) {
        let manual = self
            .store
            .read_config()
            .ok()
            .and_then(|c| c.keyboard_layout);
        let detected = addr_input::layout::detect(manual.as_ref()).await;
        let keymap = match Keymap::compile(&detected.layout) {
            Ok(k) => k,
            Err(e) => {
                log::warn!("{e} ; layout us utilisé");
                match Keymap::compile(&addr_core::KeyboardLayout::us()) {
                    Ok(k) => k,
                    Err(e) => return log::error!("layout us : {e}"),
                }
            }
        };
        (self.notify)(Update::Layout(LayoutInfo {
            keymap: Arc::new(keymap),
            source: detected.source.to_string(),
        }));
    }
}

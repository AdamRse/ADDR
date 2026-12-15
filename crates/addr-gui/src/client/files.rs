//! Dialogues de fichiers : import, export, image de profil, sauvegarde et restauration.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use addr_core::StoreError;

use super::daemon::reload;
use super::{Bus, Client, Command, ErrorKind, Notice, Session, Update};
use crate::edit::{self, Edit};
use crate::portal::{self, Dialog, FileKind, PortalError};

/// Fichier choisi dans le dialogue : pour quoi faire.
pub(super) enum Purpose {
    Import,
    Image(String),
    Export(Vec<String>),
    Backup,
    Restore,
}

pub(super) type DialogFuture =
    Pin<Box<dyn Future<Output = (Purpose, Result<Option<PathBuf>, PortalError>)>>>;

/// Dialogue à ouvrir pour une commande de fichier (`None` : autre commande).
fn dialog(cmd: Command) -> Option<(Purpose, Dialog)> {
    Some(match cmd {
        Command::Import { title } => {
            let d = Dialog::Open {
                title,
                kind: FileKind::Loadout,
            };
            (Purpose::Import, d)
        }
        Command::ChooseImage { id, title } => {
            let d = Dialog::Open {
                title,
                kind: FileKind::Image,
            };
            (Purpose::Image(id), d)
        }
        Command::Export { ids, title } => {
            let stem = match ids.as_slice() {
                [one] => one.as_str(),
                _ => "loadouts",
            };
            let name = format!("{stem}.{}", addr_core::archive::EXTENSION);
            let d = Dialog::Save {
                title,
                name,
                kind: FileKind::Loadout,
            };
            (Purpose::Export(ids), d)
        }
        Command::Backup { title } => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let name = addr_core::backup::dated_name("addr-backup", now);
            let d = Dialog::Save {
                title,
                name,
                kind: FileKind::Backup,
            };
            (Purpose::Backup, d)
        }
        Command::Restore { title } => {
            let d = Dialog::Open {
                title,
                kind: FileKind::Backup,
            };
            (Purpose::Restore, d)
        }
        _ => return None,
    })
}

impl<F: Fn(Update)> Client<F> {
    /// Ouvre le dialogue d'une commande de fichier (un seul à la fois).
    pub(super) fn choose_file(&self, s: &mut Session, cmd: Command) {
        if let Some((purpose, d)) = dialog(cmd) {
            s.dialog = self.open_dialog(s.bus.as_ref(), purpose, d);
        }
    }

    /// Importe `path` ; un Loadout qui lance des commandes est d'abord soumis à l'humain.
    pub(super) async fn import(
        &self,
        path: &Path,
        allow_commands: bool,
        bus: Option<&Bus>,
        running: bool,
    ) {
        let report = match edit::import(&self.store, path, allow_commands) {
            Ok(report) => report,
            Err(StoreError::CommandsNeedConfirmation(commands)) => {
                return (self.notify)(Update::ConfirmCommands {
                    path: path.to_owned(),
                    commands,
                });
            }
            Err(e) => return self.error(ErrorKind::Import, e.to_string()),
        };
        if let Some(first) = report.imported.first() {
            (self.notify)(Update::Created(first.id.to_string()));
        }
        let notice = match (report.source, report.imported.as_slice()) {
            (None, [one]) => Notice::Imported {
                name: one.name.clone(),
                renamed: one.renamed,
            },
            (source, all) => Notice::ImportedForeign {
                source: source.unwrap_or("ADDR").to_owned(),
                names: all.iter().map(|i| i.name.clone()).collect(),
                warnings: report.warnings,
            },
        };
        (self.notify)(Update::Notice(notice));
        reload(bus, running).await;
    }

    fn open_dialog(&self, bus: Option<&Bus>, purpose: Purpose, d: Dialog) -> Option<DialogFuture> {
        let Some(b) = bus else {
            self.error(ErrorKind::FileDialog, "bus de session introuvable".into());
            return None;
        };
        let conn = b.conn.clone();
        Some(Box::pin(async move {
            (purpose, portal::choose(&conn, d).await)
        }))
    }

    pub(super) async fn file_chosen(
        &self,
        purpose: Purpose,
        chosen: Result<Option<PathBuf>, PortalError>,
        bus: Option<&Bus>,
        running: bool,
    ) {
        let path = match chosen {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(e) => return self.error(ErrorKind::FileDialog, e.to_string()),
        };
        match purpose {
            Purpose::Import => self.import(&path, false, bus, running).await,
            Purpose::Image(id) => {
                let e = Edit::SetImage {
                    id,
                    path: Some(path),
                };
                self.edit(e, bus, running).await;
            }
            Purpose::Export(ids) => match edit::export(&self.store, &ids, &path) {
                Ok(path) => {
                    (self.notify)(Update::Notice(Notice::Exported(path.display().to_string())))
                }
                Err(e) => self.error(ErrorKind::Export, e.to_string()),
            },
            Purpose::Backup => {
                let written = self.store.backup().and_then(|(text, skipped)| {
                    std::fs::write(&path, text)
                        .map(|()| skipped)
                        .map_err(|error| addr_core::StoreError::Io {
                            path: path.clone(),
                            error,
                        })
                });
                match written {
                    Ok(skipped) => (self.notify)(Update::Notice(Notice::BackedUp {
                        path: path.display().to_string(),
                        skipped,
                    })),
                    Err(e) => self.error(ErrorKind::Backup, e.to_string()),
                }
            }
            Purpose::Restore => match self.store.restore_file(&path) {
                Ok(restored) => {
                    let previous = restored.previous.display().to_string();
                    (self.notify)(Update::Notice(Notice::Restored(previous)));
                    reload(bus, running).await;
                }
                Err(e) => self.error(ErrorKind::Restore, e.to_string()),
            },
        }
    }
}

/// Attend la fermeture du dialogue ouvert, sinon jamais.
pub(super) async fn wait_dialog(
    dialog: &mut Option<DialogFuture>,
) -> (Purpose, Result<Option<PathBuf>, PortalError>) {
    match dialog {
        Some(d) => d.as_mut().await,
        None => std::future::pending().await,
    }
}

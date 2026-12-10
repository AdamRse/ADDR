//! Accès au bus D-Bus de session et au démon `addrd`.

use addr_ipc::AddrProxy;
use anyhow::Context;

/// Runtime async minimal (un seul thread) pour les appels D-Bus de la CLI.
pub fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("démarrage du runtime async")
}

/// Connexion au bus de session.
pub async fn session() -> anyhow::Result<zbus::Connection> {
    zbus::Connection::session()
        .await
        .context("bus D-Bus de session injoignable")
}

/// Client du démon, ou `None` s'il ne tourne pas (ou sans bus de session, ex. console SSH).
pub async fn daemon() -> Option<(zbus::Connection, AddrProxy<'static>)> {
    let conn = zbus::Connection::session().await.ok()?;
    let proxy = addr_ipc::connect(&conn).await.ok()??;
    Some((conn, proxy))
}

/// Prévient le démon que les fichiers ont changé (sans effet s'il ne tourne pas).
/// Un échec n'empêche pas la commande de réussir : il est seulement signalé.
pub fn notify_reload() {
    let Ok(rt) = runtime() else { return };
    rt.block_on(async {
        if let Some((_, proxy)) = daemon().await
            && let Err(e) = proxy.reload().await
        {
            eprintln!(
                "Attention : le démon n'a pas pu recharger : {}",
                message(&e)
            );
        }
    });
}

/// Message lisible d'une erreur D-Bus (sans le nom technique de l'erreur).
pub fn message(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(msg), _) => msg.clone(),
        zbus::Error::FDO(fdo) => match fdo.as_ref() {
            zbus::fdo::Error::InvalidArgs(m) | zbus::fdo::Error::Failed(m) => m.clone(),
            other => other.to_string(),
        },
        other => other.to_string(),
    }
}

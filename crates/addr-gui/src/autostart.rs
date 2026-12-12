//! Démarrage du démon à l'ouverture de session, par le gestionnaire systemd de l'utilisateur
//! (D-Bus, sans sudo). Le lien passe par la cible `addr-autostart.target` (`Wants=addrd`),
//! activée pour tous par le paquet : la couper = la **masquer** pour cet utilisateur, ce qui
//! laisse le démon démarrable à la main (bouton « Démarrer le démon »).

/// Cible systemd du démarrage automatique.
const TARGET: &str = "addr-autostart.target";

/// Sens d'un état de fichier d'unité (`GetUnitFileState`) : `Some(activé)`, `None` si
/// inconnu (cible absente d'une ancienne installation…).
pub fn is_enabled(state: &str) -> Option<bool> {
    match state {
        "enabled" | "enabled-runtime" | "linked" | "linked-runtime" | "alias" => Some(true),
        "disabled" | "masked" | "masked-runtime" => Some(false),
        _ => None,
    }
}

async fn manager(conn: &zbus::Connection) -> zbus::Result<zbus::Proxy<'static>> {
    zbus::Proxy::new(
        conn,
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
    )
    .await
}

/// État du démarrage automatique ; `None` si la cible est introuvable.
pub async fn state(conn: &zbus::Connection) -> Option<bool> {
    let m = manager(conn).await.ok()?;
    let state: String = m.call("GetUnitFileState", &(TARGET,)).await.ok()?;
    is_enabled(&state)
}

/// Active (démasque, puis active si personne ne l'a fait) ou coupe (masque) le démarrage
/// automatique pour cet utilisateur.
pub async fn set(conn: &zbus::Connection, on: bool) -> zbus::Result<()> {
    let m = manager(conn).await?;
    // Une liste (`as`) : un tableau de taille fixe serait encodé comme une structure `(s)`.
    let files = vec![TARGET];
    if on {
        let _: Vec<(String, String, String)> = m.call("UnmaskUnitFiles", &(&files, false)).await?;
        let current: String = m.call("GetUnitFileState", &(TARGET,)).await?;
        if current == "disabled" {
            let _: (bool, Vec<(String, String, String)>) =
                m.call("EnableUnitFiles", &(&files, false, false)).await?;
        }
    } else {
        let _: Vec<(String, String, String)> =
            m.call("MaskUnitFiles", &(&files, false, true)).await?;
    }
    // Comme `systemctl`, qui relit les unités après une modification.
    m.call::<_, _, ()>("Reload", &()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sur le bus de session réel ; la cible doit être installée (le test l'active, la coupe,
    /// puis la réactive) : `cargo test -p addr-gui -- --ignored autostart`.
    #[ignore]
    #[test]
    fn autostart_toggles_through_systemd() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let conn = zbus::Connection::session().await.unwrap();
            set(&conn, true).await.unwrap();
            assert_eq!(state(&conn).await, Some(true));
            set(&conn, false).await.unwrap();
            assert_eq!(state(&conn).await, Some(false));
            set(&conn, true).await.unwrap();
            assert_eq!(state(&conn).await, Some(true));
        });
    }

    #[test]
    fn unit_file_states() {
        assert_eq!(is_enabled("enabled"), Some(true));
        assert_eq!(is_enabled("masked"), Some(false));
        assert_eq!(is_enabled("disabled"), Some(false));
        assert_eq!(is_enabled("static"), None);
    }
}

//! Mise à jour automatique (D74) : à l'ouverture, une seule requête à l'API GitHub
//! (dernière release du dépôt). Version plus récente : bandeau « Installer », qui télécharge
//! le `.deb` de l'architecture, vérifie son empreinte (`SHA256SUMS` de la release) et
//! l'installe par `pkexec apt-get` (mot de passe demandé par le système).
//!
//! Vérification seulement pour un paquet installé (`/usr/bin`) et si `check_updates` est
//! actif. Essai sans paquet : `ADDR_GUI_UPDATE_FROM=0.0.1` force la vérification en se
//! faisant passer pour cette version.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, SharedString};

use crate::ui;

/// Nom du fichier des empreintes publié avec chaque release.
const SUMS: &str = "SHA256SUMS";
/// Taille maximale d'un téléchargement (le `.deb` fait une quinzaine de Mo).
const MAX_DOWNLOAD: u64 = 256 * 1024 * 1024;

/// Release publiée, telle que renvoyée par l'API GitHub (champs utiles seulement).
#[derive(Debug, Clone, Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

/// Fichier attaché à une release.
#[derive(Debug, Clone, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Mise à jour disponible.
#[derive(Debug, Clone, PartialEq)]
struct Available {
    version: String,
    /// Nom et adresse du `.deb` de l'architecture, absents si la release n'en a pas.
    deb: Option<(String, String)>,
    /// Adresse de `SHA256SUMS`.
    sums: Option<String>,
}

/// Échec, montré dans un bandeau (la phrase est composée dans Slint, D55).
#[derive(Debug, Clone, PartialEq)]
enum Failure {
    /// GitHub injoignable ou réponse refusée/illisible.
    Check(String),
    /// Pas de paquet pour cette architecture dans la release.
    NoPackage(String),
    /// Téléchargement raté.
    Download(String),
    /// Empreinte absente ou différente : fichier refusé.
    Checksum(String),
    /// Installation refusée par `apt-get` ou `pkexec` absent.
    Install(String),
}

/// Branche le bandeau de mise à jour et lance la vérification si elle est due.
pub fn connect(window: &ui::AppWindow, enabled: bool) {
    let forced = std::env::var("ADDR_GUI_UPDATE_FROM").ok();
    let packaged = std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/"));
    let current = forced
        .clone()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    // Partagé avec le thread de vérification, qui le remplit depuis la boucle de Slint.
    let found: Arc<Mutex<Option<Available>>> = Arc::default();

    let status = window.global::<ui::Status>();
    let weak = window.as_weak();
    let f = Arc::clone(&found);
    status.on_install_update(move || {
        let Some(w) = weak.upgrade() else { return };
        let Some(available) = f.lock().ok().and_then(|a| a.clone()) else {
            return;
        };
        set_state(&w, ui::UpdateState::Downloading);
        let weak = weak.clone();
        std::thread::spawn(move || {
            let result = install(&available, &weak);
            let _ = weak.upgrade_in_event_loop(move |w| match result {
                Ok(true) => set_state(&w, ui::UpdateState::Installed),
                // Mot de passe annulé : on revient simplement au bandeau « disponible ».
                Ok(false) => set_state(&w, ui::UpdateState::Available),
                Err(e) => {
                    set_state(&w, ui::UpdateState::Available);
                    show_failure(&w, e);
                }
            });
        });
    });
    status.on_relaunch(relaunch);

    let checkable = packaged || forced.is_some();
    status.set_update_checkable(checkable);
    let weak = window.as_weak();
    let (c, f) = (current.clone(), Arc::clone(&found));
    status.on_check_update(move || start_check(&weak, c.clone(), Arc::clone(&f), true));
    if enabled && checkable {
        start_check(&window.as_weak(), current, found, false);
    }
}

/// Lance une vérification dans un thread (rien si une est déjà en cours). `manual` : bouton
/// « Vérifier maintenant », qui signale aussi « à jour ».
fn start_check(
    weak: &slint::Weak<ui::AppWindow>,
    current: String,
    found: Arc<Mutex<Option<Available>>>,
    manual: bool,
) {
    let Some(w) = weak.upgrade() else { return };
    let status = w.global::<ui::Status>();
    if status.get_update_checking() {
        return;
    }
    status.set_update_checking(true);
    status.set_update_up_to_date(false);
    if manual {
        status.set_update_error(ui::UpdateError::None);
    }
    let weak = weak.clone();
    std::thread::spawn(move || {
        let result = check(&current);
        let _ = weak.upgrade_in_event_loop(move |w| {
            let status = w.global::<ui::Status>();
            status.set_update_checking(false);
            match result {
                Ok(None) => {
                    log::debug!("aucune mise à jour");
                    status.set_update_up_to_date(manual);
                }
                Ok(Some(available)) => {
                    status.set_update_version(SharedString::from(available.version.as_str()));
                    if let Ok(mut slot) = found.lock() {
                        *slot = Some(available);
                    }
                    // Téléchargement ou installation en cours : le bandeau reste tel quel.
                    if matches!(
                        status.get_update_state(),
                        ui::UpdateState::None | ui::UpdateState::Available
                    ) {
                        set_state(&w, ui::UpdateState::Available);
                    }
                }
                Err(e) => show_failure(&w, e),
            }
        });
    });
}

fn set_state(window: &ui::AppWindow, state: ui::UpdateState) {
    window.global::<ui::Status>().set_update_state(state);
}

fn show_failure(window: &ui::AppWindow, failure: Failure) {
    let (kind, detail) = match failure {
        Failure::Check(d) => (ui::UpdateError::Check, d),
        Failure::NoPackage(d) => (ui::UpdateError::NoPackage, d),
        Failure::Download(d) => (ui::UpdateError::Download, d),
        Failure::Checksum(d) => (ui::UpdateError::Checksum, d),
        Failure::Install(d) => (ui::UpdateError::Install, d),
    };
    log::warn!("mise à jour : {kind:?} : {detail}");
    let status = window.global::<ui::Status>();
    status.set_update_error_detail(detail.into());
    status.set_update_error(kind);
}

/// Client HTTP (TLS en Rust pur, certificats racine embarqués).
fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(concat!("addr-gui/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// Adresse de l'API « dernière release » du dépôt.
fn latest_url() -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_end_matches('/');
    format!(
        "{}/releases/latest",
        repo.replacen("https://github.com/", "https://api.github.com/repos/", 1)
    )
}

/// Interroge GitHub : `None` si aucune release plus récente que `current`.
fn check(current: &str) -> Result<Option<Available>, Failure> {
    let response = agent(Duration::from_secs(15))
        .get(&latest_url())
        .header("Accept", "application/vnd.github+json")
        .call();
    let release: ApiRelease = match response {
        Ok(mut r) => r
            .body_mut()
            .read_json()
            .map_err(|e| Failure::Check(e.to_string()))?,
        // Aucune release publiée : rien à proposer.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(Failure::Check(e.to_string())),
    };
    newer_release(&release, current, deb_arch())
}

/// Compare la release à la version courante et choisit les fichiers de l'architecture.
fn newer_release(
    release: &ApiRelease,
    current: &str,
    arch: &str,
) -> Result<Option<Available>, Failure> {
    let latest = parse_version(&release.tag_name)
        .ok_or_else(|| Failure::Check(format!("version illisible : {}", release.tag_name)))?;
    let own = parse_version(current)
        .ok_or_else(|| Failure::Check(format!("version courante illisible : {current}")))?;
    if latest <= own {
        return Ok(None);
    }
    let version = format!("{}.{}.{}", latest.0, latest.1, latest.2);
    let deb_name = format!("addr_{version}_{arch}.deb");
    let url = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.clone())
    };
    Ok(Some(Available {
        deb: url(&deb_name).map(|u| (deb_name, u)),
        sums: url(SUMS),
        version,
    }))
}

/// `1.2.3` ou `v1.2.3` → (1, 2, 3). Pas de suffixe accepté (`-beta` : refusé).
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let v = (next()?, next()?, next()?);
    parts.next().is_none().then_some(v)
}

/// Architecture au sens Debian du programme en cours.
fn deb_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

/// Empreinte attendue d'un fichier dans un `SHA256SUMS` (`<hex>  <nom>` par ligne).
fn expected_sha(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| hash.to_ascii_lowercase())
    })
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Télécharge, vérifie et installe. `Ok(false)` : authentification annulée.
fn install(available: &Available, weak: &slint::Weak<ui::AppWindow>) -> Result<bool, Failure> {
    let (name, url) = available
        .deb
        .clone()
        .ok_or_else(|| Failure::NoPackage(deb_arch().to_owned()))?;
    let sums_url = available
        .sums
        .as_deref()
        .ok_or_else(|| Failure::Checksum(format!("{SUMS} absent de la release")))?;

    let http = agent(Duration::from_secs(300));
    let download = |url: &str| -> Result<Vec<u8>, Failure> {
        http.get(url)
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec())
            .map_err(|e| Failure::Download(e.to_string()))
    };
    let sums = String::from_utf8_lossy(&download(sums_url)?).into_owned();
    let expected = expected_sha(&sums, &name)
        .ok_or_else(|| Failure::Checksum(format!("{name} absent de {SUMS}")))?;
    let deb = download(&url)?;
    if sha256_hex(&deb) != expected {
        return Err(Failure::Checksum(name));
    }

    let dir = std::env::temp_dir().join(format!("addr-update-{}", std::process::id()));
    let path = dir.join(&name);
    let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &deb));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(Failure::Download(format!("{} : {e}", path.display())));
    }

    let _ = weak.upgrade_in_event_loop(|w| set_state(&w, ui::UpdateState::Installing));
    let result = run_apt(&path);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// `pkexec apt-get install` du fichier (apt installe aussi d'éventuelles nouvelles
/// dépendances). Code 126 de pkexec : fenêtre de mot de passe fermée.
fn run_apt(path: &Path) -> Result<bool, Failure> {
    let output = Command::new("pkexec")
        .args([
            "/usr/bin/apt-get",
            "install",
            "-y",
            "--no-install-recommends",
        ])
        .arg(path)
        .output()
        .map_err(|e| Failure::Install(format!("pkexec : {e}")))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(126) => Ok(false),
        _ => {
            let err = String::from_utf8_lossy(&output.stderr);
            let tail: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
            let detail = tail[tail.len().saturating_sub(3)..].join("\n");
            Err(Failure::Install(if detail.is_empty() {
                output.status.to_string()
            } else {
                detail
            }))
        }
    }
}

/// Relance l'interface (nouvelle version) puis ferme celle-ci.
fn relaunch() {
    // La nouvelle interface prend la place de celle-ci (sinon elle l'afficherait et s'arrêterait).
    let mut command = std::process::Command::new(own_path());
    command.env(crate::instance::REPLACE_ENV, "1");
    match command.spawn() {
        Ok(_) => {
            let _ = slint::quit_event_loop();
        }
        Err(e) => log::warn!("relance de l'interface : {e}"),
    }
}

/// Chemin du programme, sans le « (deleted) » ajouté quand le fichier a été remplacé.
fn own_path() -> PathBuf {
    std::fs::read_link("/proc/self/exe")
        .map(|p| {
            let text = p.to_string_lossy();
            PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text))
        })
        .unwrap_or_else(|_| PathBuf::from("/usr/bin/addr-gui"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, names: &[&str]) -> ApiRelease {
        ApiRelease {
            tag_name: tag.into(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: (*n).into(),
                    browser_download_url: format!("https://x/{n}"),
                })
                .collect(),
        }
    }

    #[test]
    fn versions_are_compared_numerically() {
        assert_eq!(parse_version("v1.10.0"), Some((1, 10, 0)));
        assert_eq!(parse_version("0.2.3"), Some((0, 2, 3)));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("1.2.3-beta"), None);
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
    }

    #[test]
    fn newer_release_picks_the_arch_package() {
        let r = release(
            "v0.2.0",
            &["addr_0.2.0_amd64.deb", "addr_0.2.0_arm64.deb", SUMS],
        );
        let a = newer_release(&r, "0.1.0", "amd64").unwrap().unwrap();
        assert_eq!(a.version, "0.2.0");
        assert_eq!(
            a.deb,
            Some((
                "addr_0.2.0_amd64.deb".into(),
                "https://x/addr_0.2.0_amd64.deb".into()
            ))
        );
        assert_eq!(a.sums.as_deref(), Some("https://x/SHA256SUMS"));
        assert_eq!(newer_release(&r, "0.2.0", "amd64"), Ok(None));
        assert_eq!(newer_release(&r, "0.3.0", "amd64"), Ok(None));
        let none = newer_release(&r, "0.1.0", "riscv64").unwrap().unwrap();
        assert_eq!(none.deb, None);
        assert!(matches!(
            newer_release(&release("latest", &[]), "0.1.0", "amd64"),
            Err(Failure::Check(_))
        ));
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let sums = "ABC123  addr_0.2.0_amd64.deb\ndef456 *addr_0.2.0_arm64.deb\n";
        assert_eq!(
            expected_sha(sums, "addr_0.2.0_amd64.deb").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            expected_sha(sums, "addr_0.2.0_arm64.deb").as_deref(),
            Some("def456")
        );
        assert_eq!(expected_sha(sums, "addr_0.2.0_i386.deb"), None);
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn api_url_targets_the_repository() {
        assert_eq!(
            latest_url(),
            "https://api.github.com/repos/AdamRse/ADDR/releases/latest"
        );
    }
}

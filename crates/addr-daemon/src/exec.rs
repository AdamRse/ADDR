//! Action `Exec` : lancement d'un programme, détaché du démon.
//!
//! Le programme est confié au gestionnaire systemd de l'utilisateur (`systemd-run --user`) :
//! il tourne dans sa propre unité, hors du service `addrd`. Il survit donc à l'arrêt du démon
//! et n'hérite pas de son durcissement (`MemoryDenyWriteExecute` casserait les programmes à
//! JIT, `NoNewPrivileges` empêcherait `pkexec`). Sans systemd, lancement direct en repli.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Commande d'une action `Exec`, préparée au chargement du Loadout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecCommand {
    /// Programme (nom dans le `PATH`, chemin absolu ou `~/…`).
    pub program: String,
    /// Arguments passés tels quels.
    pub args: Vec<String>,
}

impl ExecCommand {
    /// Programme avec `~/` remplacé par le dossier personnel (aucun shell ne le fait ici).
    fn program_path(&self, home: Option<&OsString>) -> OsString {
        match (self.program.strip_prefix("~/"), home) {
            (Some(rest), Some(home)) => PathBuf::from(home).join(rest).into_os_string(),
            _ => self.program.clone().into(),
        }
    }

    /// Arguments de `systemd-run` qui lancent cette commande dans une unité transitoire.
    fn systemd_run_args(&self, home: Option<&OsString>) -> Vec<OsString> {
        let line = addr_core::command::join(&self.program, &self.args);
        let mut out: Vec<OsString> = vec![
            "--user".into(),
            "--collect".into(),
            "--quiet".into(),
            format!("--description=ADDR : {line}").into(),
        ];
        if let Some(home) = home {
            let mut dir = OsString::from("--working-directory=");
            dir.push(home);
            out.push(dir);
        }
        out.push("--".into());
        out.push(self.program_path(home));
        out.extend(self.args.iter().map(OsString::from));
        out
    }
}

/// Lance `cmd` sans attendre sa fin. Les erreurs sont journalisées (le bouton n'a pas
/// d'autre retour). Doit être appelé depuis le runtime tokio (attente de fin en tâche).
pub fn launch(cmd: &ExecCommand) {
    let home = std::env::var_os("HOME");
    let mut run = Command::new("systemd-run");
    run.args(cmd.systemd_run_args(home.as_ref()));
    let child = match spawn(&mut run) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            log::info!("systemd-run absent : lancement direct de {}", cmd.program);
            let mut direct = Command::new(cmd.program_path(home.as_ref()));
            direct.args(&cmd.args).process_group(0);
            if let Some(home) = &home {
                direct.current_dir(home);
            }
            spawn(&mut direct)
        }
        other => other,
    };
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            log::warn!("lancement de {} impossible : {e}", cmd.program);
            return;
        }
    };
    let program = cmd.program.clone();
    // Récupère le code de sortie (pas de processus zombie). `systemd-run` rend la main dès
    // l'unité démarrée ; en repli direct, le thread attend la fin du programme.
    tokio::task::spawn_blocking(move || match child.wait() {
        Ok(status) if !status.success() => log::warn!("{program} : échec ({status})"),
        Err(e) => log::warn!("{program} : {e}"),
        Ok(_) => {}
    });
}

/// Lance sans entrée ni sortie standard (la sortie d'erreur va au journal du démon).
fn spawn(cmd: &mut Command) -> std::io::Result<std::process::Child> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(program: &str, args: &[&str]) -> ExecCommand {
        ExecCommand {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    #[test]
    fn tilde_expands_to_home_only_in_front() {
        let home = OsString::from("/home/u");
        assert_eq!(
            cmd("~/bin/x.sh", &[]).program_path(Some(&home)),
            "/home/u/bin/x.sh"
        );
        assert_eq!(cmd("obs", &[]).program_path(Some(&home)), "obs");
        assert_eq!(cmd("a~/b", &[]).program_path(Some(&home)), "a~/b");
        assert_eq!(cmd("~/x", &[]).program_path(None), "~/x");
    }

    #[test]
    fn systemd_run_gets_the_program_after_double_dash() {
        let home = OsString::from("/home/u");
        let args = cmd("obs", &["--startreplaybuffer", "a b"]).systemd_run_args(Some(&home));
        assert_eq!(
            args,
            [
                "--user",
                "--collect",
                "--quiet",
                "--description=ADDR : obs --startreplaybuffer \"a b\"",
                "--working-directory=/home/u",
                "--",
                "obs",
                "--startreplaybuffer",
                "a b",
            ]
        );
    }
}

//! `addr loadout …` : gestion des Loadouts (fichiers dans `~/.config/addr/loadouts/`).

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use addr_core::store::ImportOptions;
use addr_core::{LoadoutId, Store};
use addr_input::layout::Keymap;
use anyhow::{Context, bail};

/// Sous-commandes de `addr loadout`.
#[derive(clap::Subcommand)]
pub enum Command {
    /// Liste les Loadouts (`*` = actif).
    List,
    /// Crée un Loadout vide, ou une copie d'un autre avec --from.
    New {
        /// Nom affiché (ex. « Counter-Strike 2 »).
        name: String,
        /// Copie les réglages de ce Loadout.
        #[arg(long, value_name = "ID")]
        from: Option<LoadoutId>,
    },
    /// Affiche un Loadout (le Loadout actif par défaut).
    Show {
        /// Identifiant (voir `addr loadout list`).
        id: Option<LoadoutId>,
        /// Affiche le fichier TOML brut.
        #[arg(long)]
        toml: bool,
    },
    /// Renomme un Loadout (son identifiant ne change pas).
    Rename {
        /// Identifiant.
        id: LoadoutId,
        /// Nouveau nom.
        name: String,
    },
    /// Choisit le Loadout actif.
    Use {
        /// Identifiant.
        id: LoadoutId,
    },
    /// Exporte des Loadouts et leurs images dans une archive .addr.
    Export {
        /// Archive à écrire (extension .addr ajoutée si absente).
        file: PathBuf,
        /// Loadouts à exporter ; aucun = tous les Loadouts lisibles.
        ids: Vec<LoadoutId>,
        /// Écrase le fichier s'il existe.
        #[arg(long)]
        force: bool,
    },
    /// Importe une archive .addr, un export ckb-next (.ckb) ou iCue (.cueprofile)
    /// (validé ; renommé en « Nom (2) » si le nom existe).
    Import {
        /// Fichier à importer.
        file: PathBuf,
        /// Nom à donner au Loadout importé (archive d'un seul Loadout).
        #[arg(long)]
        name: Option<String>,
        /// Écrase le Loadout de même nom au lieu de renommer.
        #[arg(long)]
        replace: bool,
        /// Accepte un Loadout qui lance des commandes (action `exec`) : vérifiez-les d'abord.
        #[arg(long)]
        allow_commands: bool,
    },
    /// Supprime un Loadout (« Défaut » est protégé).
    Rm {
        /// Identifiant.
        id: LoadoutId,
    },
}

/// Exécute `addr loadout …`.
pub fn run(cmd: Command) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    match cmd {
        Command::List => list(&store),
        Command::New { name, from } => {
            let id = match from {
                Some(src) => store.duplicate(&src, &name)?,
                None => store.create(&name)?,
            };
            println!("Loadout « {name} » créé : {id}");
            println!("Fichier : {}", store.path_of(&id).display());
            Ok(())
        }
        Command::Show { id, toml } => {
            let id = match id {
                Some(id) => id,
                None => store.active()?,
            };
            if toml {
                print!("{}", store.export(&id)?);
                Ok(())
            } else {
                show(&store, &id)
            }
        }
        Command::Rename { id, name } => {
            store.rename(&id, &name)?;
            println!("{id} s'appelle maintenant « {name} »");
            crate::bus::notify_reload();
            Ok(())
        }
        Command::Use { id } => {
            use_loadout(&store, &id)?;
            println!("Loadout actif : {id}");
            Ok(())
        }
        Command::Export { file, ids, force } => export(&store, ids, file, force),
        Command::Import {
            file,
            name,
            replace,
            allow_commands,
        } => {
            let opts = ImportOptions {
                name,
                replace,
                allow_commands,
            };
            let report = match store.import_any_file(&file, &opts) {
                Err(e @ addr_core::StoreError::CommandsNeedConfirmation(_)) => {
                    anyhow::bail!("{e}\nVérifiez-les, puis relancez avec --allow-commands.")
                }
                r => r?,
            };
            if let Some(source) = report.source {
                println!("Export {source} : {} Loadout(s)", report.imported.len());
            }
            for imported in &report.imported {
                let what = if imported.replaced {
                    "remplacé"
                } else {
                    "importé"
                };
                println!("Loadout « {} » {what} : {}", imported.name, imported.id);
                if imported.renamed {
                    println!(
                        "(renommé : un Loadout portait déjà ce nom ; --replace pour l'écraser)"
                    );
                }
            }
            if !report.warnings.is_empty() {
                println!("À vérifier :");
                for warning in &report.warnings {
                    println!("  - {warning}");
                }
            }
            crate::bus::notify_reload();
            Ok(())
        }
        Command::Rm { id } => {
            store.remove(&id)?;
            println!("Loadout {id} supprimé");
            crate::bus::notify_reload();
            Ok(())
        }
    }
}

/// Choisit le Loadout actif : via le démon s'il tourne (il l'enregistre et l'applique
/// aussitôt), sinon directement dans `config.toml`.
fn use_loadout(store: &Store, id: &LoadoutId) -> anyhow::Result<()> {
    crate::bus::runtime()?.block_on(async {
        match crate::bus::daemon().await {
            Some((_, proxy)) => proxy
                .set_active_loadout(id.as_str())
                .await
                .map_err(|e| anyhow::anyhow!(crate::bus::message(&e))),
            None => Ok(store.set_active(id)?),
        }
    })
}

fn list(store: &Store) -> anyhow::Result<()> {
    let active = store.active()?;
    let entries = store.list()?;
    let id_width = entries.iter().map(|e| e.id.len()).max().unwrap_or(0);
    let name_width = entries
        .iter()
        .filter_map(|e| e.loadout.as_ref().ok())
        .map(|l| l.name.chars().count())
        .max()
        .unwrap_or(0);
    for entry in entries {
        let mark = if entry.id == active.as_str() {
            '*'
        } else {
            ' '
        };
        match entry.loadout {
            Ok(l) => {
                let n = l.bindings.len();
                let plural = if n > 1 { "s" } else { "" };
                println!(
                    "{mark} {:id_width$}  {:name_width$}  {n} binding{plural}",
                    entry.id, l.name
                );
            }
            Err(e) => {
                // Message TOML sur plusieurs lignes : la première suffit (détail via `show`).
                let msg = e.to_string();
                let first = msg.lines().next().unwrap_or_default();
                println!("{mark} {:id_width$}  ⚠ illisible : {first}", entry.id);
            }
        }
    }
    Ok(())
}

fn show(store: &Store, id: &LoadoutId) -> anyhow::Result<()> {
    let l = store.load(id)?;
    let active = if store.active()? == *id {
        " — actif"
    } else {
        ""
    };
    println!("{} ({id}){active}", l.name);
    println!("Fichier  : {}", store.path_of(id).display());
    if !l.window_classes.is_empty() {
        let rules: Vec<String> = l.window_classes.iter().map(ToString::to_string).collect();
        println!("Fenêtres : {}", rules.join(", "));
    }
    for line in crate::dpi::describe(l.dpi.as_ref()) {
        println!("{line}");
    }
    for line in crate::rgb::describe(l.rgb.as_ref()) {
        println!("{line}");
    }
    if l.bindings.is_empty() {
        println!("Aucun binding : tous les boutons gardent leur comportement d'origine.");
        return Ok(());
    }
    // Libellés selon le layout courant ; en cas d'échec, les noms evdev suffisent.
    let km = crate::layout::detect(store)
        .ok()
        .and_then(|d| Keymap::compile(&d.layout).ok());
    match &km {
        Some(km) => println!("Bindings (touches affichées en {}) :", km.layout()),
        None => println!("Bindings :"),
    }
    let label_width = l
        .bindings
        .values()
        .map(|b| b.label.chars().count())
        .max()
        .unwrap_or(0);
    for (button, binding) in &l.bindings {
        let hint = km
            .as_ref()
            .map(|km| crate::layout::action_hint(km, &binding.action))
            .unwrap_or_default();
        println!(
            "  {:<11}  {:<label_width$}  {}{hint}",
            button.id(),
            binding.label,
            binding.action
        );
    }
    println!("Les autres boutons gardent leur comportement d'origine.");
    Ok(())
}

fn export(store: &Store, ids: Vec<LoadoutId>, file: PathBuf, force: bool) -> anyhow::Result<()> {
    let ids = if ids.is_empty() {
        store
            .ids()?
            .into_iter()
            .filter(|id| store.load(id).is_ok())
            .collect()
    } else {
        ids
    };
    let data = store.export_archive(&ids)?;
    let ext = addr_core::archive::EXTENSION;
    let path = if file.extension().is_some_and(|e| e == ext) {
        file
    } else {
        let mut name = file.into_os_string();
        name.push(format!(".{ext}"));
        PathBuf::from(name)
    };
    if path.exists() && !force {
        bail!("{} existe déjà (--force pour l'écraser)", path.display());
    }
    let mut f = fs::File::create(&path).with_context(|| format!("{}", path.display()))?;
    f.write_all(&data)
        .with_context(|| format!("{}", path.display()))?;
    println!(
        "{} Loadout(s) exporté(s) dans {}",
        ids.len(),
        path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::Command;

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        cmd: Command,
    }

    fn parse(args: &[&str]) -> Result<Command, clap::Error> {
        Cli::try_parse_from(std::iter::once("loadout").chain(args.iter().copied())).map(|c| c.cmd)
    }

    #[test]
    fn parses_subcommands() {
        assert!(matches!(parse(&["list"]), Ok(Command::List)));
        assert!(matches!(
            parse(&["new", "Counter-Strike 2", "--from", "default"]),
            Ok(Command::New { from: Some(_), .. })
        ));
        assert!(matches!(
            parse(&["show"]),
            Ok(Command::Show {
                id: None,
                toml: false
            })
        ));
        assert!(matches!(
            parse(&["export", "jeux.addr", "cs2", "dota-2"]),
            Ok(Command::Export { ids, .. }) if ids.len() == 2
        ));
        assert!(matches!(
            parse(&["import", "x.addr", "--replace"]),
            Ok(Command::Import { replace: true, .. })
        ));
        assert!(matches!(parse(&["rm", "cs2"]), Ok(Command::Rm { .. })));
    }

    #[test]
    fn rejects_malformed_ids_before_touching_files() {
        assert!(parse(&["rm", "../etc/passwd"]).is_err());
        assert!(parse(&["show", "Bad Id"]).is_err());
    }
}

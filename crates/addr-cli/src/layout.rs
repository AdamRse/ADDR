//! `addr layout …` : layout clavier détecté, libellés des touches, conversion de texte.

use std::time::Duration;

use addr_core::{Action, KeyCode, KeyboardLayout, StepInput, Store};
use addr_input::layout::{self, Chord, Detected, Keymap, LayoutWatcher, Source};
use anyhow::Context;

/// Sous-commandes de `addr layout` (sans sous-commande : `show`).
#[derive(clap::Subcommand)]
pub enum Command {
    /// Affiche le layout utilisé et d'où il vient.
    Show,
    /// Fixe le layout à la main (prioritaire sur la détection), ou revient à l'automatique.
    Set {
        /// Layout XKB : fr, us, de, de(nodeadkeys), fr:bepo…
        #[arg(required_unless_present = "auto", conflicts_with = "auto")]
        layout: Option<KeyboardLayout>,
        /// Supprime le réglage manuel : détection automatique.
        #[arg(long)]
        auto: bool,
    },
    /// Liste les touches et leur libellé dans le layout.
    Keys(LayoutArg),
    /// Affiche le libellé de touches (ex. KEY_Q → « A » en AZERTY).
    Label {
        /// Noms evdev (KEY_Q, q…).
        #[arg(required = true)]
        keys: Vec<KeyCode>,
        #[command(flatten)]
        layout: LayoutArg,
    },
    /// Montre les touches à frapper pour écrire un texte (séquences « texte »).
    Type {
        /// Texte à convertir.
        text: String,
        #[command(flatten)]
        layout: LayoutArg,
    },
    /// Affiche chaque changement de layout (KDE) jusqu'à Ctrl+C ou --timeout.
    Watch {
        /// Arrêt automatique après N secondes.
        #[arg(long, value_name = "SECONDES")]
        timeout: Option<u64>,
    },
}

/// Option `--layout` commune : remplace le layout détecté pour cette commande.
#[derive(clap::Args)]
pub struct LayoutArg {
    /// Layout à utiliser au lieu du layout détecté (ex. us, de).
    #[arg(long)]
    layout: Option<KeyboardLayout>,
}

/// Exécute une sous-commande `addr layout`.
pub fn run(cmd: Option<Command>) -> anyhow::Result<()> {
    let store = Store::open_default()?;
    match cmd.unwrap_or(Command::Show) {
        Command::Show => show(&store),
        Command::Set { layout, auto } => set(&store, if auto { None } else { layout }),
        Command::Keys(arg) => {
            let km = keymap(&store, arg)?;
            println!("Layout {} :", km.layout());
            for (key, label) in km.keys() {
                println!("  {:<18}  {label}", key.name());
            }
            Ok(())
        }
        Command::Label { keys, layout } => {
            let km = keymap(&store, layout)?;
            for key in keys {
                println!("{:<18}  {}", key.name(), km.label(key));
            }
            Ok(())
        }
        Command::Type { text, layout } => type_text(&store, &text, layout),
        Command::Watch { timeout } => watch(&store, timeout.map(Duration::from_secs)),
    }
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("démarrage du runtime async")
}

/// Layout à utiliser : réglage manuel, sinon détection.
pub fn detect(store: &Store) -> anyhow::Result<Detected> {
    let manual = store.read_config()?.keyboard_layout;
    Ok(runtime()?.block_on(layout::detect(manual.as_ref())))
}

fn keymap(store: &Store, arg: LayoutArg) -> anyhow::Result<Keymap> {
    let layout = match arg.layout {
        Some(l) => l,
        None => detect(store)?.layout,
    };
    Ok(Keymap::compile(&layout)?)
}

fn show(store: &Store) -> anyhow::Result<()> {
    let detected = detect(store)?;
    println!(
        "Layout : {} — source : {}",
        detected.layout, detected.source
    );
    // Vérifie qu'il compile (réglage manuel ou KDE exotiques).
    let km = Keymap::compile(&detected.layout)?;
    let sample: Vec<_> = ["KEY_Q", "KEY_W", "KEY_Y", "KEY_1"]
        .iter()
        .filter_map(|k| k.parse::<KeyCode>().ok())
        .map(|k| format!("{k} → {}", km.label(k)))
        .collect();
    println!("Exemple : {}", sample.join(", "));
    if detected.source == Source::Manual {
        println!("Réglage manuel actif ; `addr layout set --auto` pour revenir à la détection.");
    }
    Ok(())
}

fn set(store: &Store, layout: Option<KeyboardLayout>) -> anyhow::Result<()> {
    match layout {
        Some(l) => {
            // Refuse un layout que xkbcommon ne connaît pas.
            Keymap::compile(&l)?;
            store.set_keyboard_layout(Some(l.clone()))?;
            println!("Layout fixé à {l} (prioritaire sur la détection automatique).");
        }
        None => {
            store.set_keyboard_layout(None)?;
            let d = detect(store)?;
            println!("Détection automatique : {} ({}).", d.layout, d.source);
        }
    }
    Ok(())
}

fn type_text(store: &Store, text: &str, arg: LayoutArg) -> anyhow::Result<()> {
    let km = keymap(store, arg)?;
    println!("Layout {} :", km.layout());
    for ch in text.chars() {
        let shown = match ch {
            '\n' => "\\n".to_owned(),
            ' ' => "espace".to_owned(),
            c => c.to_string(),
        };
        match km.chords_for(ch) {
            Some(chords) => {
                let keys: Vec<_> = chords.iter().map(|c| chord(&km, c)).collect();
                println!("  {shown:<7} {}", keys.join(" puis "));
            }
            None => println!("  {shown:<7} impossible avec ce layout"),
        }
    }
    // Code de sortie en erreur si un caractère manque.
    km.type_text(text)?;
    Ok(())
}

/// `Shift+KEY_1 (1)` : accord lisible, avec le libellé de la touche.
fn chord(km: &Keymap, c: &Chord) -> String {
    let mut s = String::new();
    for m in &c.modifiers {
        s.push_str(&format!("{m}+"));
    }
    format!("{s}{} [{}]", c.key, km.label(c.key))
}

fn watch(store: &Store, timeout: Option<Duration>) -> anyhow::Result<()> {
    let detected = detect(store)?;
    println!(
        "Layout : {} — source : {}",
        detected.layout, detected.source
    );
    if detected.source == Source::Manual {
        println!("Réglage manuel actif : les changements de KDE sont ignorés.");
        return Ok(());
    }
    let rt = runtime()?;
    rt.block_on(async {
        let conn = zbus_session().await?;
        let mut watcher = LayoutWatcher::new(&conn)
            .await
            .context("suivi à chaud indisponible (KDE Plasma requis)")?;
        println!("En écoute (changez de layout dans KDE ; Ctrl+C pour quitter)…");
        let follow = async {
            while let Some(layout) = watcher.next().await {
                println!("→ {layout}");
            }
            println!("KDE a quitté le bus.");
        };
        match timeout {
            Some(t) => {
                if tokio::time::timeout(t, follow).await.is_err() {
                    println!("Fin (timeout).");
                }
            }
            None => follow.await,
        }
        anyhow::Ok(())
    })
}

async fn zbus_session() -> anyhow::Result<zbus::Connection> {
    zbus::Connection::session()
        .await
        .context("bus D-Bus de session injoignable")
}

/// Complément d'affichage d'une action : libellés des touches dans le layout (`[A]`).
pub fn action_hint(km: &Keymap, action: &Action) -> String {
    let keys: Vec<KeyCode> = match action {
        Action::Key { key, .. } => vec![*key],
        Action::Sequence { steps, .. } => {
            let mut keys = Vec::new();
            for s in steps {
                if let StepInput::Key(k) = s.input
                    && !keys.contains(&k)
                {
                    keys.push(k);
                }
            }
            keys
        }
        _ => Vec::new(),
    };
    if keys.is_empty() {
        return String::new();
    }
    let labels: Vec<_> = keys
        .iter()
        .map(|k| format!("{k}={}", km.label(*k)))
        .collect();
    format!("  [{}]", labels.join(", "))
}

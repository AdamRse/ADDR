//! `addr bind` / `addr unbind` : associe une action à un bouton dans un Loadout.
//!
//! Les touches se saisissent par caractère (« a », traduit selon le layout actif : `KEY_Q`
//! en AZERTY) ou par nom evdev (`KEY_Q`, `f5`, `space`). Le Loadout stocke toujours la
//! position physique (D6).

use addr_core::{
    Action, Binding, Button, KeyCode, LoadoutId, Modifier, MouseButton, SequenceMode, Step,
    StepInput, StepKind, Store,
};
use addr_input::layout::{Chord, Keymap};
use anyhow::{Context, bail};

/// Arguments de `addr bind`.
#[derive(clap::Args)]
#[command(after_help = ACTIONS_HELP)]
pub struct BindArgs {
    /// Bouton : side_1…side_12, wheel_click, dpi_up, dpi_down.
    button: Button,
    /// Action (voir ci-dessous).
    #[arg(required = true, num_args = 1..)]
    action: Vec<String>,
    /// Texte affiché pour ce bouton (ex. « Grenade »).
    #[arg(long)]
    label: Option<String>,
    /// Loadout modifié (le Loadout actif par défaut).
    #[arg(long, value_name = "ID")]
    loadout: Option<LoadoutId>,
    /// Mode d'une séquence (`seq`, `text`) : once, while_held, toggle, ou un nombre de répétitions.
    #[arg(long, default_value = "once", value_parser = parse_mode)]
    mode: SequenceMode,
    /// Délai après chaque caractère de `text`, en millisecondes.
    #[arg(long, default_value_t = 0)]
    delay: u32,
}

/// Arguments de `addr unbind`.
#[derive(clap::Args)]
pub struct UnbindArgs {
    /// Bouton qui retrouve son comportement d'origine.
    button: Button,
    /// Loadout modifié (le Loadout actif par défaut).
    #[arg(long, value_name = "ID")]
    loadout: Option<LoadoutId>,
}

const ACTIONS_HELP: &str = "\
Actions :
  key [MODIF+…]TOUCHE      touche, ex. `key g`, `key ctrl+shift+a`, `key KEY_Q`, `key f5`
  mouse BOUTON             left right middle back forward wheel_up wheel_down wheel_left wheel_right
  seq PAS…                 pas `press|release|tap:ENTRÉE[:DÉLAI_MS]`, ENTRÉE = touche ou mouse.BOUTON
                           ex. `seq tap:e:50 tap:r --mode while_held`
  text \"TEXTE\"             tape un texte selon le layout actif (ex. `text \"gg ez\" --delay 20`)
  dpi up|down|cycle        palier DPI
  dpi shift [DPI]          DPI temporaire tant que le bouton est maintenu (sans valeur :
                           sniper du Loadout, `addr dpi sniper`, sinon palier sniper de la souris)
  loadout next|prev|ID     change de Loadout
  exec PROGRAMME [ARG…]    lance un programme, sans shell (pas de |, && ni $VAR), ex.
                           `exec -- obs --startreplaybuffer` ou `exec ~/bin/clip.sh`
                           (`--` avant la commande si elle a des options)
  disabled                 le bouton ne fait plus rien
  default                  comportement d'origine (comme `addr unbind`)
Modificateurs : ctrl shift alt altgr super.
Un caractère seul (« a ») est traduit selon votre layout ; les noms KEY_* sont des positions physiques.";

/// Exécute `addr bind`.
pub fn bind(args: BindArgs) -> anyhow::Result<()> {
    check_supported(args.button)?;
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    let id = match args.loadout {
        Some(id) => id,
        None => store.active()?,
    };
    // Layout actif (la détection retombe sur `us` au pire) : sert aux caractères seuls.
    let keymap = Keymap::compile(&crate::layout::detect(&store)?.layout)?;
    let words: Vec<&str> = args.action.iter().map(String::as_str).collect();
    let opts = SeqOptions {
        mode: args.mode,
        delay_ms: args.delay,
    };
    let action = parse_action(&words, Some(&keymap), opts)?;

    let mut loadout = store.load(&id)?;
    let summary = action.to_string();
    // Sans --label, on garde celui qui existait.
    let label = match args.label {
        Some(l) => l.trim().to_owned(),
        None => loadout
            .bindings
            .get(&args.button)
            .map(|b| b.label.clone())
            .unwrap_or_default(),
    };
    // Comportement d'origine sans label : rien à garder dans le fichier.
    if action == Action::Default && label.is_empty() {
        loadout.bindings.remove(&args.button);
    } else {
        loadout
            .bindings
            .insert(args.button, Binding { label, action });
    }
    store.save(&id, &loadout)?;
    println!("{} ({id}) : {} → {summary}", loadout.name, args.button);
    crate::bus::notify_reload();
    Ok(())
}

/// Exécute `addr unbind`.
pub fn unbind(args: UnbindArgs) -> anyhow::Result<()> {
    let store = Store::open_default().context("ouverture de ~/.config/addr")?;
    let id = match args.loadout {
        Some(id) => id,
        None => store.active()?,
    };
    let mut loadout = store.load(&id)?;
    if loadout.bindings.remove(&args.button).is_none() {
        println!("{} n'avait pas de binding dans {id}", args.button);
        return Ok(());
    }
    store.save(&id, &loadout)?;
    println!(
        "{} ({id}) : {} → comportement d'origine",
        loadout.name, args.button
    );
    crate::bus::notify_reload();
    Ok(())
}

/// Les crans de molette passent par le pointeur, que l'on ne capture jamais (D15).
fn check_supported(button: Button) -> anyhow::Result<()> {
    if matches!(button, Button::WheelUp | Button::WheelDown) {
        bail!(
            "{button} ne peut pas être remappé : la molette passe par le pointeur, qu'ADDR ne \
             capture jamais (pour ne pas risquer de le bloquer)"
        );
    }
    Ok(())
}

/// Options des séquences.
#[derive(Debug, Clone, Copy)]
pub struct SeqOptions {
    /// Mode de déclenchement.
    pub mode: SequenceMode,
    /// Délai après chaque caractère (`text`).
    pub delay_ms: u32,
}

fn parse_mode(s: &str) -> Result<SequenceMode, String> {
    match s {
        "once" => Ok(SequenceMode::Once),
        "while_held" => Ok(SequenceMode::WhileHeld),
        "toggle" => Ok(SequenceMode::Toggle),
        n => n
            .parse()
            .map(SequenceMode::Times)
            .map_err(|_| format!("mode inconnu « {s} » (once, while_held, toggle ou un nombre)")),
    }
}

/// Analyse les mots de l'action. `keymap` sert aux caractères seuls ; sans lui, « a » est
/// compris comme `KEY_A`.
pub fn parse_action(
    words: &[&str],
    keymap: Option<&Keymap>,
    opts: SeqOptions,
) -> anyhow::Result<Action> {
    let Some((&kind, rest)) = words.split_first() else {
        bail!("action manquante");
    };
    let one = |what: &str| -> anyhow::Result<&str> {
        match rest {
            [x] => Ok(*x),
            _ => bail!("`{kind}` attend un seul argument : {what}"),
        }
    };
    let none = || -> anyhow::Result<()> {
        if rest.is_empty() {
            Ok(())
        } else {
            bail!("`{kind}` n'attend pas d'argument")
        }
    };
    Ok(match kind {
        "key" => {
            let chord = parse_combo(one("touche, ex. ctrl+g")?, keymap)?;
            Action::Key {
                key: chord.key,
                modifiers: chord.modifiers,
            }
        }
        "mouse" => Action::MouseButton {
            button: parse_mouse(one("bouton souris")?)?,
        },
        "seq" => {
            if rest.is_empty() {
                bail!("`seq` attend au moins un pas, ex. tap:e:50");
            }
            let mut steps = Vec::new();
            for w in rest {
                parse_step(w, keymap, &mut steps)?;
            }
            Action::Sequence {
                mode: opts.mode,
                steps,
            }
        }
        "text" => {
            let text = one("texte entre guillemets")?;
            let km = keymap.context("layout clavier indisponible pour convertir le texte")?;
            let mut steps = Vec::new();
            for chord in km.type_text(text)? {
                push_chord(&chord, opts.delay_ms, &mut steps);
            }
            Action::Sequence {
                mode: opts.mode,
                steps,
            }
        }
        "dpi" => match rest {
            ["up"] => Action::DpiUp,
            ["down"] => Action::DpiDown,
            ["cycle"] => Action::DpiCycle,
            ["shift"] => Action::DpiShift { dpi: None },
            ["shift", d] => Action::DpiShift {
                dpi: Some(d.parse().with_context(|| format!("DPI invalide « {d} »"))?),
            },
            _ => bail!("`dpi` attend up, down, cycle ou shift [DPI]"),
        },
        "loadout" => match rest {
            ["next"] => Action::LoadoutNext,
            ["prev"] => Action::LoadoutPrev,
            [id] => Action::LoadoutSet { id: id.parse()? },
            _ => bail!("`loadout` attend next, prev ou un identifiant"),
        },
        "exec" => match rest {
            [program, args @ ..] => Action::Exec {
                program: (*program).to_owned(),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
            },
            [] => bail!("`exec` attend un programme, ex. exec -- obs --startreplaybuffer"),
        },
        "disabled" => {
            none()?;
            Action::Disabled
        }
        "default" => {
            none()?;
            Action::Default
        }
        other => bail!("action inconnue « {other} » (voir `addr bind --help`)"),
    })
}

/// `ctrl+shift+a` → touche + modificateurs (ceux du caractère s'ajoutent : « A » = Shift+a).
fn parse_combo(s: &str, keymap: Option<&Keymap>) -> anyhow::Result<Chord> {
    // Le dernier segment est la touche ; « ctrl++ » vise la touche « + ».
    let (mods, key) = match s.strip_suffix("++") {
        Some(m) => (m, "+"),
        None => s.rsplit_once('+').unwrap_or(("", s)),
    };
    let mut chord = parse_key(key, keymap)?;
    for m in mods.split('+').filter(|m| !m.is_empty()) {
        let m = parse_modifier(m)?;
        if !chord.modifiers.contains(&m) {
            chord.modifiers.push(m);
        }
    }
    chord.modifiers.sort();
    Ok(chord)
}

/// Une touche : caractère seul (selon le layout) ou nom evdev.
fn parse_key(s: &str, keymap: Option<&Keymap>) -> anyhow::Result<Chord> {
    let mut chars = s.chars();
    if let (Some(ch), None, Some(km)) = (chars.next(), chars.next(), keymap) {
        return match km.chords_for(ch) {
            Some([chord]) => Ok(chord.clone()),
            Some(_) => bail!(
                "« {ch} » demande une touche morte en {} : utilisez `text` ou le nom KEY_*",
                km.layout()
            ),
            None => bail!("« {ch} » n'existe pas dans le layout {}", km.layout()),
        };
    }
    let key: KeyCode = s.parse()?;
    Ok(Chord {
        key,
        modifiers: Vec::new(),
    })
}

fn parse_modifier(s: &str) -> anyhow::Result<Modifier> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Modifier::Ctrl,
        "shift" | "maj" => Modifier::Shift,
        "alt" => Modifier::Alt,
        "altgr" | "alt_gr" => Modifier::AltGr,
        "super" | "meta" | "win" => Modifier::Super,
        _ => bail!("modificateur inconnu « {s} » (ctrl, shift, alt, altgr, super)"),
    })
}

fn parse_mouse(s: &str) -> anyhow::Result<MouseButton> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "left" => MouseButton::Left,
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        "back" => MouseButton::Back,
        "forward" => MouseButton::Forward,
        "wheel_up" => MouseButton::WheelUp,
        "wheel_down" => MouseButton::WheelDown,
        "wheel_left" => MouseButton::WheelLeft,
        "wheel_right" => MouseButton::WheelRight,
        _ => bail!(
            "bouton souris inconnu « {s} » (left right middle back forward wheel_up wheel_down \
             wheel_left wheel_right)"
        ),
    })
}

/// `tap:e:50`, `press:ctrl`, `release:mouse.left`. Un caractère qui demande des
/// modificateurs (« A ») n'est accepté qu'en `tap` (les modificateurs l'entourent).
fn parse_step(s: &str, keymap: Option<&Keymap>, out: &mut Vec<Step>) -> anyhow::Result<()> {
    let mut parts = s.splitn(3, ':');
    let (Some(kind), Some(input)) = (parts.next(), parts.next()) else {
        bail!("pas invalide « {s} » (attendu press|release|tap:ENTRÉE[:DÉLAI_MS])");
    };
    let delay_ms = match parts.next() {
        Some(d) => d
            .parse()
            .with_context(|| format!("délai invalide dans « {s} »"))?,
        None => 0,
    };
    let kind = match kind {
        "press" => StepKind::Press,
        "release" => StepKind::Release,
        "tap" => StepKind::Tap,
        _ => bail!("pas invalide « {s} » : press, release ou tap"),
    };
    if let Some(b) = input.strip_prefix("mouse.") {
        out.push(Step {
            kind,
            input: StepInput::Button(parse_mouse(b)?),
            delay_ms,
        });
        return Ok(());
    }
    // Modificateur nommé (`press:ctrl`) : sa touche physique.
    let chord = match parse_modifier(input) {
        Ok(m) => Chord {
            key: m.key(),
            modifiers: Vec::new(),
        },
        Err(_) => parse_key(input, keymap)?,
    };
    match (kind, chord.modifiers.is_empty()) {
        (_, true) => out.push(Step {
            kind,
            input: StepInput::Key(chord.key),
            delay_ms,
        }),
        (StepKind::Tap, false) => push_chord(&chord, delay_ms, out),
        _ => bail!(
            "« {input} » demande des modificateurs : utilisez tap, ou press/release sur chaque touche"
        ),
    }
    Ok(())
}

/// Accord → pas : modificateurs enfoncés, touche tapée, modificateurs relâchés ; le délai
/// suit le dernier pas.
fn push_chord(chord: &Chord, delay_ms: u32, out: &mut Vec<Step>) {
    let step = |kind, key| Step {
        kind,
        input: StepInput::Key(key),
        delay_ms: 0,
    };
    for m in &chord.modifiers {
        out.push(step(StepKind::Press, m.key()));
    }
    out.push(step(StepKind::Tap, chord.key));
    for m in chord.modifiers.iter().rev() {
        out.push(step(StepKind::Release, m.key()));
    }
    if let Some(last) = out.last_mut() {
        last.delay_ms = delay_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use addr_core::{ActionKind, KeyboardLayout};

    fn km(layout: &str) -> Keymap {
        let l: KeyboardLayout = layout.parse().unwrap();
        Keymap::compile_with_locale(&l, "fr_FR.UTF-8").unwrap()
    }

    const ONCE: SeqOptions = SeqOptions {
        mode: SequenceMode::Once,
        delay_ms: 0,
    };

    fn parse(words: &str, km: Option<&Keymap>) -> anyhow::Result<Action> {
        let w: Vec<&str> = words.split(' ').collect();
        parse_action(&w, km, ONCE)
    }

    fn key(n: &str) -> KeyCode {
        n.parse().unwrap()
    }

    /// Syntaxe CLI d'une action de chaque type (`match` exhaustif : une nouvelle action
    /// oblige à lui donner une syntaxe ici et dans `parse_action`).
    fn example(kind: ActionKind) -> &'static str {
        match kind {
            ActionKind::Default => "default",
            ActionKind::Disabled => "disabled",
            ActionKind::Key => "key ctrl+g",
            ActionKind::MouseButton => "mouse back",
            ActionKind::Sequence => "seq tap:KEY_E:50",
            ActionKind::DpiUp => "dpi up",
            ActionKind::DpiDown => "dpi down",
            ActionKind::DpiCycle => "dpi cycle",
            ActionKind::DpiShift => "dpi shift 400",
            ActionKind::LoadoutNext => "loadout next",
            ActionKind::LoadoutPrev => "loadout prev",
            ActionKind::LoadoutSet => "loadout cs2",
            ActionKind::Exec => "exec obs",
        }
    }

    #[test]
    fn every_action_kind_has_a_syntax() {
        for kind in ActionKind::ALL {
            let action = parse(example(kind), None).unwrap();
            assert_eq!(action.kind(), kind, "{}", example(kind));
        }
    }

    #[test]
    fn characters_follow_the_layout_and_names_are_physical() {
        let fr = km("fr");
        let us = km("us");
        let k = |a: &str, m: Option<&Keymap>| match parse(a, m).unwrap() {
            Action::Key { key, modifiers } => (key.name(), modifiers),
            other => panic!("{other:?}"),
        };
        assert_eq!(k("key a", Some(&fr)), ("KEY_Q", vec![]));
        assert_eq!(k("key a", Some(&us)), ("KEY_A", vec![]));
        assert_eq!(k("key KEY_Q", Some(&us)), ("KEY_Q", vec![]));
        assert_eq!(k("key f5", None), ("KEY_F5", vec![]));
        assert_eq!(
            k("key ctrl+shift+a", Some(&fr)),
            ("KEY_Q", vec![Modifier::Ctrl, Modifier::Shift])
        );
        // « A » majuscule : Shift ajouté par le layout.
        assert_eq!(k("key A", Some(&fr)), ("KEY_Q", vec![Modifier::Shift]));
        // « 1 » en AZERTY = Shift+KEY_1 ; la position seule s'écrit KEY_1.
        assert_eq!(k("key 1", Some(&fr)), ("KEY_1", vec![Modifier::Shift]));
        assert_eq!(
            k("key ctrl++", Some(&us)),
            ("KEY_EQUAL", vec![Modifier::Ctrl, Modifier::Shift])
        );
        assert!(parse("key ê", Some(&fr)).is_err()); // touche morte
        assert!(parse("key hyper+a", Some(&us)).is_err());
    }

    #[test]
    fn other_actions() {
        assert_eq!(
            parse("mouse back", None).unwrap(),
            Action::MouseButton {
                button: MouseButton::Back
            }
        );
        assert_eq!(parse("dpi cycle", None).unwrap(), Action::DpiCycle);
        assert_eq!(
            parse("dpi shift 400", None).unwrap(),
            Action::DpiShift { dpi: Some(400) }
        );
        assert_eq!(parse("loadout next", None).unwrap(), Action::LoadoutNext);
        assert_eq!(
            parse("loadout cs2", None).unwrap(),
            Action::LoadoutSet {
                id: "cs2".parse().unwrap()
            }
        );
        assert_eq!(
            parse("exec obs --startreplaybuffer", None).unwrap(),
            Action::Exec {
                program: "obs".into(),
                args: vec!["--startreplaybuffer".into()]
            }
        );
        assert!(parse("exec", None).is_err());
        assert_eq!(parse("disabled", None).unwrap(), Action::Disabled);
        assert!(parse("disabled x", None).is_err());
        assert!(parse("teleport", None).is_err());
        assert!(parse("dpi", None).is_err());
    }

    #[test]
    fn sequences() {
        let fr = km("fr");
        let w = [
            "seq",
            "tap:a:50",
            "press:ctrl",
            "tap:mouse.left",
            "release:ctrl",
        ];
        let opts = SeqOptions {
            mode: SequenceMode::WhileHeld,
            delay_ms: 0,
        };
        let Action::Sequence { mode, steps } = parse_action(&w, Some(&fr), opts).unwrap() else {
            panic!();
        };
        assert_eq!(mode, SequenceMode::WhileHeld);
        assert_eq!(
            steps,
            [
                Step {
                    kind: StepKind::Tap,
                    input: StepInput::Key(key("KEY_Q")),
                    delay_ms: 50
                },
                Step {
                    kind: StepKind::Press,
                    input: StepInput::Key(key("KEY_LEFTCTRL")),
                    delay_ms: 0
                },
                Step {
                    kind: StepKind::Tap,
                    input: StepInput::Button(MouseButton::Left),
                    delay_ms: 0
                },
                Step {
                    kind: StepKind::Release,
                    input: StepInput::Key(key("KEY_LEFTCTRL")),
                    delay_ms: 0
                },
            ]
        );
        // « A » en tap : entouré de Shift ; en press : refusé.
        let Action::Sequence { steps, .. } = parse("seq tap:A:10", Some(&fr)).unwrap() else {
            panic!();
        };
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[2].delay_ms, 10);
        assert!(parse("seq press:A", Some(&fr)).is_err());
        assert!(parse("seq tap", None).is_err());
        assert!(parse("seq hold:a", None).is_err());
    }

    #[test]
    fn text_uses_dead_keys_and_delay() {
        let fr = km("fr");
        let opts = SeqOptions {
            mode: SequenceMode::Once,
            delay_ms: 20,
        };
        let Action::Sequence { steps, .. } = parse_action(&["text", "ê"], Some(&fr), opts).unwrap()
        else {
            panic!();
        };
        // ^ (touche morte) puis e, chacun suivi du délai.
        assert_eq!(steps.len(), 2);
        assert!(steps.iter().all(|s| s.delay_ms == 20));
        assert!(parse_action(&["text", "ç"], Some(&km("us")), opts).is_err());
    }

    #[test]
    fn modes() {
        assert_eq!(parse_mode("toggle"), Ok(SequenceMode::Toggle));
        assert_eq!(parse_mode("5"), Ok(SequenceMode::Times(5)));
        assert!(parse_mode("x").is_err());
    }
}

//! Export ckb-next (`.ckb`) : archive zip avec `ckbpkg.metadata` et un `ckbprofileN.ini` par
//! profil (format QSettings). Chaque **mode** d'un profil devient un Loadout.
//!
//! Formats repris des sources de ckb-next (`src/gui/keyaction.cpp`, `kbwindowinfo.h`,
//! `src/daemon/keymap.c`) : touche = nom de position (`f4`), `$macro:+lctrl=1,+s,-s,-lctrl:…`
//! (délais en µs), `$dpi:N`, `$mode:N`, `$program:…`.

use std::collections::BTreeMap;

use super::keys::ckb_key;
use super::{Builder, Conversion, approx_rule, program_stem, zip};
use crate::action::{Action, Modifier, MouseButton, SequenceMode, Step, StepInput, StepKind};
use crate::button::Button;
use crate::keycode::KeyCode;
use crate::window::{MatchKind, WindowRule};

/// Mode ckb-next lu dans le fichier.
#[derive(Default)]
struct Mode {
    name: String,
    keys: Vec<(String, String)>,
    windows_enabled: bool,
    rules: BTreeMap<u32, Rule>,
}

/// Règle de fenêtre ckb-next (`WindowInfo\Rules\N\…`).
#[derive(Default)]
struct Rule {
    kind: u32,
    item: String,
    flags: u32,
    and: bool,
}

const MATCH_CASE_INSENSITIVE: u32 = 1;
const MATCH_PARTIAL: u32 = 2 | 4 | 8; // sous-chaîne, début, fin

/// Convertit l'archive en Loadouts.
pub fn convert(data: &[u8]) -> Result<Conversion, String> {
    let files = zip::entries(data)?;
    let mut out = Conversion::default();
    if let Some((_, meta)) = files.iter().find(|(n, _)| n == "ckbpkg.metadata") {
        let meta = parse_ini(&String::from_utf8_lossy(meta));
        if let Some(model) = meta
            .get("model")
            .filter(|m| !m.eq_ignore_ascii_case("scimitar"))
        {
            out.warnings.push(format!(
                "export prévu pour « {model} » : boutons convertis comme sur une Scimitar"
            ));
        }
    }
    let profiles: Vec<_> = files
        .iter()
        .filter(|(n, _)| n.starts_with("ckbprofile") && n.ends_with(".ini"))
        .map(|(_, text)| parse_ini(&String::from_utf8_lossy(text)))
        .collect();
    if profiles.is_empty() {
        return Err("aucun profil dans l'archive".into());
    }
    let several = profiles.len() > 1;
    for (p, profile) in profiles.iter().enumerate() {
        let profile_name = profile.get("Name").cloned().unwrap_or_default();
        for (index, mode) in modes(profile) {
            let name = if several {
                format!("{profile_name} - {}", mode.name)
            } else {
                mode.name.clone()
            };
            let fallback = format!("ckb-next {} - {}", p + 1, index + 1);
            let mut b = Builder::new(&name, &fallback, &mut out.warnings);
            for (key, value) in &mode.keys {
                bind(&mut b, key, value);
            }
            if mode.windows_enabled {
                add_rules(&mut b, &mode.rules);
            }
            b.finish(&mut out.loadouts);
        }
    }
    Ok(out)
}

/// Regroupe les clés `N\…` par mode, dans l'ordre des numéros.
fn modes(profile: &BTreeMap<String, String>) -> BTreeMap<u32, Mode> {
    let mut modes: BTreeMap<u32, Mode> = BTreeMap::new();
    for (key, value) in profile {
        let mut parts = key.split('\\');
        let Some(index) = parts.next().and_then(|i| i.parse::<u32>().ok()) else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        let mode = modes.entry(index).or_default();
        match rest.as_slice() {
            ["Name"] => mode.name = value.clone(),
            ["Binding", "Keys", button] => mode.keys.push(((*button).to_owned(), value.clone())),
            ["WindowInfo", "enabled"] => mode.windows_enabled = value == "true",
            ["WindowInfo", "Rules", n, field] => {
                let Ok(n) = n.parse() else { continue };
                let rule = mode.rules.entry(n).or_default();
                match *field {
                    "type" => rule.kind = value.parse().unwrap_or(u32::MAX),
                    "item" => rule.item = value.clone(),
                    "flags" => rule.flags = value.parse().unwrap_or(0),
                    "op" => rule.and = value == "1",
                    _ => {}
                }
            }
            _ => {}
        }
    }
    modes
}

fn bind(b: &mut Builder<'_>, key: &str, value: &str) {
    let Some(button) = button(key) else {
        b.warn(format!("bouton « {key} » absent de la Scimitar, ignoré"));
        return;
    };
    match action(value) {
        Ok((action, label)) => b.bind(button, &label, action),
        Err(reason) => b.warn(format!("{button} ignoré : {reason}")),
    }
}

/// Bouton ckb-next → bouton ADDR.
fn button(key: &str) -> Option<Button> {
    Some(match key {
        "mouse1" => Button::Left,
        "mouse2" => Button::Right,
        "mouse3" => Button::WheelClick,
        "wheelup" => Button::WheelUp,
        "wheeldn" => Button::WheelDown,
        "dpiup" => Button::DpiUp,
        "dpidn" => Button::DpiDown,
        _ => {
            let n: u8 = key.strip_prefix("thumb")?.parse().ok()?;
            *Button::ALL
                .get(usize::from(n).checked_add(4)?)
                .filter(|_| (1..=12).contains(&n))?
        }
    })
}

/// Bouton de souris ckb-next (`mouse4`, `wheelup`…) → bouton ADDR.
fn mouse_button(name: &str) -> Option<MouseButton> {
    Some(match name {
        "mouse1" => MouseButton::Left,
        "mouse2" => MouseButton::Right,
        "mouse3" => MouseButton::Middle,
        "mouse4" | "mouse7" => MouseButton::Back,
        "mouse5" | "mouse6" => MouseButton::Forward,
        "wheelup" => MouseButton::WheelUp,
        "wheeldn" => MouseButton::WheelDown,
        "wheellf" => MouseButton::WheelLeft,
        "wheelrg" => MouseButton::WheelRight,
        _ => return None,
    })
}

/// Action ckb-next → (action ADDR, label). Erreur : raison lisible.
fn action(value: &str) -> Result<(Action, String), String> {
    if value.is_empty() {
        return Ok((Action::Disabled, String::new()));
    }
    let Some(special) = value.strip_prefix('$') else {
        if let Some(key) = ckb_key(value) {
            return Ok((
                Action::Key {
                    key,
                    modifiers: Vec::new(),
                },
                String::new(),
            ));
        }
        return mouse_button(value)
            .map(|button| (Action::MouseButton { button }, String::new()))
            .ok_or_else(|| format!("touche « {value} » inconnue"));
    };
    let parts: Vec<&str> = special.split(':').collect();
    let arg = parts.get(1).copied().unwrap_or_default();
    let number = arg
        .split('+')
        .next()
        .unwrap_or_default()
        .parse::<i32>()
        .ok();
    let action = match (parts[0], number) {
        ("macro", _) => {
            let label = parts.get(3).copied().unwrap_or_default().to_owned();
            return Ok((macro_action(arg)?, label));
        }
        ("mode", Some(-1 | -3)) => Action::LoadoutNext,
        ("mode", Some(-2 | -4)) => Action::LoadoutPrev,
        ("mode", Some(n)) => return Err(format!("passage au mode {} non repris", n + 1)),
        ("dpi", Some(-4)) => Action::DpiCycle,
        ("dpi", Some(-2)) => Action::DpiUp,
        ("dpi", Some(-1)) => Action::DpiDown,
        ("dpi", Some(0)) => Action::DpiShift { dpi: None },
        ("dpi", Some(6)) => {
            let dpi = arg.split('+').nth(1).and_then(|x| x.parse().ok());
            Action::DpiShift { dpi }
        }
        ("dpi", _) => return Err("palier DPI non repris".into()),
        ("program", _) => return Err("lancement de programme non pris en charge".into()),
        ("light", _) | ("anim", _) => return Err("action d'éclairage non prise en charge".into()),
        ("lock", _) => return Err("verrouillage Windows non pris en charge".into()),
        (other, _) => return Err(format!("action « ${other} » inconnue")),
    };
    Ok((action, String::new()))
}

/// Macro `+lctrl=1,+s,-s,-lctrl` → combinaison simple si possible, sinon séquence.
fn macro_action(def: &str) -> Result<Action, String> {
    let mut steps = Vec::new();
    for token in def.split(',').filter(|t| !t.is_empty()) {
        let (kind, rest) = match token.split_at(1) {
            ("+", rest) => (StepKind::Press, rest),
            ("-", rest) => (StepKind::Release, rest),
            _ => return Err(format!("macro illisible (« {token} »)")),
        };
        let (name, delay) = rest.split_once('=').unwrap_or((rest, ""));
        let micros: u64 = delay
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        let input = ckb_key(name)
            .map(StepInput::Key)
            .or_else(|| mouse_button(name).map(StepInput::Button))
            .ok_or_else(|| format!("touche « {name} » inconnue dans la macro"))?;
        steps.push(Step {
            kind,
            input,
            delay_ms: u32::try_from(micros.div_ceil(1000)).unwrap_or(u32::MAX),
        });
    }
    // `+mouse1` seul : bouton maintenu tant que le bouton de la souris l'est.
    if let [
        Step {
            kind: StepKind::Press,
            input,
            ..
        },
    ] = steps.as_slice()
    {
        return Ok(match *input {
            StepInput::Key(key) => Action::Key {
                key,
                modifiers: Vec::new(),
            },
            StepInput::Button(button) => Action::MouseButton { button },
        });
    }
    if steps.is_empty() {
        return Err("macro vide".into());
    }
    Ok(shortcut(&steps).unwrap_or(Action::Sequence {
        mode: SequenceMode::Once,
        steps,
    }))
}

/// `+mods…, +touche, -touche, -mods…` sans délai notable → `Action::Key` avec modificateurs.
fn shortcut(steps: &[Step]) -> Option<Action> {
    let split = steps.iter().position(|s| s.kind == StepKind::Release)?;
    let (presses, releases) = steps.split_at(split);
    let keys = |list: &[Step], kind| -> Option<Vec<KeyCode>> {
        list.iter()
            .map(|s| match s.input {
                StepInput::Key(k) if s.kind == kind && s.delay_ms <= 1 => Some(k),
                _ => None,
            })
            .collect()
    };
    let pressed = keys(presses, StepKind::Press)?;
    let mut released = keys(releases, StepKind::Release)?;
    let (&key, mods) = pressed.split_last()?;
    let mut sorted = pressed.clone();
    sorted.sort();
    released.sort();
    if sorted != released || modifier(key).is_some() {
        return None;
    }
    let modifiers = mods
        .iter()
        .map(|&k| modifier(k))
        .collect::<Option<Vec<_>>>()?;
    Some(Action::Key { key, modifiers })
}

fn modifier(key: KeyCode) -> Option<Modifier> {
    Some(match key.name() {
        "KEY_LEFTCTRL" | "KEY_RIGHTCTRL" => Modifier::Ctrl,
        "KEY_LEFTSHIFT" | "KEY_RIGHTSHIFT" => Modifier::Shift,
        "KEY_LEFTALT" => Modifier::Alt,
        "KEY_RIGHTALT" => Modifier::AltGr,
        "KEY_LEFTMETA" | "KEY_RIGHTMETA" => Modifier::Super,
        _ => return None,
    })
}

/// Règles de fenêtre ckb-next → règles ADDR (titre et programme : approximés et signalés).
fn add_rules(b: &mut Builder<'_>, rules: &BTreeMap<u32, Rule>) {
    if rules.values().skip(1).any(|r| r.and) {
        b.warn("conditions de fenêtre « ET » converties en « OU »");
    }
    for rule in rules.values().filter(|r| !r.item.is_empty()) {
        let (converted, origin) = match rule.kind {
            0 => (approx_rule(&rule.item), "titre de fenêtre"),
            1 => (approx_rule(program_stem(&rule.item)), "chemin du programme"),
            2 | 3 => {
                let match_kind = if rule.flags & MATCH_PARTIAL != 0 {
                    MatchKind::Contains
                } else {
                    MatchKind::Exact
                };
                b.rule(WindowRule {
                    class: rule.item.clone(),
                    match_kind,
                    case_sensitive: rule.flags & MATCH_CASE_INSENSITIVE == 0,
                });
                continue;
            }
            _ => {
                b.warn(format!(
                    "règle de fenêtre « {} » de type inconnu, ignorée",
                    rule.item
                ));
                continue;
            }
        };
        if converted.class.is_empty() {
            b.warn(format!(
                "règle de fenêtre « {} » inutilisable, ignorée",
                rule.item
            ));
            continue;
        }
        b.warn(format!(
            "règle « {} » ({origin}) convertie en classe contenant « {} » : à vérifier",
            rule.item, converted.class
        ));
        b.rule(converted);
    }
}

/// Fichier INI QSettings → clés à plat (sections ignorées), valeurs décodées.
fn parse_ini(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(['[', ';', '#']))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), unescape(v.trim())))
        .collect()
}

/// Décode une valeur QSettings : guillemets, `\"`, `\\`, `\n`, `\t`, `\xHHHH`.
fn unescape(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {}
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('x') => {
                    let mut hex = String::new();
                    while hex.len() < 4 && chars.peek().is_some_and(char::is_ascii_hexdigit) {
                        hex.extend(chars.next());
                    }
                    let decoded = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                    out.push(decoded.unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                Some(other) => out.push(other),
                None => {}
            },
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROFILE: &str = r#"[%7BBA7FC152-2D51-4C26-A7A6-A036CC93D924%7D]
0\Binding\KeyMap=SCIMITAR FR
0\Name=Default
0\WindowInfo\enabled=false
1\Binding\Keys\thumb1=f4
1\Binding\Keys\thumb12=k
1\Binding\Keys\mouse1=f1
1\Binding\Keys\mouse3=$dpi:-4
1\Name=Dota 2
1\WindowInfo\Rules\0\flags=0
1\WindowInfo\Rules\0\item=Dota 2
1\WindowInfo\Rules\0\op=0
1\WindowInfo\Rules\0\type=0
1\WindowInfo\enabled=true
2\Binding\Keys\thumb2="$macro:+lctrl=1,+lalt=1,+c=10,-c=1,-lctrl=1,-lalt::Copier chemin d'acc\xe8s:+lctrl"
2\Binding\Keys\thumb5="$macro:+lctrl=1,+s=1,-s=1,-lctrl:::+lctrl"
2\Binding\Keys\thumb3="$macro:+a=50000,-a"
2\Binding\Keys\thumb6=$program:xdotool++0
2\Binding\Keys\thumb11=$macro:+mouse1:::+mouse1
2\Name=VSCode
2\WindowInfo\Rules\0\flags=1
2\WindowInfo\Rules\0\item=code
2\WindowInfo\Rules\0\type=3
2\WindowInfo\enabled=true
CurrentMode={40A5567D}
ModeCount=3
Name=Adam
"#;

    fn convert_profile(deflate: bool) -> Conversion {
        let meta = b"[metadata]\nisMouse=true\nmodel=scimitar\nversion=3\n";
        let data = zip::build(
            &[
                ("ckbpkg.metadata", meta),
                ("ckbprofile0.ini", PROFILE.as_bytes()),
            ],
            deflate,
        );
        convert(&data).unwrap()
    }

    #[test]
    fn converts_modes_bindings_and_rules() {
        let c = convert_profile(true);
        let names: Vec<&str> = c.loadouts.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Dota 2", "VSCode"]);

        let dota = &c.loadouts[0];
        let key = |l: &crate::Loadout, b: Button| l.bindings.get(&b).map(|x| x.action.clone());
        assert_eq!(
            key(dota, Button::Side1),
            Some(Action::Key {
                key: "KEY_F4".parse().unwrap(),
                modifiers: vec![]
            })
        );
        assert!(key(dota, Button::Side12).is_some());
        assert_eq!(key(dota, Button::WheelClick), Some(Action::DpiCycle));
        assert!(!dota.bindings.contains_key(&Button::Left));
        assert_eq!(dota.window_classes, [approx_rule("dota2")]);

        let code = &c.loadouts[1];
        assert_eq!(
            key(code, Button::Side5),
            Some(Action::Key {
                key: "KEY_S".parse().unwrap(),
                modifiers: vec![Modifier::Ctrl]
            })
        );
        let copy = &code.bindings[&Button::Side2];
        assert_eq!(copy.label, "Copier chemin d'accès");
        assert!(matches!(&copy.action, Action::Key { modifiers, .. } if modifiers.len() == 2));
        assert!(!code.bindings.contains_key(&Button::Side6));
        assert_eq!(code.window_classes, [WindowRule::exact("code")]);

        let warnings = c.warnings.join("\n");
        assert!(matches!(
            key(code, Button::Side3),
            Some(Action::Sequence { steps, .. }) if steps[0].delay_ms == 50
        ));
        assert_eq!(
            key(code, Button::Side11),
            Some(Action::MouseButton {
                button: MouseButton::Left
            })
        );
        assert!(warnings.contains("Default : aucun bouton"), "{warnings}");
        assert!(warnings.contains("Dota 2 : left ignoré"), "{warnings}");
        assert!(warnings.contains("titre de fenêtre"), "{warnings}");
        assert!(
            warnings.contains("VSCode : side_6 ignoré : lancement"),
            "{warnings}"
        );
    }

    #[test]
    fn stored_archive_gives_same_result() {
        assert_eq!(
            convert_profile(false).loadouts,
            convert_profile(true).loadouts
        );
    }

    #[test]
    fn rejects_archive_without_profile() {
        let data = zip::build(&[("readme.txt", b"x")], false);
        assert!(convert(&data).is_err());
    }

    #[test]
    fn unescapes_qsettings_values() {
        assert_eq!(unescape(r#""a\"b\\c\xe8""#), "a\"b\\cè");
        assert_eq!(unescape("plain"), "plain");
    }

    #[test]
    fn maps_buttons() {
        assert_eq!(button("thumb1"), Some(Button::Side1));
        assert_eq!(button("thumb12"), Some(Button::Side12));
        assert_eq!(button("thumb13"), None);
        assert_eq!(button("thumb0"), None);
        assert_eq!(button("dpidn"), Some(Button::DpiDown));
        assert_eq!(button("sniper"), None);
    }
}

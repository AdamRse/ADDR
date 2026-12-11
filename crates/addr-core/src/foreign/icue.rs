//! Profil iCue (`.cueprofile`) : XML produit par la bibliothèque cereal.
//!
//! Le profil contient une liste d'actions **par modèle de souris** (`ActionsProperty::Proxy`
//! → `<key>SCIMITAR RGB ELITE</key>`). Chaque action est liée à un bouton (`MouseG1`…).
//! cereal ne nomme un type polymorphe (`KeyRemapAction`) et ne remplit un pointeur partagé
//! qu'à sa première apparition ; les suivantes ne donnent que l'identifiant. On indexe donc
//! tout le document avant de lire les actions.

use std::collections::HashMap;

use roxmltree::{Document, Node};

use super::keys::icue_key;
use super::{Builder, Conversion, approx_rule, program_stem};
use crate::action::Action;
use crate::button::Button;

/// Bit « première apparition » des identifiants cereal.
const NEW_ID: u32 = 0x8000_0000;

/// Index du document : types polymorphes et pointeurs partagés.
#[derive(Default)]
struct Registry<'a, 'i> {
    types: HashMap<u32, String>,
    pointers: HashMap<u32, Node<'a, 'i>>,
}

/// Convertit le profil en un Loadout.
pub fn convert(data: &[u8]) -> Result<Conversion, String> {
    let text = std::str::from_utf8(data).map_err(|_| "texte non UTF-8".to_owned())?;
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("XML invalide ({e})"))?;
    let profile = doc
        .descendants()
        .find(|n| n.has_tag_name("profile"))
        .ok_or("élément <profile> absent")?;
    let registry = index(&doc);
    let (device, actions) = pick_device(&doc).ok_or("aucune action de souris Scimitar")?;

    let mut out = Conversion::default();
    let name = child_text(profile, "name").unwrap_or_default();
    let mut b = Builder::new(name, "iCue", &mut out.warnings);
    if !device.to_uppercase().contains("ELITE") {
        b.warn(format!(
            "boutons repris du profil « {device} » (pas de Scimitar RGB Elite)"
        ));
    }
    for entry in actions.children().filter(Node::is_element) {
        bind(&mut b, &registry, entry);
    }
    if let Some(paths) = profile
        .children()
        .find(|n| n.has_tag_name("linkedProgramsPaths"))
    {
        for path in paths.children().filter_map(|n| n.text()).map(str::trim) {
            if path.is_empty() {
                continue;
            }
            let rule = approx_rule(program_stem(path));
            b.warn(format!(
                "programme Windows « {} » converti en classe contenant « {} » : à vérifier",
                program_stem(path),
                rule.class
            ));
            b.rule(rule);
        }
    }
    b.finish(&mut out.loadouts);
    Ok(out)
}

/// Parcourt tout le document dans l'ordre pour résoudre les identifiants cereal.
fn index<'a, 'i>(doc: &'a Document<'i>) -> Registry<'a, 'i> {
    let mut reg = Registry::default();
    for node in doc.descendants().filter(Node::is_element) {
        if node.has_tag_name("polymorphic_id") {
            let id = node.text().and_then(|t| t.trim().parse::<u32>().ok());
            let name = node
                .next_sibling_element()
                .filter(|n| n.has_tag_name("polymorphic_name"))
                .and_then(|n| n.text());
            if let (Some(id), Some(name)) = (id, name) {
                reg.types.insert(id & !NEW_ID, name.trim().to_owned());
            }
        } else if node.has_tag_name("ptr_wrapper") {
            let id = child_text(node, "id").and_then(|t| t.parse::<u32>().ok());
            let data = node.children().find(|n| n.has_tag_name("data"));
            if let (Some(id), Some(data)) = (id, data) {
                reg.pointers.insert(id & !NEW_ID, data);
            }
        }
    }
    reg
}

/// Liste `<actions>` de la Scimitar Elite (sinon d'une autre Scimitar), avec le nom du modèle.
fn pick_device<'a, 'i>(doc: &'a Document<'i>) -> Option<(&'a str, Node<'a, 'i>)> {
    let devices: Vec<(&str, Node)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("key"))
        .filter_map(|key| {
            let name = key.text()?.trim();
            let value = key.next_sibling_element()?;
            let actions = value.descendants().find(|n| n.has_tag_name("actions"))?;
            (value.has_tag_name("value") && !name.is_empty()).then_some((name, actions))
        })
        .filter(|(name, _)| name.to_uppercase().contains("SCIMITAR"))
        .collect();
    devices
        .iter()
        .find(|(name, _)| name.to_uppercase().contains("ELITE"))
        .or(devices.first())
        .copied()
}

/// Une entrée `<valueN><first>action</first><second>bouton</second></valueN>`.
fn bind(b: &mut Builder<'_>, reg: &Registry<'_, '_>, entry: Node<'_, '_>) {
    let Some(second) = entry.children().find(|n| n.has_tag_name("second")) else {
        return;
    };
    let key = child_text(second, "key").unwrap_or_default();
    let Some(button) = button(key) else {
        b.warn(format!("bouton iCue « {key} » non repris"));
        return;
    };
    let layer = child_text(second, "layer").unwrap_or("StandardLayer");
    let event = child_text(second, "event").unwrap_or("Click");
    if layer != "StandardLayer" || event != "Click" {
        b.warn(format!(
            "{button} : action « {layer} / {event} » non reprise"
        ));
        return;
    }
    let first = entry.children().find(|n| n.has_tag_name("first"));
    match first.map(|f| action(reg, f)) {
        Some(Ok((action, label))) => b.bind(button, &label, action),
        Some(Err(reason)) => b.warn(format!("{button} ignoré : {reason}")),
        None => {}
    }
}

/// Bouton iCue (`MouseG7`) → bouton ADDR.
fn button(key: &str) -> Option<Button> {
    let n: usize = key.strip_prefix("MouseG")?.parse().ok()?;
    (1..=12).contains(&n).then(|| Button::ALL[n + 4])
}

/// Action iCue → (action ADDR, label).
fn action(reg: &Registry<'_, '_>, first: Node<'_, '_>) -> Result<(Action, String), String> {
    let kind = child_text(first, "polymorphic_id")
        .and_then(|t| t.parse::<u32>().ok())
        .and_then(|id| reg.types.get(&(id & !NEW_ID)))
        .map_or("?", String::as_str);
    let wrapper = first.children().find(|n| n.has_tag_name("ptr_wrapper"));
    let data = wrapper.and_then(|w| {
        w.children().find(|n| n.has_tag_name("data")).or_else(|| {
            let id = child_text(w, "id")?.parse::<u32>().ok()?;
            reg.pointers.get(&(id & !NEW_ID)).copied()
        })
    });
    let Some(data) = data else {
        return Err("action illisible".into());
    };
    if kind != "KeyRemapAction" {
        return Err(format!("action iCue « {kind} » non prise en charge"));
    }
    let label = data
        .children()
        .find(|n| n.has_tag_name("base"))
        .and_then(|base| child_text(base, "name"))
        .unwrap_or_default()
        .to_owned();
    let has_stroke = data
        .children()
        .find(|n| n.has_tag_name("keyStroke"))
        .is_some_and(|s| s.children().any(|n| n.is_element()));
    if has_stroke {
        return Err("combinaison de touches iCue non prise en charge".into());
    }
    let name = child_text(data, "keyName").unwrap_or_default();
    let key = icue_key(name).ok_or_else(|| format!("touche iCue « {name} » inconnue"))?;
    Ok((
        Action::Key {
            key,
            modifiers: Vec::new(),
        },
        label,
    ))
}

/// Texte (sans espaces autour) du premier enfant `tag`.
fn child_text<'a>(node: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name(tag))
        .and_then(|n| n.text())
        .map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Action cereal : `kind` n'est nommé qu'à la première apparition (`id` avec `NEW_ID`).
    fn entry(type_id: u32, name: Option<&str>, ptr: u32, key: &str, button: &str) -> String {
        let name = name.map_or(String::new(), |n| {
            format!("<polymorphic_name>{n}</polymorphic_name>")
        });
        format!(
            "<value0><first><polymorphic_id>{type_id}</polymorphic_id>{name}<ptr_wrapper>\
             <id>{ptr}</id><data><base><name>Label {key}</name></base><keyName>{key}</keyName>\
             <keyStroke size=\"dynamic\"/></data></ptr_wrapper></first><second><key>{button}</key>\
             <layer>StandardLayer</layer><event>Click</event></second></value0>"
        )
    }

    fn profile(devices: &str) -> String {
        format!(
            "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<cereal><value0><profile>\
             <name>Dota 2</name><linkedProgramsPaths size=\"dynamic\">\
             <value0>C:/Program Files (x86)/Steam/dota 2 beta/game/bin/win64/dota2.exe</value0>\
             </linkedProgramsPaths><properties>{devices}</properties></profile></value0></cereal>"
        )
    }

    fn device(name: &str, entries: &str) -> String {
        format!(
            "<value0><key>{name}</key><value><data><actions>{entries}</actions></data></value></value0>"
        )
    }

    #[test]
    fn converts_elite_actions_and_program_rule() {
        let pro = device(
            "Scimitar PRO RGB",
            &entry(
                NEW_ID | 15,
                Some("KeyRemapAction"),
                NEW_ID | 1,
                "Z",
                "MouseG1",
            ),
        );
        let elite = device(
            "SCIMITAR RGB ELITE",
            &[
                entry(15, None, NEW_ID | 2, "H", "MouseG7"),
                entry(15, None, NEW_ID | 3, "CommaAndLessThan", "MouseG12"),
                entry(NEW_ID | 16, Some("MacroAction"), NEW_ID | 4, "", "MouseG2"),
                entry(15, None, NEW_ID | 5, "F4", "MouseDpiToggle"),
            ]
            .concat(),
        );
        let xml = profile(&(pro + &elite));
        assert_eq!(
            super::super::detect(xml.as_bytes()),
            Some(super::super::Source::Icue)
        );
        let c = convert(xml.as_bytes()).unwrap();
        let [dota] = c.loadouts.as_slice() else {
            panic!("{c:?}")
        };
        assert_eq!(dota.name, "Dota 2");
        let g7 = &dota.bindings[&Button::Side7];
        assert_eq!(g7.label, "Label H");
        assert_eq!(
            g7.action,
            Action::Key {
                key: "KEY_H".parse().unwrap(),
                modifiers: vec![]
            }
        );
        assert!(dota.bindings.contains_key(&Button::Side12));
        assert!(
            !dota.bindings.contains_key(&Button::Side1),
            "profil PRO ignoré"
        );
        assert_eq!(dota.window_classes, [approx_rule("dota2")]);
        let warnings = c.warnings.join("\n");
        assert!(warnings.contains("MacroAction"), "{warnings}");
        assert!(warnings.contains("MouseDpiToggle"), "{warnings}");
        assert!(warnings.contains("dota2"), "{warnings}");
    }

    #[test]
    fn falls_back_to_other_scimitar_and_warns() {
        let pro = device(
            "Scimitar PRO RGB",
            &entry(
                NEW_ID | 15,
                Some("KeyRemapAction"),
                NEW_ID | 1,
                "Z",
                "MouseG1",
            ),
        );
        let c = convert(profile(&pro).as_bytes()).unwrap();
        assert!(c.loadouts[0].bindings.contains_key(&Button::Side1));
        assert!(c.warnings.iter().any(|w| w.contains("Scimitar PRO RGB")));
    }

    #[test]
    fn rejects_profile_without_scimitar() {
        assert!(convert(profile("").as_bytes()).is_err());
        assert!(convert(b"<?xml version=\"1.0\"?><cereal>").is_err());
    }

    /// Exports réels de l'humain (non versionnés) : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn converts_real_exports_from_data_dir() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.data/");
        for file in ["Export-iCue-Dota-2.cueprofile", "Export-ckb-next.ckb"] {
            let data = std::fs::read(format!("{root}{file}")).unwrap();
            let source = super::super::detect(&data).unwrap();
            let c = super::super::convert(source, &data).unwrap();
            println!("== {file}");
            for l in &c.loadouts {
                println!("{}", crate::format::to_toml(l).unwrap());
            }
            println!("{}", c.warnings.join("\n"));
        }
    }
}

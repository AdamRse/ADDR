//! Page RGB : couleurs du Loadout ouvert et de la souris.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Shared, slint_color, sync_rows};
use crate::client::Command;
use crate::edit::Edit;
use crate::ui;

use crate::lighting;

/// Remplit la page RGB pour le Loadout ouvert (`mouse` : couleurs enregistrées dans la
/// souris, affichées si le Loadout n'a pas les siennes).
pub(super) fn refresh_lighting(
    window: &ui::AppWindow,
    own: Option<&addr_core::RgbSettings>,
    mouse: Option<&addr_core::RgbSettings>,
) {
    let g = window.global::<ui::Rgb>();
    g.set_own(own.is_some_and(|r| !r.is_empty()));
    g.set_mouse_readable(mouse.is_some());
    let views = lighting::zones(&addr_core::RgbSettings::resolve(own, mouse));
    g.set_common_brightness(lighting::common_brightness(&views).map_or(-1, i32::from));
    let rows: Vec<ui::ZoneRow> = views
        .into_iter()
        .map(|z| ui::ZoneRow {
            id: z.zone.key().into(),
            effect: z.effect.into(),
            color: slint_color(z.color),
            shown: slint_color(
                addr_core::Brightness::new(z.brightness)
                    .unwrap_or_default()
                    .scale(z.color),
            ),
            hex: z.color.to_string().into(),
            brightness: i32::from(z.brightness),
        })
        .collect();
    sync_rows(&g.get_zones(), rows, |m| g.set_zones(m));
}

/// Couleurs de départ d'un Loadout sans couleurs : celles de la souris (blanc si inconnues).
fn lighting_base(pages: &Shared) -> addr_core::RgbSettings {
    addr_core::RgbSettings::resolve(None, pages.borrow().snap.mouse_lighting.as_ref())
}

pub(super) fn connect_lighting(window: &ui::AppWindow, pages: &Shared) {
    let g = window.global::<ui::Rgb>();
    let presets: Vec<ui::Swatch> = lighting::PRESETS
        .iter()
        .map(|&c| ui::Swatch {
            color: slint_color(c),
            hex: c.to_string().into(),
        })
        .collect();
    g.set_presets(ModelRc::new(VecModel::from(presets)));
    // Envoie des modifications d'éclairage (zone → effet) pour le Loadout `id` ; une saisie
    // garde l'intensité des zones (`keep`), un import non.
    let edit_with = |pages: &Shared, keep: bool| {
        let p = Rc::clone(pages);
        move |id: slint::SharedString,
              changes: Vec<(addr_core::Zone, Option<addr_core::Lighting>)>| {
            let base = lighting_base(&p);
            p.borrow().send(Command::Edit(Edit::SetLighting {
                id: id.into(),
                changes,
                base,
                keep_brightness: keep,
            }));
        }
    };
    let edit = |pages: &Shared| edit_with(pages, true);
    // Intensité des zones `zones` (curseur d'une zone ou intensité générale).
    let dim = |pages: &Shared| {
        let p = Rc::clone(pages);
        move |id: slint::SharedString, zones: Vec<addr_core::Zone>, percent: i32| {
            let Some(brightness) = lighting::brightness_of(percent) else {
                return;
            };
            let base = lighting_base(&p);
            p.borrow().send(Command::Edit(Edit::SetBrightness {
                id: id.into(),
                zones,
                brightness,
                base,
            }));
        }
    };
    let send = dim(pages);
    g.on_set_brightness(move |id, zone, percent| {
        if let Ok(zone) = zone.parse::<addr_core::Zone>() {
            send(id, vec![zone], percent);
        }
    });
    let send = dim(pages);
    g.on_set_brightness_all(move |id, percent| send(id, lighting::all_zones(), percent));
    let send = edit(pages);
    g.on_set_zone(move |id, zone, effect, hex| {
        let (Ok(zone), Ok(lighting)) = (
            zone.parse::<addr_core::Zone>(),
            lighting::lighting_of(&effect, &hex),
        ) else {
            return false;
        };
        send(id, vec![(zone, lighting)]);
        true
    });
    let send = edit(pages);
    g.on_set_all(move |id, hex| {
        let Ok(lighting) = lighting::lighting_of(lighting::effect::STATIC, &hex) else {
            return false;
        };
        send(
            id,
            lighting::all_zones()
                .into_iter()
                .map(|z| (z, lighting))
                .collect(),
        );
        true
    });
    let send = edit_with(pages, false);
    let p = Rc::clone(pages);
    g.on_import(move |id| {
        let mouse = p.borrow().snap.mouse_lighting.clone();
        if let Some(mouse) = mouse {
            send(id, lighting::import_changes(&mouse));
        }
    });
    let p = Rc::clone(pages);
    g.on_save(move |id| p.borrow().send(Command::SaveLighting(id.into())));
}

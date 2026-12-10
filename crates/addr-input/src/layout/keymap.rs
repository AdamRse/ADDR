//! Keymap compilée : keycode → libellé et caractère → touches, pour un layout donné.
//!
//! Tout est calculé une fois à la compilation (xkbcommon) puis stocké en données Rust :
//! les consultations ne touchent plus xkbcommon et le type est `Send + Sync`.

use std::collections::HashMap;
use std::ffi::OsStr;

use addr_core::{KeyCode, KeyboardLayout, Modifier};
use xkbcommon::xkb;

use super::labels;

/// Règles et modèle XKB utilisés pour compiler (clavier PC 105 touches, cas général en Europe).
const RULES: &str = "evdev";
const MODEL: &str = "pc105";
/// Décalage entre keycode evdev et keycode XKB.
const EVDEV_OFFSET: u32 = 8;

/// Une touche à frapper avec ses modificateurs (ex. `Shift+KEY_1` pour « 1 » en AZERTY).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chord {
    /// Position physique.
    pub key: KeyCode,
    /// Modificateurs à maintenir, triés.
    pub modifiers: Vec<Modifier>,
}

/// Erreurs de compilation ou de conversion.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeymapError {
    /// Layout ou variante absent des données XKB du système.
    #[error("layout « {0} » introuvable dans les données XKB (/usr/share/X11/xkb)")]
    UnknownLayout(KeyboardLayout),
    /// Caractère impossible à taper avec ce layout.
    #[error("le caractère « {ch} » ne peut pas être tapé avec le layout {layout}")]
    Untypable {
        /// Caractère fautif.
        ch: char,
        /// Layout utilisé.
        layout: KeyboardLayout,
    },
}

/// Layout compilé, prêt à traduire.
#[derive(Debug, Clone)]
pub struct Keymap {
    layout: KeyboardLayout,
    labels: HashMap<KeyCode, String>,
    chars: HashMap<char, Vec<Chord>>,
}

impl Keymap {
    /// Compile un layout ; les touches mortes utilisent les tables de composition de la locale
    /// de l'environnement (`LC_ALL`, `LC_CTYPE`, `LANG`).
    pub fn compile(layout: &KeyboardLayout) -> Result<Self, KeymapError> {
        Self::compile_with_locale(layout, &env_locale())
    }

    /// Comme [`Keymap::compile`], avec une locale explicite (ex. `en_US.UTF-8`).
    pub fn compile_with_locale(layout: &KeyboardLayout, locale: &str) -> Result<Self, KeymapError> {
        // Pas de lecture de XKB_DEFAULT_* : le layout demandé est exactement celui compilé.
        let mut ctx = xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES);
        // Un layout inconnu est une erreur normale : pas de messages de xkbcommon sur stderr.
        ctx.set_log_level(xkb::LogLevel::Critical);
        let km = xkb::Keymap::new_from_names(
            &ctx,
            RULES,
            MODEL,
            layout.layout(),
            layout.variant().unwrap_or(""),
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| KeymapError::UnknownLayout(layout.clone()))?;
        // Table absente (locale sans Compose) : pas de touches mortes, le reste fonctionne.
        let compose = xkb::compose::Table::new_from_locale(
            &ctx,
            OsStr::new(locale),
            xkb::compose::COMPILE_NO_FLAGS,
        )
        .ok();
        Ok(Builder::new(&km, compose.as_ref()).finish(layout.clone()))
    }

    /// Layout compilé.
    pub fn layout(&self) -> &KeyboardLayout {
        &self.layout
    }

    /// Libellé affiché pour une position (`KEY_Q` → « A » en AZERTY, « Q » en QWERTY).
    /// Touche absente du layout : nom evdev sans préfixe (`F13`).
    pub fn label(&self, key: KeyCode) -> String {
        self.labels
            .get(&key)
            .cloned()
            .unwrap_or_else(|| labels::fallback(key))
    }

    /// Touches définies par le layout, avec leur libellé, triées par keycode.
    pub fn keys(&self) -> Vec<(KeyCode, &str)> {
        let mut keys: Vec<_> = self.labels.iter().map(|(k, l)| (*k, l.as_str())).collect();
        keys.sort_unstable_by_key(|(k, _)| *k);
        keys
    }

    /// Touches à frapper pour obtenir un caractère (deux accords pour une touche morte).
    /// `\n` correspond à Entrée.
    pub fn chords_for(&self, ch: char) -> Option<&[Chord]> {
        let ch = if ch == '\n' { '\r' } else { ch };
        self.chars.get(&ch).map(Vec::as_slice)
    }

    /// Convertit un texte en suite d'accords ; échoue au premier caractère impossible.
    pub fn type_text(&self, text: &str) -> Result<Vec<Chord>, KeymapError> {
        let mut out = Vec::with_capacity(text.len());
        for ch in text.chars() {
            let chords = self.chords_for(ch).ok_or_else(|| KeymapError::Untypable {
                ch,
                layout: self.layout.clone(),
            })?;
            out.extend_from_slice(chords);
        }
        Ok(out)
    }
}

/// Locale de l'environnement pour la table de composition.
fn env_locale() -> String {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_else(|| "C".to_owned())
}

/// Un caractère accessible directement : touche + modificateurs + keysym (pour la composition).
struct Direct {
    ch: char,
    chord: Chord,
    sym: xkb::Keysym,
    rank: Rank,
}

/// Ordre de préférence quand plusieurs touches donnent le même caractère :
/// bloc principal avant pavé numérique, puis moins de modificateurs, puis plus petit keycode.
type Rank = (bool, usize, u16);

fn rank(chords: &[Chord]) -> Rank {
    let keypad = chords.iter().any(|c| c.key.name().starts_with("KEY_KP"));
    let mods = chords.iter().map(|c| c.modifiers.len()).sum();
    let code = chords.first().map_or(0, |c| c.key.code());
    (keypad, mods, code)
}

struct Builder<'a> {
    km: &'a xkb::Keymap,
    compose: Option<&'a xkb::compose::Table>,
    /// Bit de chaque modificateur réel utilisable ; les autres (Verr. Maj, NumLock) sont exclus.
    mod_bits: Vec<(u32, Modifier)>,
}

impl<'a> Builder<'a> {
    fn new(km: &'a xkb::Keymap, compose: Option<&'a xkb::compose::Table>) -> Self {
        let mod_bits = [
            (xkb::MOD_NAME_CTRL, Modifier::Ctrl),
            (xkb::MOD_NAME_SHIFT, Modifier::Shift),
            (xkb::MOD_NAME_ALT, Modifier::Alt),
            // AltGr = ISO_Level3_Shift, porté par Mod5 dans les keymaps evdev.
            ("Mod5", Modifier::AltGr),
            (xkb::MOD_NAME_LOGO, Modifier::Super),
        ]
        .into_iter()
        .filter_map(|(name, m)| {
            let idx = km.mod_get_index(name);
            (idx < 32).then_some((1u32 << idx, m))
        })
        .collect();
        Self {
            km,
            compose,
            mod_bits,
        }
    }

    /// Convertit un masque en modificateurs ; `None` s'il contient un modificateur exclu.
    fn modifiers(&self, mask: u32) -> Option<Vec<Modifier>> {
        let mut rest = mask;
        let mut mods = Vec::new();
        for &(bit, m) in &self.mod_bits {
            if mask & bit != 0 {
                rest &= !bit;
                mods.push(m);
            }
        }
        mods.sort_unstable();
        (rest == 0).then_some(mods)
    }

    /// Masque le plus simple (moins de modificateurs) qui active ce niveau.
    fn best_modifiers(&self, kc: xkb::Keycode, level: u32) -> Option<Vec<Modifier>> {
        let mut masks = [0; 16];
        let n = self.km.key_get_mods_for_level(kc, 0, level, &mut masks);
        masks[..n.min(masks.len())]
            .iter()
            .filter_map(|&m| self.modifiers(m))
            .min_by_key(Vec::len)
    }

    fn finish(self, layout: KeyboardLayout) -> Keymap {
        let mut labels = HashMap::new();
        let mut directs: Vec<Direct> = Vec::new();
        let mut deads: Vec<(Chord, xkb::Keysym)> = Vec::new();

        let min = self.km.min_keycode().raw().max(EVDEV_OFFSET);
        let max = self.km.max_keycode().raw();
        for raw in min..=max {
            let kc = xkb::Keycode::new(raw);
            let Some(key) = u16::try_from(raw - EVDEV_OFFSET)
                .ok()
                .and_then(KeyCode::from_code)
            else {
                continue;
            };
            if self.km.num_layouts_for_key(kc) == 0 {
                continue;
            }
            let mut level_chars = Vec::new();
            for level in 0..self.km.num_levels_for_key(kc, 0) {
                let &[sym] = self.km.key_get_syms_by_level(kc, 0, level) else {
                    continue;
                };
                if let Some(ch) = typable_char(sym) {
                    level_chars.push(ch);
                }
                let Some(modifiers) = self.best_modifiers(kc, level) else {
                    continue;
                };
                let chord = Chord { key, modifiers };
                if labels::is_dead(sym) {
                    deads.push((chord, sym));
                } else if let Some(ch) = typable_char(sym) {
                    directs.push(Direct {
                        ch,
                        rank: rank(std::slice::from_ref(&chord)),
                        chord,
                        sym,
                    });
                }
            }
            let base = self.km.key_get_syms_by_level(kc, 0, 0).first().copied();
            if let Some(label) = labels::label(key, base, &level_chars, |d| self.compose_space(d)) {
                labels.insert(key, label);
            }
        }

        let mut chars: HashMap<char, (Rank, Vec<Chord>)> = HashMap::new();
        let mut offer = |ch: char, chords: Vec<Chord>, r: Rank| {
            let better = chars.get(&ch).is_none_or(|(old, _)| r < *old);
            if better {
                chars.insert(ch, (r, chords));
            }
        };
        for d in &directs {
            offer(d.ch, vec![d.chord.clone()], d.rank);
        }
        // Touches mortes : seulement pour les caractères absents en frappe directe.
        let direct: std::collections::HashSet<char> = directs.iter().map(|d| d.ch).collect();
        for (dead, dead_sym) in &deads {
            for base in &directs {
                let Some(ch) = self.compose(*dead_sym, base.sym) else {
                    continue;
                };
                if direct.contains(&ch) {
                    continue;
                }
                let chords = vec![dead.clone(), base.chord.clone()];
                let r = rank(&chords);
                offer(ch, chords, r);
            }
        }

        Keymap {
            layout,
            labels,
            chars: chars.into_iter().map(|(c, (_, v))| (c, v)).collect(),
        }
    }

    /// Résultat de « touche morte puis touche », s'il donne un seul caractère.
    fn compose(&self, dead: xkb::Keysym, base: xkb::Keysym) -> Option<char> {
        let table = self.compose?;
        let mut state = xkb::compose::State::new(table, xkb::compose::STATE_NO_FLAGS);
        state.feed(dead);
        state.feed(base);
        if state.status() != xkb::compose::Status::Composed {
            return None;
        }
        single_char(&state.utf8()?)
    }

    /// Caractère visible d'une touche morte (« ^ » pour `dead_circumflex`), via « morte + espace ».
    fn compose_space(&self, dead: xkb::Keysym) -> Option<char> {
        self.compose(dead, xkb::Keysym::from(xkb::keysyms::KEY_space))
    }
}

/// Caractère produit par un keysym, s'il est tapable dans un texte (imprimable, espace,
/// tabulation ou Entrée).
fn typable_char(sym: xkb::Keysym) -> Option<char> {
    let ch = single_char(&xkb::keysym_to_utf8(sym))?;
    (!ch.is_control() || matches!(ch, '\r' | '\t')).then_some(ch)
}

fn single_char(s: &str) -> Option<char> {
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Modifier::{AltGr, Shift};

    fn km(name: &str) -> Keymap {
        Keymap::compile_with_locale(&name.parse().unwrap(), "en_US.UTF-8").unwrap()
    }

    fn key(name: &str) -> KeyCode {
        name.parse().unwrap()
    }

    fn chord(name: &str, modifiers: &[Modifier]) -> Chord {
        Chord {
            key: key(name),
            modifiers: modifiers.to_vec(),
        }
    }

    fn chords(km: &Keymap, ch: char) -> Vec<Chord> {
        km.chords_for(ch).unwrap_or_default().to_vec()
    }

    #[test]
    fn labels_follow_the_layout() {
        let (fr, us, de) = (km("fr"), km("us"), km("de"));
        // Même position physique, libellé différent.
        assert_eq!(fr.label(key("KEY_Q")), "A");
        assert_eq!(us.label(key("KEY_Q")), "Q");
        assert_eq!(de.label(key("KEY_Q")), "Q");
        assert_eq!(fr.label(key("KEY_W")), "Z");
        assert_eq!(fr.label(key("KEY_A")), "Q");
        assert_eq!(fr.label(key("KEY_SEMICOLON")), "M");
        assert_eq!(de.label(key("KEY_Y")), "Z");
        assert_eq!(de.label(key("KEY_Z")), "Y");
        assert_eq!(us.label(key("KEY_Y")), "Y");
        // Rangée des chiffres : caractère sans modificateur.
        assert_eq!(fr.label(key("KEY_1")), "&");
        assert_eq!(fr.label(key("KEY_2")), "É");
        assert_eq!(us.label(key("KEY_1")), "1");
        // « ß » n'a pas de majuscule simple : gardé tel quel.
        assert_eq!(de.label(key("KEY_MINUS")), "ß");
        // Touches mortes : caractère visible.
        assert_eq!(fr.label(key("KEY_LEFTBRACE")), "^");
        assert_eq!(de.label(key("KEY_GRAVE")), "^");
        assert_eq!(de.label(key("KEY_EQUAL")), "´");
    }

    #[test]
    fn special_keys_have_readable_labels() {
        let fr = km("fr");
        assert_eq!(fr.label(key("KEY_ENTER")), "Entrée");
        assert_eq!(fr.label(key("KEY_SPACE")), "Espace");
        assert_eq!(fr.label(key("KEY_LEFTSHIFT")), "Maj gauche");
        assert_eq!(fr.label(key("KEY_RIGHTALT")), "AltGr");
        assert_eq!(km("us").label(key("KEY_RIGHTALT")), "Alt droit");
        assert_eq!(fr.label(key("KEY_F5")), "F5");
        assert_eq!(fr.label(key("KEY_KP1")), "Pavé 1");
        assert_eq!(fr.label(key("KEY_KPSLASH")), "Pavé /");
        assert_eq!(fr.label(key("KEY_UP")), "↑");
        // Sans caractère ni nom connu : nom evdev.
        assert_eq!(fr.label(key("KEY_MACRO1")), "MACRO1");
    }

    #[test]
    fn chars_to_chords_azerty() {
        let fr = km("fr");
        assert_eq!(chords(&fr, 'a'), [chord("KEY_Q", &[])]);
        assert_eq!(chords(&fr, 'A'), [chord("KEY_Q", &[Shift])]);
        assert_eq!(chords(&fr, '1'), [chord("KEY_1", &[Shift])]);
        assert_eq!(chords(&fr, 'é'), [chord("KEY_2", &[])]);
        assert_eq!(chords(&fr, '@'), [chord("KEY_0", &[AltGr])]);
        assert_eq!(chords(&fr, ' '), [chord("KEY_SPACE", &[])]);
        assert_eq!(chords(&fr, '\n'), [chord("KEY_ENTER", &[])]);
        // Touche morte : ^ puis e.
        assert_eq!(
            chords(&fr, 'ê'),
            [chord("KEY_LEFTBRACE", &[]), chord("KEY_E", &[])]
        );
        assert_eq!(
            chords(&fr, 'Ë'),
            [chord("KEY_LEFTBRACE", &[Shift]), chord("KEY_E", &[Shift])]
        );
    }

    #[test]
    fn chars_to_chords_qwerty_and_qwertz() {
        let (us, de) = (km("us"), km("de"));
        assert_eq!(chords(&us, 'a'), [chord("KEY_A", &[])]);
        assert_eq!(chords(&us, '1'), [chord("KEY_1", &[])]);
        assert_eq!(chords(&us, '@'), [chord("KEY_2", &[Shift])]);
        assert!(us.chords_for('é').is_none());
        assert_eq!(chords(&de, 'z'), [chord("KEY_Y", &[])]);
        assert_eq!(chords(&de, 'y'), [chord("KEY_Z", &[])]);
        assert_eq!(chords(&de, '@'), [chord("KEY_Q", &[AltGr])]);
        assert_eq!(chords(&de, 'ü'), [chord("KEY_LEFTBRACE", &[])]);
        assert_eq!(
            chords(&de, 'é'),
            [chord("KEY_EQUAL", &[]), chord("KEY_E", &[])]
        );
    }

    #[test]
    fn type_text_reports_the_bad_char() {
        let fr = km("fr");
        let typed = fr.type_text("Où ?").unwrap();
        assert_eq!(typed.len(), 4);
        assert_eq!(typed[0], chord("KEY_O", &[Shift]));
        assert_eq!(
            km("us").type_text("çà"),
            Err(KeymapError::Untypable {
                ch: 'ç',
                layout: "us".parse().unwrap()
            })
        );
    }

    #[test]
    fn variants_and_unknown_layouts() {
        // Sans touches mortes, « ^ » est direct et « ê » n'est plus composable via ^.
        let de = km("de(nodeadkeys)");
        assert_eq!(de.label(key("KEY_GRAVE")), "^");
        assert_eq!(chords(&de, '^'), [chord("KEY_GRAVE", &[])]);
        assert!(matches!(
            Keymap::compile_with_locale(&"zz".parse().unwrap(), "C"),
            Err(KeymapError::UnknownLayout(_))
        ));
        assert!(Keymap::compile_with_locale(&"fr(nope)".parse().unwrap(), "C").is_err());
    }

    #[test]
    fn works_without_compose_table() {
        let fr = Keymap::compile_with_locale(&"fr".parse().unwrap(), "xx_INVALID").unwrap();
        assert_eq!(fr.label(key("KEY_Q")), "A");
        assert!(fr.chords_for('a').is_some());
    }
}

//! Recherche de Loadouts par nom : sans casse ni accents (« defaut » trouve « Défaut »).

/// Ramène un texte à une forme comparable : minuscules, accents latins retirés.
fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let base = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.push_str(base);
    }
    out
}

/// Vrai si `name` contient la recherche `query` (sans casse ni accents, espaces du bord
/// ignorés). Une recherche vide garde tout.
pub fn matches(name: &str, query: &str) -> bool {
    let query = query.trim();
    query.is_empty() || fold(name).contains(&fold(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_keeps_everything() {
        assert!(matches("Défaut", ""));
        assert!(matches("Défaut", "   "));
    }

    #[test]
    fn ignores_case_and_accents() {
        assert!(matches("Défaut", "defaut"));
        assert!(matches("defaut", "DÉF"));
        assert!(matches("Cœur", "coeur"));
        assert!(matches("Blender 3D", " der 3 "));
    }

    #[test]
    fn rejects_other_names() {
        assert!(!matches("Défaut", "jeu"));
        assert!(!matches("Blender", "blender2"));
    }
}

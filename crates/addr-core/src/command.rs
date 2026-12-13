//! Ligne de commande de l'action `Exec` : découpage et assemblage **sans shell**.
//!
//! Règles (sous-ensemble prévisible de celles d'un shell) : les espaces séparent les mots ;
//! `"…"` groupe un mot où `\"` et `\\` sont échappés ; `'…'` groupe un mot sans échappement ;
//! hors guillemets, `\` échappe le caractère suivant. Pas de variable, de tube ni de `&&`.

use std::fmt;

/// Ligne de commande mal formée.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CommandLineError {
    /// Aucun mot.
    #[error("commande vide")]
    Empty,
    /// Guillemet ouvert jamais fermé.
    #[error("guillemet non fermé")]
    UnclosedQuote,
    /// `\` en fin de ligne.
    #[error("barre oblique inverse en fin de commande")]
    TrailingBackslash,
}

/// Découpe `line` en programme + arguments.
pub fn split(line: &str) -> Result<(String, Vec<String>), CommandLineError> {
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\\' => {
                word.push(chars.next().ok_or(CommandLineError::TrailingBackslash)?);
                in_word = true;
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next().ok_or(CommandLineError::UnclosedQuote)? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next().ok_or(CommandLineError::UnclosedQuote)? {
                        '"' => break,
                        '\\' => match chars.next().ok_or(CommandLineError::UnclosedQuote)? {
                            c @ ('"' | '\\') => word.push(c),
                            c => {
                                word.push('\\');
                                word.push(c);
                            }
                        },
                        c => word.push(c),
                    }
                }
            }
            c => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    let mut words = words.into_iter();
    let program = words.next().ok_or(CommandLineError::Empty)?;
    Ok((program, words.collect()))
}

/// Assemble programme + arguments en une ligne que [`split`] relit à l'identique.
pub fn join(program: &str, args: &[String]) -> String {
    let mut out = String::new();
    for (i, word) in std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .enumerate()
    {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&Quoted(word).to_string());
    }
    out
}

/// Mot entre guillemets doubles s'il contient un caractère spécial.
struct Quoted<'a>(&'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let plain = !self.0.is_empty()
            && !self
                .0
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
        if plain {
            return f.write_str(self.0);
        }
        f.write_str("\"")?;
        for c in self.0.chars() {
            if matches!(c, '"' | '\\') {
                f.write_str("\\")?;
            }
            write!(f, "{c}")?;
        }
        f.write_str("\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        let (p, mut a) = split(line).unwrap();
        a.insert(0, p);
        a
    }

    #[test]
    fn splits_like_a_simple_shell() {
        assert_eq!(
            words("obs  --startreplaybuffer "),
            ["obs", "--startreplaybuffer"]
        );
        assert_eq!(
            words(r#""Mon script.sh" 'a b' c\ d"#),
            ["Mon script.sh", "a b", "c d"]
        );
        assert_eq!(
            words(r#"echo "dit \"oui\" \n" ''"#),
            ["echo", r#"dit "oui" \n"#, ""]
        );
        assert_eq!(words("echo $HOME | wc"), ["echo", "$HOME", "|", "wc"]);
    }

    #[test]
    fn rejects_malformed_lines() {
        assert_eq!(split("  "), Err(CommandLineError::Empty));
        assert_eq!(split("echo \"a"), Err(CommandLineError::UnclosedQuote));
        assert_eq!(split("echo 'a"), Err(CommandLineError::UnclosedQuote));
        assert_eq!(split("echo a\\"), Err(CommandLineError::TrailingBackslash));
    }

    #[test]
    fn join_round_trips() {
        let args: Vec<String> = ["a b", "", r#"x"y\z"#, "it's", "plain"]
            .map(String::from)
            .into();
        let line = join("/opt/my app/run", &args);
        assert_eq!(line, r#""/opt/my app/run" "a b" "" "x\"y\\z" "it's" plain"#);
        assert_eq!(split(&line).unwrap(), ("/opt/my app/run".into(), args));
    }
}

//! Just enough shell parsing to find search commands in a command line and
//! read their arguments. It splits on the usual operators and honours quotes
//! and backslashes. It does not expand anything.

/// One simple command of a command line.
#[derive(Debug, PartialEq, Eq)]
pub struct Simple {
    pub words: Vec<String>,
    /// Its input comes from the command before it, through a pipe.
    pub piped: bool,
}

/// Splits a command line into simple commands. Substitutions and subshells
/// count as separate commands.
pub fn commands(line: &str) -> Vec<Simple> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut piped = false;
    let mut chars = line.chars().peekable();
    let flush_word = |word: &mut String, in_word: &mut bool, words: &mut Vec<String>| {
        if *in_word {
            words.push(std::mem::take(word));
            *in_word = false;
        }
    };
    let end =
        |words: &mut Vec<String>, piped: &mut bool, next_piped: bool, out: &mut Vec<Simple>| {
            if !words.is_empty() {
                out.push(Simple {
                    words: std::mem::take(words),
                    piped: *piped,
                });
            }
            *piped = next_piped;
        };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    word.push(q);
                }
            }
            '"' => {
                in_word = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => {
                            if let Some(n) = chars.next() {
                                if !matches!(n, '"' | '\\' | '$' | '`') {
                                    word.push('\\');
                                }
                                word.push(n);
                            }
                        }
                        _ => word.push(q),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(n) = chars.next() {
                    if n != '\n' {
                        word.push(n);
                    }
                }
            }
            ' ' | '\t' => flush_word(&mut word, &mut in_word, &mut words),
            '|' => {
                flush_word(&mut word, &mut in_word, &mut words);
                let or = chars.peek() == Some(&'|');
                if or {
                    chars.next();
                }
                end(&mut words, &mut piped, !or, &mut out);
            }
            ';' | '\n' | '&' | '(' | ')' | '`' => {
                flush_word(&mut word, &mut in_word, &mut words);
                if c == '&' && chars.peek() == Some(&'&') {
                    chars.next();
                }
                end(&mut words, &mut piped, false, &mut out);
            }
            '$' if chars.peek() == Some(&'(') => {
                chars.next();
                flush_word(&mut word, &mut in_word, &mut words);
                end(&mut words, &mut piped, false, &mut out);
            }
            '<' | '>' => {
                // A redirection: drop it and its target, they are not arguments.
                flush_word(&mut word, &mut in_word, &mut words);
                while chars.peek().is_some_and(|n| matches!(n, '<' | '>' | '&')) {
                    chars.next();
                }
                while chars.peek() == Some(&' ') {
                    chars.next();
                }
                while chars
                    .peek()
                    .is_some_and(|n| !matches!(n, ' ' | '\t' | ';' | '|' | '&' | '\n' | ')'))
                {
                    chars.next();
                }
            }
            _ => {
                in_word = true;
                word.push(c);
            }
        }
    }
    flush_word(&mut word, &mut in_word, &mut words);
    end(&mut words, &mut piped, false, &mut out);
    out
}

/// Quotes a word for a POSIX shell when it needs it.
pub fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '_' | '-' | '.' | '/' | ':' | '=' | ',' | '+' | '@')
        });
    if plain {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<(Vec<&'static str>, bool)> {
        commands(line)
            .into_iter()
            .map(|s| {
                (
                    s.words
                        .into_iter()
                        .map(|w| &*Box::leak(w.into_boxed_str()))
                        .collect(),
                    s.piped,
                )
            })
            .collect()
    }

    #[test]
    fn splits_and_quotes() {
        assert_eq!(
            words(r#"cd src && grep -rn "fn main" . | head -5; echo 'a b' > out.txt"#),
            vec![
                (vec!["cd", "src"], false),
                (vec!["grep", "-rn", "fn main", "."], false),
                (vec!["head", "-5"], true),
                (vec!["echo", "a b"], false),
            ]
        );
        assert_eq!(
            words("a || b"),
            vec![(vec!["a"], false), (vec!["b"], false)]
        );
        assert_eq!(
            words("x=$(rg foo)"),
            vec![(vec!["x="], false), (vec!["rg", "foo"], false)]
        );
        assert_eq!(
            words(r"grep a\ b f"),
            vec![(vec!["grep", "a b", "f"], false)]
        );
        assert_eq!(quote("fn main"), "'fn main'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("src/lib.rs"), "src/lib.rs");
    }
}

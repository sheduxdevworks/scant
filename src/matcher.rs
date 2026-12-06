//! One interface over two engines. The default engine is the fast regex crate.
//! The Perl-style engine (fancy-regex) adds lookaround and backreferences and
//! only works on valid UTF-8 files.

use regex::bytes::{Regex, RegexBuilder};

pub type Span = (usize, usize);

pub struct MatchSpec {
    pub pattern: String,
    pub case_insensitive: bool,
    pub perl: bool,
}

pub enum Matcher {
    Fast(Regex),
    Perl(fancy_regex::Regex),
}

impl Matcher {
    pub fn build(spec: &MatchSpec) -> Result<Matcher, String> {
        if spec.perl {
            let flags = if spec.case_insensitive {
                "(?mi)"
            } else {
                "(?m)"
            };
            return fancy_regex::RegexBuilder::new(&format!("{flags}{}", spec.pattern))
                .backtrack_limit(1_000_000)
                .build()
                .map(Matcher::Perl)
                .map_err(|e| e.to_string());
        }
        RegexBuilder::new(&spec.pattern)
            .case_insensitive(spec.case_insensitive)
            .multi_line(true)
            .build()
            .map(Matcher::Fast)
            .map_err(|e| e.to_string())
    }

    /// Cheap whole-file check before any per-line work.
    pub fn is_match(&self, data: &[u8]) -> bool {
        match self {
            Matcher::Fast(re) => re.is_match(data),
            Matcher::Perl(re) => {
                std::str::from_utf8(data).is_ok_and(|s| re.is_match(s).unwrap_or(false))
            }
        }
    }

    /// Ties the matcher to one file. None when the engine cannot read it.
    pub fn bind<'a>(&'a self, data: &'a [u8]) -> Option<Bound<'a>> {
        let text = match self {
            Matcher::Fast(_) => None,
            Matcher::Perl(_) => Some(std::str::from_utf8(data).ok()?),
        };
        Some(Bound {
            matcher: self,
            data,
            text,
        })
    }
}

pub struct Bound<'a> {
    matcher: &'a Matcher,
    data: &'a [u8],
    text: Option<&'a str>,
}

impl Bound<'_> {
    pub fn find_at(&self, pos: usize) -> Option<Span> {
        match (self.matcher, self.text) {
            (Matcher::Fast(re), _) => re.find_at(self.data, pos).map(|m| (m.start(), m.end())),
            (Matcher::Perl(re), Some(text)) => re
                .find_from_pos(text, pos)
                .ok()
                .flatten()
                .map(|m| (m.start(), m.end())),
            _ => None,
        }
    }

    pub fn find_line(&self, line: &[u8]) -> Option<Span> {
        self.spans(line).into_iter().next()
    }

    pub fn spans(&self, text: &[u8]) -> Vec<Span> {
        match self.matcher {
            Matcher::Fast(re) => re.find_iter(text).map(|m| (m.start(), m.end())).collect(),
            Matcher::Perl(re) => {
                let s = String::from_utf8_lossy(text);
                re.find_iter(s.as_ref())
                    .filter_map(Result::ok)
                    .map(|m| (m.start(), m.end()))
                    .collect()
            }
        }
    }

    pub fn replace(&self, text: &[u8], with: &str) -> Vec<u8> {
        match self.matcher {
            Matcher::Fast(re) => re.replace_all(text, with.as_bytes()).into_owned(),
            Matcher::Perl(re) => {
                let s = String::from_utf8_lossy(text);
                re.replace_all(&s, with).into_owned().into_bytes()
            }
        }
    }
}

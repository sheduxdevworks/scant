use regex_syntax::hir::{Hir, HirKind};
use regex_syntax::ParserBuilder;

/// Literals every match must contain, as a boolean formula over files.
pub enum Plan {
    Any,
    Lit(Vec<u8>),
    And(Vec<Plan>),
    Or(Vec<Plan>),
}

/// Literals are lowercased because the index folds ASCII case. Patterns whose
/// literals the index cannot answer safely (non ASCII under case folding) become Any.
/// Under Unicode case folding, k also matches the Kelvin sign and s the long s,
/// which are not ASCII, so case insensitive literals are cut at those letters.
pub fn plan(pattern: &str, case_insensitive: bool) -> Plan {
    match ParserBuilder::new().build().parse(pattern) {
        Ok(hir) => from_hir(&hir, case_insensitive),
        Err(_) => Plan::Any,
    }
}

fn from_hir(hir: &Hir, ci: bool) -> Plan {
    match hir.kind() {
        HirKind::Literal(l) if ci && !l.0.is_ascii() => Plan::Any,
        HirKind::Literal(l) if ci => Plan::And(
            l.0.to_ascii_lowercase()
                .split(|b| matches!(b, b'k' | b's'))
                .map(|piece| Plan::Lit(piece.to_vec()))
                .collect(),
        ),
        HirKind::Literal(l) => Plan::Lit(l.0.to_ascii_lowercase()),
        HirKind::Capture(c) => from_hir(&c.sub, ci),
        HirKind::Concat(v) => Plan::And(v.iter().map(|h| from_hir(h, ci)).collect()),
        HirKind::Alternation(v) => Plan::Or(v.iter().map(|h| from_hir(h, ci)).collect()),
        HirKind::Repetition(r) if r.min >= 1 => from_hir(&r.sub, ci),
        _ => Plan::Any,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(p: &Plan) -> String {
        match p {
            Plan::Any => "Any".into(),
            Plan::Lit(b) => format!("Lit({})", String::from_utf8_lossy(b)),
            Plan::And(v) => format!("And[{}]", v.iter().map(show).collect::<Vec<_>>().join(",")),
            Plan::Or(v) => format!("Or[{}]", v.iter().map(show).collect::<Vec<_>>().join(",")),
        }
    }

    #[test]
    fn plans() {
        for (pat, ci) in [
            ("tokio::spawn", false),
            ("RUSTSEC", false),
            ("a.*bcd", true),
            ("foo|bar", false),
        ] {
            eprintln!("{pat} => {}", show(&plan(pat, ci)));
        }
    }
}

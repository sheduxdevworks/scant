use crate::cli::Output;
use crate::search::{Report, Skipped};
use std::fmt::Write;

pub fn render(report: &Report, output: &Output) -> String {
    let mut out = String::new();
    match output {
        _ if report.files.is_empty() => out.push_str("no matches\n"),
        Output::Files => report
            .files
            .iter()
            .for_each(|f| out.push_str(&format!("{}\n", f.path))),
        Output::Count => report
            .files
            .iter()
            .for_each(|f| out.push_str(&format!("{}:{}\n", f.path, f.count))),
        Output::Hits { max, budget_chars } => render_hits(report, *max, *budget_chars, &mut out),
    }
    skipped_line(&report.skipped, &mut out);
    if report.partial {
        out.push_str(
            "partial: stopped early, counts are lower bounds (use -c, -l or --all for exact)\n",
        );
    }
    if report.suggest_index {
        out.push_str("hint: big tree, for faster searches run once: scant --build-index=. && scant --daemon=.\n");
    }
    out
}

fn render_hits(report: &Report, max: usize, budget: usize, out: &mut String) {
    let mut left = max;
    let (mut hidden_matches, mut hidden_files) = (0, 0);
    for f in &report.files {
        if left == 0 || out.len() >= budget {
            hidden_matches += f.count;
            hidden_files += 1;
            continue;
        }
        let _ = writeln!(out, "{}", f.path);
        let mut written = 0;
        for h in &f.hits {
            if left == 0 || out.len() >= budget {
                break;
            }
            let _ = writeln!(out, "{}:{}", h.line, h.text);
            left -= 1;
            written += 1;
        }
        if f.count > written {
            let _ = writeln!(out, "  +{} more", f.count - written);
        }
    }
    if hidden_files > 0 {
        let _ = writeln!(out, "+{hidden_matches} matches in {hidden_files} more files (narrow the query, or -n/-b/--all)");
    }
}

fn skipped_line(s: &Skipped, out: &mut String) {
    let parts: Vec<String> = [
        (s.binary, "binary"),
        (s.minified, "minified"),
        (s.large, "large"),
        (s.generated, "generated"),
    ]
    .iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, label)| format!("{n} {label}"))
    .collect();
    if !parts.is_empty() {
        let _ = writeln!(out, "skipped: {}", parts.join(", "));
    }
}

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
        Output::Json { max } => return render_json(report, *max),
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
        let context = f.hits.iter().any(|h| h.rows.iter().any(|r| r.kind == '-'));
        let mut last_line = 0usize;
        for h in &f.hits {
            if left == 0 || out.len() >= budget {
                break;
            }
            let mut gap_marked = false;
            for r in &h.rows {
                if r.line < last_line || (r.kind == '-' && r.line <= last_line) {
                    continue;
                }
                if context && !gap_marked && last_line != 0 && r.line > last_line + 1 {
                    out.push_str("--\n");
                }
                gap_marked = true;
                let _ = writeln!(out, "{}{}{}", r.line, r.kind, r.text);
                last_line = r.line;
            }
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

fn json_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// One JSON object per line. File objects first, then one summary object.
fn render_json(report: &Report, max: usize) -> String {
    let mut out = String::new();
    let mut left = max;
    for f in report.files.iter().filter(|_| true) {
        if left == 0 {
            break;
        }
        out.push_str("{\"type\":\"file\",\"path\":");
        json_str(&f.path, &mut out);
        let _ = write!(
            out,
            ",\"count\":{},\"definitions\":{},\"hits\":[",
            f.count, f.defs
        );
        let take = f.hits.len().min(left);
        for (i, h) in f.hits.iter().take(take).enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"line\":{},\"rows\":[", h.line);
            for (j, r) in h.rows.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let kind = if r.kind == ':' { "match" } else { "context" };
                let _ = write!(out, "{{\"line\":{},\"kind\":\"{kind}\",\"text\":", r.line);
                json_str(&r.text, &mut out);
                out.push('}');
            }
            out.push_str("]}");
        }
        out.push_str("]}\n");
        left -= take;
    }
    let s = &report.skipped;
    let _ = writeln!(
        out,
        "{{\"type\":\"summary\",\"files\":{},\"matches\":{},\"partial\":{},\"skipped\":{{\"binary\":{},\"minified\":{},\"large\":{},\"generated\":{}}}}}",
        report.files.len(),
        report.total_matches(),
        report.partial,
        s.binary,
        s.minified,
        s.large,
        s.generated
    );
    out
}

/// What the command line asked to see.
pub enum Output {
    Hits { max: usize, budget_chars: usize },
    Json { max: usize },
    Count,
    Files,
}

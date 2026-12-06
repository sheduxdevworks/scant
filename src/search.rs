use ignore::{overrides::OverrideBuilder, types::TypesBuilder, WalkBuilder, WalkState};
use regex::bytes::{Regex, RegexBuilder};
use std::{fs, path::{Path, PathBuf}, sync::mpsc, sync::Arc};

const BINARY_PROBE: usize = 8192;
const MINIFIED_AVG_LINE: usize = 400;
const SKIP_DIRS: [&str; 8] = [
    "node_modules", "target", "dist", "build", ".git", ".next", "__pycache__", ".venv",
];
const SKIP_SUFFIXES: [&str; 8] = [
    ".lock", ".min.js", ".min.css", ".map", "package-lock.json", "pnpm-lock.yaml", "go.sum", ".bun.lockb",
];

#[derive(Clone, Copy)]
pub struct Limits {
    pub max: usize,
    pub per_file: usize,
    pub width: usize,
    pub budget_chars: usize,
    pub max_bytes: u64,
    pub skip_noise: bool,
}

/// Fully resolved search request. The CLI layer turns user flags into this.
pub struct Query {
    pub regex: String,
    pub case_insensitive: bool,
    pub roots: Vec<PathBuf>,
    pub globs: Vec<String>,
    pub types: Vec<String>,
    pub hidden: bool,
    pub use_ignore: bool,
    pub limits: Limits,
}

pub struct Hit {
    pub line: usize,
    pub text: String,
}

pub struct FileResult {
    pub path: String,
    pub count: usize,
    pub defs: usize,
    pub hits: Vec<Hit>,
}

#[derive(Default)]
pub struct Skipped {
    pub binary: usize,
    pub minified: usize,
    pub large: usize,
    pub generated: usize,
}

pub struct Report {
    pub files: Vec<FileResult>,
    pub skipped: Skipped,
}

impl Report {
    pub fn total_matches(&self) -> usize {
        self.files.iter().map(|f| f.count).sum()
    }
}

enum Reason {
    Binary,
    Minified,
    Large,
    Generated,
}

enum Scan {
    Miss,
    Skip(Reason),
    Found(FileResult),
}

pub fn run(q: &Query) -> Result<Report, String> {
    let re = Arc::new(build_regex(q)?);
    let limits = q.limits;
    let walker = build_walker(q)?;
    let (tx, rx) = mpsc::channel();
    walker.run(|| {
        let tx = tx.clone();
        let re = Arc::clone(&re);
        Box::new(move |entry| {
            if let Ok(e) = entry {
                if e.file_type().is_some_and(|t| t.is_file()) {
                    let _ = tx.send(scan(e.path(), &re, &limits));
                }
            }
            WalkState::Continue
        })
    });
    drop(tx);
    let mut report = Report { files: Vec::new(), skipped: Skipped::default() };
    for outcome in rx {
        match outcome {
            Scan::Found(f) => report.files.push(f),
            Scan::Skip(Reason::Binary) => report.skipped.binary += 1,
            Scan::Skip(Reason::Minified) => report.skipped.minified += 1,
            Scan::Skip(Reason::Large) => report.skipped.large += 1,
            Scan::Skip(Reason::Generated) => report.skipped.generated += 1,
            Scan::Miss => {}
        }
    }
    // Definitions first, then densest files, so a cut drops the least useful hits.
    report.files.sort_by(|a, b| b.defs.cmp(&a.defs).then(b.count.cmp(&a.count)).then_with(|| a.path.cmp(&b.path)));
    Ok(report)
}

fn build_regex(q: &Query) -> Result<Regex, String> {
    RegexBuilder::new(&q.regex)
        .case_insensitive(q.case_insensitive)
        .multi_line(true)
        .build()
        .map_err(|e| e.to_string())
}

fn build_walker(q: &Query) -> Result<ignore::WalkParallel, String> {
    let mut wb = WalkBuilder::new(&q.roots[0]);
    for p in &q.roots[1..] {
        wb.add(p);
    }
    wb.hidden(!q.hidden).git_ignore(q.use_ignore).git_global(q.use_ignore).git_exclude(q.use_ignore);
    if q.limits.skip_noise {
        wb.filter_entry(|e| {
            let is_dir = e.file_type().is_some_and(|t| t.is_dir());
            !(is_dir && e.depth() > 0 && SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        });
    }
    if !q.globs.is_empty() {
        let mut ob = OverrideBuilder::new(".");
        for g in &q.globs {
            ob.add(g).map_err(|e| e.to_string())?;
        }
        wb.overrides(ob.build().map_err(|e| e.to_string())?);
    }
    if !q.types.is_empty() {
        let mut tb = TypesBuilder::new();
        tb.add_defaults();
        for t in &q.types {
            tb.select(t);
        }
        wb.types(tb.build().map_err(|e| e.to_string())?);
    }
    Ok(wb.build_parallel())
}

fn scan(path: &Path, re: &Regex, lim: &Limits) -> Scan {
    if lim.skip_noise && is_generated(path) {
        return Scan::Skip(Reason::Generated);
    }
    match fs::metadata(path) {
        Ok(m) if m.len() > lim.max_bytes => return Scan::Skip(Reason::Large),
        Err(_) => return Scan::Miss,
        Ok(_) => {}
    }
    let Ok(data) = fs::read(path) else { return Scan::Miss };
    if !re.is_match(&data) {
        return Scan::Miss;
    }
    if lim.skip_noise {
        if memchr::memchr(0, &data[..data.len().min(BINARY_PROBE)]).is_some() {
            return Scan::Skip(Reason::Binary);
        }
        if data.len() / (memchr::memchr_iter(b'\n', &data).count() + 1) > MINIFIED_AVG_LINE {
            return Scan::Skip(Reason::Minified);
        }
    }
    collect(path, &data, re, lim)
}

/// One pass over the buffer. Line numbers come from counting newlines between
/// matches, so files with few matches never get split into lines.
fn collect(path: &Path, data: &[u8], re: &Regex, lim: &Limits) -> Scan {
    let mut tally = Tally::new(lim.per_file);
    let (mut line_no, mut cursor, mut next_line) = (1usize, 0usize, 0usize);
    for m in re.find_iter(data) {
        if m.start() < next_line {
            continue;
        }
        let start = memchr::memrchr(b'\n', &data[..m.start()]).map_or(0, |i| i + 1);
        let end = memchr::memchr(b'\n', &data[m.start()..]).map_or(data.len(), |i| m.start() + i);
        line_no += memchr::memchr_iter(b'\n', &data[cursor..start]).count();
        cursor = start;
        next_line = end + 1;
        tally.push(line_no, &data[start..end], m.start() - start, lim.width);
    }
    if tally.count == 0 {
        return Scan::Miss;
    }
    let shown = path.strip_prefix("./").unwrap_or(path);
    Scan::Found(tally.into_result(shown.to_string_lossy().into_owned()))
}

/// Keeps the first `cap` definition hits and the first `cap` other hits, so
/// the per-file cap never hides a definition behind call sites.
struct Tally {
    cap: usize,
    count: usize,
    defs: Vec<Hit>,
    uses: Vec<Hit>,
    def_count: usize,
}

impl Tally {
    fn new(cap: usize) -> Self {
        Tally { cap, count: 0, defs: Vec::new(), uses: Vec::new(), def_count: 0 }
    }

    fn push(&mut self, line: usize, text: &[u8], col: usize, width: usize) {
        self.count += 1;
        let is_def = is_definition(text);
        self.def_count += usize::from(is_def);
        let bucket = if is_def { &mut self.defs } else { &mut self.uses };
        if bucket.len() < self.cap {
            bucket.push(Hit { line, text: window(text, col, width) });
        }
    }

    fn into_result(self, path: String) -> FileResult {
        let room = self.cap.saturating_sub(self.defs.len());
        let mut hits = self.defs;
        hits.extend(self.uses.into_iter().take(room));
        hits.truncate(self.cap);
        hits.sort_by_key(|h| h.line);
        FileResult { path, count: self.count, defs: self.def_count, hits }
    }
}

const DEF_PREFIXES: [&[u8]; 9] = [
    b"pub(crate) ", b"pub ", b"export ", b"default ", b"async ", b"public ", b"private ", b"static ", b"abstract ",
];
const DEF_KEYWORDS: [&[u8]; 13] = [
    b"fn ", b"def ", b"class ", b"struct ", b"enum ", b"trait ", b"impl ", b"interface ", b"type ", b"function ",
    b"func ", b"fun ", b"mod ",
];

fn is_definition(line: &[u8]) -> bool {
    let mut rest = line.trim_ascii_start();
    while let Some(p) = DEF_PREFIXES.iter().find(|p| rest.starts_with(p)) {
        rest = &rest[p.len()..];
    }
    DEF_KEYWORDS.iter().any(|k| rest.starts_with(k))
}

fn is_generated(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    SKIP_SUFFIXES.iter().any(|s| name.ends_with(s))
}

fn window(line: &[u8], match_start: usize, width: usize) -> String {
    let text = String::from_utf8_lossy(line);
    let trimmed = text.trim_end();
    let body = trimmed.trim_start();
    let lead = trimmed.len() - body.len();
    if body.chars().count() <= width {
        return body.to_string();
    }
    let mut at = match_start.saturating_sub(lead).min(body.len());
    while !body.is_char_boundary(at) {
        at -= 1;
    }
    let before = body[..at].chars().count();
    let start = before.saturating_sub(width / 3);
    let cut: String = body.chars().skip(start).take(width).collect();
    let more = body.chars().count() > start + width;
    format!("{}{}{}", if start > 0 { "…" } else { "" }, cut, if more { "…" } else { "" })
}

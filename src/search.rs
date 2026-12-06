use crate::daemon;
use crate::index::Index;
use crate::noise::{self, Reason};
use crate::plan;
use crate::walk::{self, WalkSpec};
use ignore::WalkState;
use regex::bytes::{Regex, RegexBuilder};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, sync::mpsc, sync::Arc};

const BIG_TREE_FILES: usize = 20_000;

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
    pub walk: WalkSpec,
    pub use_index: bool,
    /// Counts and file lists must be complete, so no early stop.
    pub exact: bool,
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
    /// Scanning stopped once the output caps were comfortably filled.
    pub partial: bool,
    /// Large tree searched the slow way with no index in place.
    pub suggest_index: bool,
}

impl Report {
    pub fn total_matches(&self) -> usize {
        self.files.iter().map(|f| f.count).sum()
    }
}

enum Scan {
    Miss,
    Skip(Reason),
    Found(FileResult),
}

/// An index plus the candidate files its plan allows for this query.
struct IndexView {
    index: Index,
    allowed: Option<Vec<bool>>,
}

impl IndexView {
    fn open(q: &Query) -> Option<IndexView> {
        if !q.use_index || !q.walk.matches_index_rules() || q.limits.max_bytes != noise::MAX_BYTES {
            return None;
        }
        let index = Index::find(&q.walk.roots[0])?;
        let allowed = index.candidates(&plan::plan(&q.regex, q.case_insensitive));
        Some(IndexView { index, allowed })
    }

    fn rules_out(&self, path: &Path, meta: &fs::Metadata) -> bool {
        std::path::absolute(path)
            .is_ok_and(|abs| self.index.can_skip(&abs, meta, self.allowed.as_deref()))
    }
}

pub fn run(q: &Query) -> Result<Report, String> {
    let re = Arc::new(build_regex(q)?);
    if let Some(found) = daemon_candidates(q) {
        return scan_list(q, &re, found);
    }
    let view = Arc::new(IndexView::open(q));
    let limits = q.limits;
    let walker = walk::parallel(&q.walk)?;
    let (tx, rx) = mpsc::channel();
    let seen = AtomicUsize::new(0);
    walker.run(|| {
        let tx = tx.clone();
        let seen = &seen;
        let re = Arc::clone(&re);
        let view = Arc::clone(&view);
        Box::new(move |entry| {
            if let Ok(e) = entry {
                if e.file_type().is_some_and(|t| t.is_file()) {
                    seen.fetch_add(1, Ordering::Relaxed);
                    let _ = tx.send(scan(
                        e.path(),
                        e.path(),
                        &re,
                        &limits,
                        view.as_ref().as_ref(),
                    ));
                }
            }
            WalkState::Continue
        })
    });
    drop(tx);
    let mut report = finish(rx);
    report.suggest_index =
        view.is_none() && q.use_index && seen.load(Ordering::Relaxed) > BIG_TREE_FILES;
    Ok(report)
}

fn finish(outcomes: impl IntoIterator<Item = Scan>) -> Report {
    let mut report = Report {
        files: Vec::new(),
        skipped: Skipped::default(),
        partial: false,
        suggest_index: false,
    };
    for outcome in outcomes {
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
    report.files.sort_by(|a, b| {
        b.defs
            .cmp(&a.defs)
            .then(b.count.cmp(&a.count))
            .then_with(|| a.path.cmp(&b.path))
    });
    report
}

fn daemon_candidates(q: &Query) -> Option<daemon::Candidates> {
    let eligible =
        q.use_index && q.walk.matches_index_rules() && q.limits.max_bytes == noise::MAX_BYTES;
    if eligible {
        daemon::candidates(&q.walk.roots, &q.regex, q.case_insensitive)
    } else {
        None
    }
}

/// Scan only the files the daemon named, in parallel, with no directory walk.
fn scan_list(q: &Query, re: &Regex, found: daemon::Candidates) -> Result<Report, String> {
    let filter = walk::PathFilter::new(&q.walk)?;
    let roots: Vec<(PathBuf, PathBuf)> = q
        .walk
        .roots
        .iter()
        .filter_map(|r| std::path::absolute(r).ok().map(|abs| (r.clone(), abs)))
        .collect();
    let jobs: Vec<(PathBuf, PathBuf)> = found
        .rels
        .iter()
        .filter_map(|rel| {
            let abs = found.root.join(rel);
            let shown = roots.iter().find_map(|(given, abs_root)| {
                abs.strip_prefix(abs_root).ok().map(|rest| given.join(rest))
            })?;
            filter.allows(&shown).then_some((abs, shown))
        })
        .collect();
    let next = AtomicUsize::new(0);
    let hits = AtomicUsize::new(0);
    let enough = if q.exact {
        usize::MAX
    } else {
        q.limits.max.saturating_mul(2)
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|s| {
        for _ in 0..threads {
            let tx = tx.clone();
            let (jobs, next, hits, limits) = (&jobs, &next, &hits, &q.limits);
            s.spawn(move || {
                while hits.load(Ordering::Relaxed) < enough {
                    let Some((abs, shown)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    let outcome = scan(abs, shown, re, limits, None);
                    if let Scan::Found(f) = &outcome {
                        hits.fetch_add(f.count.min(limits.per_file), Ordering::Relaxed);
                    }
                    let _ = tx.send(outcome);
                }
            });
        }
    });
    drop(tx);
    let mut report = finish(rx);
    report.partial = next.load(Ordering::Relaxed) < jobs.len();
    Ok(report)
}

fn build_regex(q: &Query) -> Result<Regex, String> {
    RegexBuilder::new(&q.regex)
        .case_insensitive(q.case_insensitive)
        .multi_line(true)
        .build()
        .map_err(|e| e.to_string())
}

fn scan(path: &Path, shown: &Path, re: &Regex, lim: &Limits, view: Option<&IndexView>) -> Scan {
    if lim.skip_noise && noise::is_generated(path) {
        return Scan::Skip(Reason::Generated);
    }
    let Ok(meta) = fs::metadata(path) else {
        return Scan::Miss;
    };
    if meta.len() > lim.max_bytes {
        return Scan::Skip(Reason::Large);
    }
    if view.is_some_and(|v| v.rules_out(path, &meta)) {
        return Scan::Miss;
    }
    let Ok(data) = fs::read(path) else {
        return Scan::Miss;
    };
    if !re.is_match(&data) {
        return Scan::Miss;
    }
    if lim.skip_noise {
        if let Some(reason) = noise::classify(&data) {
            return Scan::Skip(reason);
        }
    }
    collect(shown, &data, re, lim)
}

/// One pass over the buffer. Line numbers come from counting newlines between
/// matches, so files with few matches never get split into lines.
fn collect(shown: &Path, data: &[u8], re: &Regex, lim: &Limits) -> Scan {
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
    let shown = shown.strip_prefix("./").unwrap_or(shown);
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
        Tally {
            cap,
            count: 0,
            defs: Vec::new(),
            uses: Vec::new(),
            def_count: 0,
        }
    }

    fn push(&mut self, line: usize, text: &[u8], col: usize, width: usize) {
        self.count += 1;
        let is_def = is_definition(text);
        self.def_count += usize::from(is_def);
        let bucket = if is_def {
            &mut self.defs
        } else {
            &mut self.uses
        };
        if bucket.len() < self.cap {
            bucket.push(Hit {
                line,
                text: window(text, col, width),
            });
        }
    }

    fn into_result(self, path: String) -> FileResult {
        let room = self.cap.saturating_sub(self.defs.len());
        let mut hits = self.defs;
        hits.extend(self.uses.into_iter().take(room));
        hits.truncate(self.cap);
        hits.sort_by_key(|h| h.line);
        FileResult {
            path,
            count: self.count,
            defs: self.def_count,
            hits,
        }
    }
}

const DEF_PREFIXES: [&[u8]; 9] = [
    b"pub(crate) ",
    b"pub ",
    b"export ",
    b"default ",
    b"async ",
    b"public ",
    b"private ",
    b"static ",
    b"abstract ",
];
const DEF_KEYWORDS: [&[u8]; 13] = [
    b"fn ",
    b"def ",
    b"class ",
    b"struct ",
    b"enum ",
    b"trait ",
    b"impl ",
    b"interface ",
    b"type ",
    b"function ",
    b"func ",
    b"fun ",
    b"mod ",
];

fn is_definition(line: &[u8]) -> bool {
    let mut rest = line.trim_ascii_start();
    while let Some(p) = DEF_PREFIXES.iter().find(|p| rest.starts_with(p)) {
        rest = &rest[p.len()..];
    }
    DEF_KEYWORDS.iter().any(|k| rest.starts_with(k))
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
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        cut,
        if more { "…" } else { "" }
    )
}

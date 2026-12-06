use crate::cache::{self, Fact, Known, Signer, Stat};
use crate::daemon;
use crate::index::Index;
use crate::matcher::{Bound, MatchSpec, Matcher};
use crate::noise::{self, Reason};
use crate::plan;
use crate::walk::{self, WalkSpec};
use ignore::WalkState;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// How hits are shown and which engine finds them.
#[derive(Clone)]
pub struct Show {
    pub perl: bool,
    pub multiline: bool,
    pub only_matching: bool,
    pub replace: Option<String>,
    pub before: usize,
    pub after: usize,
}

/// Fully resolved search request. The CLI layer turns user flags into this.
pub struct Query {
    pub regex: String,
    pub case_insensitive: bool,
    pub walk: WalkSpec,
    pub use_index: bool,
    /// Use and refresh the automatic search cache of big trees.
    pub cache: bool,
    pub show: Show,
    /// Counts and file lists must be complete, so no early stop.
    pub exact: bool,
    pub limits: Limits,
}

pub struct Row {
    pub line: usize,
    /// ':' for a match, '-' for context.
    pub kind: char,
    pub text: String,
}

pub struct Hit {
    pub line: usize,
    pub rows: Vec<Row>,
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

    fn rules_out(&self, path: &Path, st: Stat) -> bool {
        std::path::absolute(path)
            .is_ok_and(|abs| self.index.can_skip(&abs, st, self.allowed.as_deref()))
    }
}

fn enough(q: &Query) -> usize {
    if q.exact {
        usize::MAX
    } else {
        q.limits.max.saturating_mul(2)
    }
}

pub fn run(q: &Query) -> Result<Report, String> {
    let matcher = Arc::new(build_matcher(q)?);
    if let Some(found) = daemon_candidates(q) {
        return scan_list(q, &matcher, found);
    }
    let index = IndexView::open(q);
    let cache_root = cache_root(q).filter(|_| index.is_none());
    let route = cache_root
        .as_ref()
        .map(|root| cache::route(root, plan::plan(&q.regex, q.case_insensitive), !q.exact));
    match route {
        Some(cache::Route::Cache(view)) => scan_cached(q, &matcher, *view, cache_root),
        Some(cache::Route::Walk { rebuild: true }) => {
            walk_tree(q, &matcher, index, cache_root, None)
        }
        _ => walk_tree(q, &matcher, index, None, None),
    }
}

/// The root whose cache this search may use: one folder, standard rules.
fn cache_root(q: &Query) -> Option<PathBuf> {
    let eligible = q.cache
        && q.walk.roots.len() == 1
        && q.walk.matches_index_rules()
        && q.limits.max_bytes == noise::MAX_BYTES;
    let root = &q.walk.roots[0];
    (eligible && root.is_dir()).then(|| root.clone())
}

fn walk_tree(
    q: &Query,
    matcher: &Arc<Matcher>,
    index: Option<IndexView>,
    cache_root: Option<PathBuf>,
    old: Option<cache::View>,
) -> Result<Report, String> {
    let limits = q.limits;
    let walker = walk::parallel(&q.walk)?;
    let (tx, rx) = mpsc::channel();
    let seen = AtomicUsize::new(0);
    // Same early stop as the daemon path: once the caps are comfortably full, stop walking.
    let hits = AtomicUsize::new(0);
    let stopped = AtomicBool::new(false);
    let enough = enough(q);
    let root = q.walk.roots[0].as_path();
    let (index, old_view) = (index.as_ref(), old.as_ref());
    walker.run(|| {
        let tx = tx.clone();
        let (seen, hits, stopped) = (&seen, &hits, &stopped);
        let matcher = Arc::clone(matcher);
        let show = &q.show;
        Box::new(move |entry| {
            if hits.load(Ordering::Relaxed) >= enough {
                stopped.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            let Ok(e) = entry else {
                return WalkState::Continue;
            };
            if !e.file_type().is_some_and(|t| t.is_file()) {
                return WalkState::Continue;
            }
            seen.fetch_add(1, Ordering::Relaxed);
            // An outdated cache still lets unchanged files be skipped.
            let known =
                old_view.and_then(|v| cache::rel_of(root, e.path()).and_then(|r| v.known(&r)));
            let gate = Gate {
                stat: None,
                known,
                signer: None,
            };
            let (outcome, _) = scan(e.path(), e.path(), &matcher, &limits, show, index, gate);
            if let Scan::Found(f) = &outcome {
                hits.fetch_add(f.count.min(limits.per_file), Ordering::Relaxed);
            }
            let _ = tx.send(outcome);
            WalkState::Continue
        })
    });
    drop(tx);
    let mut report = finish(rx);
    report.partial = stopped.load(Ordering::Relaxed);
    let files = seen.load(Ordering::Relaxed);
    // Signing every file here would make this search several times slower, so
    // a short lived background process builds the cache once this one is done.
    let cached = cache_root.is_some_and(|root| {
        let wanted = old.is_some() || files > cache::min_files();
        let started = wanted && cache::request_rebuild(&root);
        if started {
            cache::trace(|| "building in the background".into());
        }
        started
    });
    report.suggest_index = index.is_none() && !cached && q.use_index && files > BIG_TREE_FILES;
    Ok(report)
}

/// One file the cache lists, ready to search.
struct Listed<'a> {
    rel: &'a str,
    name: &'a str,
    known: Known,
}

/// Shared state of the threads that search cached files.
struct Pass<'a> {
    q: &'a Query,
    matcher: &'a Matcher,
    filter: walk::PathFilter,
    root: &'a Path,
    hits: AtomicUsize,
    stopped: AtomicBool,
    enough: usize,
    /// Files that had to be read, for SCANT_CACHE_TRACE.
    read: AtomicUsize,
    tx: mpsc::Sender<Scan>,
    learn: mpsc::Sender<(String, Fact)>,
}

impl Pass<'_> {
    /// Searches the files of one folder. False once the caps are full.
    fn folder(&self, dir: &cache::Dir, files: &[Listed], signer: &mut Signer) -> bool {
        let lim = &self.q.limits;
        for e in files {
            if self.hits.load(Ordering::Relaxed) >= self.enough {
                self.stopped.store(true, Ordering::Relaxed);
                return false;
            }
            let shown = self.root.join(e.rel);
            if !self.filter.allows(&shown) {
                continue;
            }
            if e.known.flag == cache::FLAG_GENERATED {
                let _ = self.tx.send(Scan::Skip(Reason::Generated));
                continue;
            }
            let Some(st) = dir.stat(e.name) else {
                continue;
            };
            if st.size <= lim.max_bytes && e.known.rules_out(st) {
                continue;
            }
            self.read.fetch_add(1, Ordering::Relaxed);
            let gate = Gate {
                stat: Some(st),
                known: Some(e.known),
                signer: Some(&mut *signer),
            };
            let (outcome, fact) = scan(&shown, &shown, self.matcher, lim, &self.q.show, None, gate);
            if let Some(f @ Fact::Fresh { .. }) = fact {
                let _ = self.learn.send((e.rel.to_string(), f));
            }
            if let Scan::Found(f) = &outcome {
                self.hits
                    .fetch_add(f.count.min(lim.per_file), Ordering::Relaxed);
            }
            let _ = self.tx.send(outcome);
        }
        true
    }
}

/// Searches the files the cache lists, with no directory walk. Files whose
/// filter rules the query out are only looked up, never read. Folder mtimes
/// are checked at the same time; changed folders are relisted afterwards and
/// their new files searched then. If the cache turns out to be outdated, the
/// search falls back to a walk that still skips unchanged files.
fn scan_cached(
    q: &Query,
    matcher: &Matcher,
    mut view: cache::View,
    cache_root: Option<PathBuf>,
) -> Result<Report, String> {
    let (tx, rx) = mpsc::channel();
    let (learn_tx, learn_rx) = mpsc::channel();
    let pass = Pass {
        q,
        matcher,
        filter: walk::PathFilter::new(&q.walk)?,
        root: &q.walk.roots[0],
        hits: AtomicUsize::new(0),
        stopped: AtomicBool::new(false),
        enough: enough(q),
        read: AtomicUsize::new(0),
        tx,
        learn: learn_tx,
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let report = {
        let groups = view.groups();
        let check = cache::DirCheck::new(&view);
        let (next, next_rest) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let changed: Vec<_> = std::thread::scope(|s| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    let (pass, groups, check, view) = (&pass, &groups, &check, &view);
                    let (next, next_rest) = (&next, &next_rest);
                    s.spawn(move || {
                        let mut signer = Signer::default();
                        // Files that may match go first, so a search that fills its
                        // output early never looks at the ruled out ones.
                        for (phase, next) in [(true, next), (false, next_rest)] {
                            while let Some(g) = groups.get(next.fetch_add(1, Ordering::Relaxed)) {
                                let files: Vec<Listed> = view
                                    .entries(g)
                                    .into_iter()
                                    .filter(|e| e.known.may_match() == phase)
                                    .map(|e| Listed {
                                        rel: e.rel,
                                        name: e.name,
                                        known: e.known,
                                    })
                                    .collect();
                                if files.is_empty() {
                                    continue;
                                }
                                let dir = cache::Dir::open(&view.dir_path(g.dir));
                                if !pass.folder(&dir, &files, &mut signer) {
                                    // Output is full: the result is partial anyway,
                                    // so the folder check can be skipped.
                                    return Vec::new();
                                }
                            }
                        }
                        check.work()
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().unwrap_or_default())
                .collect()
        });
        check.finish(changed)
    };
    let stopped_early = pass.stopped.load(Ordering::Relaxed);
    let added = if stopped_early {
        Vec::new()
    } else if let Some(added) = view.apply(report) {
        added
    } else {
        cache::trace(|| "outdated, walking instead".into());
        drop(pass);
        return walk_tree(
            q,
            &Arc::new(build_matcher(q)?),
            None,
            cache_root,
            Some(view),
        );
    };
    let mut signer = Signer::default();
    let fresh: Vec<(String, Known)> = added
        .into_iter()
        .filter_map(|rel| view.known(&rel).map(|k| (rel, k)))
        .collect();
    for (rel, known) in &fresh {
        let (dir, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        let listed = [Listed {
            rel,
            name,
            known: *known,
        }];
        if !pass.folder(&cache::Dir::open(&view.dir_path(dir)), &listed, &mut signer) {
            break;
        }
    }
    let partial = pass.stopped.load(Ordering::Relaxed);
    cache::trace(|| {
        format!(
            "warm, {} files read, {} new",
            pass.read.load(Ordering::Relaxed),
            fresh.len()
        )
    });
    drop(pass);
    let mut report = finish(rx);
    report.partial = partial;
    learn_rx
        .into_iter()
        .for_each(|(rel, f)| view.learn(&rel, f));
    cache::save_view(view, q.walk.roots[0].as_path());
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
fn scan_list(q: &Query, matcher: &Matcher, found: daemon::Candidates) -> Result<Report, String> {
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
                    let (outcome, _) =
                        scan(abs, shown, matcher, limits, &q.show, None, Gate::default());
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

fn build_matcher(q: &Query) -> Result<Matcher, String> {
    Matcher::build(&MatchSpec {
        pattern: q.regex.clone(),
        case_insensitive: q.case_insensitive,
        perl: q.show.perl,
    })
}

/// What the caller already knows about a file before it is scanned.
#[derive(Default)]
struct Gate<'a> {
    stat: Option<Stat>,
    known: Option<Known>,
    /// Set when the cache is being written: sign every file that is read.
    signer: Option<&'a mut Signer>,
}

/// Searches one file. The fact is what the cache should remember about it,
/// None when the file is gone.
fn scan(
    path: &Path,
    shown: &Path,
    matcher: &Matcher,
    lim: &Limits,
    show: &Show,
    index: Option<&IndexView>,
    gate: Gate,
) -> (Scan, Option<Fact>) {
    let seen = cache::now_ns();
    let fresh = |stat, flag, sig| {
        Some(Fact::Fresh {
            stat,
            seen,
            flag,
            sig,
        })
    };
    if lim.skip_noise && noise::is_generated(path) {
        let none = Stat { size: 0, mtime: 0 };
        return (
            Scan::Skip(Reason::Generated),
            fresh(none, cache::FLAG_GENERATED, None),
        );
    }
    let Some(st) = gate.stat.or_else(|| Stat::path(path)) else {
        return (Scan::Miss, None);
    };
    if st.size > lim.max_bytes {
        return (
            Scan::Skip(Reason::Large),
            fresh(st, cache::FLAG_LARGE, None),
        );
    }
    if index.is_some_and(|v| v.rules_out(path, st)) {
        return (Scan::Miss, None);
    }
    let unchanged = gate.known.is_some_and(|k| k.trusted(st));
    if unchanged && gate.known.is_some_and(|k| k.rules_out(st)) {
        return (Scan::Miss, Some(Fact::Unchanged));
    }
    let Ok(data) = fs::read(path) else {
        return (Scan::Miss, fresh(st, 0, None));
    };
    let fact = if unchanged {
        Some(Fact::Unchanged)
    } else {
        fresh(st, 0, gate.signer.map(|s| s.sign(&data)))
    };
    (search_data(shown, &data, matcher, lim, show), fact)
}

fn search_data(shown: &Path, data: &[u8], matcher: &Matcher, lim: &Limits, show: &Show) -> Scan {
    if !matcher.is_match(data) {
        return Scan::Miss;
    }
    if lim.skip_noise {
        if let Some(reason) = noise::classify(data) {
            return Scan::Skip(reason);
        }
    }
    let Some(bound) = matcher.bind(data) else {
        return Scan::Miss;
    };
    collect(shown, data, &bound, show, lim)
}

fn line_start(data: &[u8], at: usize) -> usize {
    memchr::memrchr(b'\n', &data[..at]).map_or(0, |i| i + 1)
}

fn line_end(data: &[u8], at: usize) -> usize {
    memchr::memchr(b'\n', &data[at..]).map_or(data.len(), |i| at + i)
}

/// Turns byte positions into line numbers. Positions must only move forward.
struct LineCounter {
    line: usize,
    cursor: usize,
}

impl LineCounter {
    fn at(&mut self, data: &[u8], start: usize) -> usize {
        self.line += memchr::memchr_iter(b'\n', &data[self.cursor..start]).count();
        self.cursor = start;
        self.line
    }
}

const MAX_ROWS_PER_HIT: usize = 8;

/// One pass over the buffer. Line numbers come from counting newlines between
/// matches, so files with few matches never get split into lines.
fn collect(shown: &Path, data: &[u8], bound: &Bound, show: &Show, lim: &Limits) -> Scan {
    let mut tally = Tally::new(lim.per_file);
    let mut lines = LineCounter { line: 1, cursor: 0 };
    let mut pos = 0usize;
    while pos < data.len() {
        let Some((start, end)) = bound.find_at(pos) else {
            break;
        };
        let first = line_start(data, start);
        let crosses = data[start..end].contains(&b'\n');
        let last_end = line_end(
            data,
            if crosses {
                end.saturating_sub(1).max(start)
            } else {
                start
            },
        );
        if crosses && !show.multiline {
            // Line mode: a match may not span lines, so check each touched line alone.
            let mut ls = first;
            while ls <= last_end && ls < data.len() {
                let le = line_end(data, ls);
                if let Some((col, _)) = bound.find_line(&data[ls..le]) {
                    record(
                        &mut tally,
                        &mut lines,
                        data,
                        bound,
                        show,
                        lim,
                        (ls, le, col),
                    );
                }
                ls = le + 1;
            }
        } else {
            record(
                &mut tally,
                &mut lines,
                data,
                bound,
                show,
                lim,
                (first, last_end, start - first),
            );
        }
        pos = last_end + 1;
    }
    if tally.count == 0 {
        return Scan::Miss;
    }
    let shown = shown.strip_prefix("./").unwrap_or(shown);
    Scan::Found(tally.into_result(shown.to_string_lossy().into_owned()))
}

fn record(
    tally: &mut Tally,
    lines: &mut LineCounter,
    data: &[u8],
    bound: &Bound,
    show: &Show,
    lim: &Limits,
    (first, last_end, col): (usize, usize, usize),
) {
    let line_no = lines.at(data, first);
    let first_line_end = line_end(data, first);
    let rows = build_rows(
        data,
        bound,
        show,
        lim.width,
        (first, last_end, col),
        line_no,
    );
    tally.push(line_no, &data[first..first_line_end], rows);
}

fn build_rows(
    data: &[u8],
    bound: &Bound,
    show: &Show,
    width: usize,
    (first, last_end, col): (usize, usize, usize),
    line_no: usize,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut before = Vec::new();
    let mut at = first;
    for k in 1..=show.before {
        if at == 0 || k >= line_no {
            break;
        }
        let prev_start = line_start(data, at - 1);
        before.push((line_no - k, &data[prev_start..at - 1]));
        at = prev_start;
    }
    for (n, text) in before.into_iter().rev() {
        rows.push(Row {
            line: n,
            kind: '-',
            text: window(text, 0, width),
        });
    }
    let region = &data[first..last_end];
    if show.only_matching {
        for (s, e) in bound.spans(region).into_iter().take(MAX_ROWS_PER_HIT) {
            let mut piece = region[s..e].to_vec();
            if let Some(with) = &show.replace {
                piece = bound.replace(&piece, with);
            }
            let n = line_no + memchr::memchr_iter(b'\n', &region[..s]).count();
            rows.push(Row {
                line: n,
                kind: ':',
                text: window(&piece, 0, width),
            });
        }
    } else {
        let text = match &show.replace {
            Some(with) => bound.replace(region, with),
            None => region.to_vec(),
        };
        for (k, line) in text
            .split(|&c| c == b'\n')
            .take(MAX_ROWS_PER_HIT)
            .enumerate()
        {
            let at_col = if k == 0 { col } else { 0 };
            rows.push(Row {
                line: line_no + k,
                kind: ':',
                text: window(line, at_col, width),
            });
        }
    }
    let last_line_no = line_no + memchr::memchr_iter(b'\n', region).count();
    let mut next = last_end + 1;
    for k in 1..=show.after {
        if next >= data.len() {
            break;
        }
        let e = line_end(data, next);
        rows.push(Row {
            line: last_line_no + k,
            kind: '-',
            text: window(&data[next..e], 0, width),
        });
        next = e + 1;
    }
    rows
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

    fn push(&mut self, line: usize, first_line: &[u8], rows: Vec<Row>) {
        self.count += 1;
        let is_def = is_definition(first_line);
        self.def_count += usize::from(is_def);
        let bucket = if is_def {
            &mut self.defs
        } else {
            &mut self.uses
        };
        if bucket.len() < self.cap {
            bucket.push(Hit { line, rows });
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

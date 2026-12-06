//! Automatic search cache. The first complete scan of a big tree records a
//! small trigram filter for every file it reads anyway. Later searches in the
//! same tree skip the directory walk and every file whose filter rules out the
//! query, as long as its size and modification time are unchanged. The cache
//! lives in the user cache folder, never in the searched tree.

mod sig;
mod store;

use crate::noise::{self, Reason};
use crate::plan::Plan;
pub use crate::stat::{mtime_ns, Dir, Stat};
use crate::walk;
use sig::Sig;
pub use sig::Signer;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{self, AtomicUsize};
use std::time::{SystemTime, UNIX_EPOCH};
use store::{Base, Delta, DirRec, FileRec, Probe, Snapshot};

/// A record whose mtime is this close to the time it was taken is not trusted,
/// because the file may change again within the same timestamp tick.
const FRESH_NS: u64 = 2_000_000_000;
/// Total size of all caches. The least recently used roots go first.
const MAX_TOTAL_BYTES: u64 = 1 << 30;
/// With more changed folders than this, a fresh walk is cheaper than relisting.
const MAX_RELIST: usize = 256;
const RULE_NAMES: [&str; 3] = [".gitignore", ".ignore", ".rgignore"];
pub const FLAG_GENERATED: u8 = Reason::Generated as u8;
pub const FLAG_LARGE: u8 = Reason::Large as u8;

/// SCANT_CACHE_TRACE=1 prints what the cache did to stderr.
pub fn trace(msg: impl FnOnce() -> String) {
    if std::env::var_os("SCANT_CACHE_TRACE").is_some() {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let t = START.get_or_init(std::time::Instant::now).elapsed();
        let line = format!("scant cache: {} ({t:.1?})\n", msg());
        let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
    }
}

pub fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// Modification time of a path, 0 when it does not exist.
fn stamp(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| mtime_ns(&m).max(1))
}

/// SCANT_NO_CACHE=1 turns the cache off.
pub fn disabled_by_env() -> bool {
    std::env::var_os("SCANT_NO_CACHE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// Trees with fewer files than this are fast enough without a cache.
pub fn min_files() -> usize {
    std::env::var("SCANT_CACHE_MIN_FILES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000)
}

/// Folder that holds every cache. SCANT_CACHE_DIR overrides it.
fn cache_home() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SCANT_CACHE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));
    base.map(|d| d.join("scant"))
}

/// The path a root is known by: symlinks resolved on Unix, so a tree reached
/// through two paths (macOS /var and /private/var) shares one cache.
fn root_key(root: &Path) -> std::io::Result<PathBuf> {
    #[cfg(unix)]
    if let Ok(p) = fs::canonicalize(root) {
        return Ok(p);
    }
    std::path::absolute(root)
}

/// One folder per absolute root, named by a hash of the path.
fn store_dir(root_abs: &Path) -> Option<PathBuf> {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root_abs.as_os_str().as_encoded_bytes() {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    Some(cache_home()?.join(format!("{h:016x}")))
}

fn parent_of(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

fn name_of(rel: &str) -> &str {
    rel.rfind('/').map_or(rel, |i| &rel[i + 1..])
}

/// Sort order of cached files: by folder, then by path, so the files of one
/// folder sit next to each other.
pub fn order(a: &str, b: &str) -> Ordering {
    parent_of(a).cmp(parent_of(b)).then_with(|| a.cmp(b))
}

/// A path below the root from its folder and its name.
pub fn join_rel(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn under(rel: &str, dir: &str) -> bool {
    dir.is_empty()
        || (rel.len() > dir.len() && rel.starts_with(dir) && rel.as_bytes()[dir.len()] == b'/')
}

/// Path below the root with forward slashes. None for paths that are not UTF-8.
pub fn rel_of(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rest.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

fn join(root: &Path, rel: &str) -> PathBuf {
    if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    }
}

/// Ignore files of a walked folder that change which files a walk sees.
/// Creating or deleting one changes the folder mtime, so only existing ones
/// are recorded, plus git's exclude file, which lives one level deeper.
pub fn dir_rules(dir_abs: &Path, out: &mut Vec<(PathBuf, u64)>) {
    for name in RULE_NAMES {
        let p = dir_abs.join(name);
        match stamp(&p) {
            0 => {}
            m => out.push((p, m)),
        }
    }
    if dir_abs.join(".git").exists() {
        let p = dir_abs.join(".git").join("info").join("exclude");
        let m = stamp(&p);
        out.push((p, m));
    }
}

/// Rule files outside the walk: ignore files and git folders in every parent
/// of the root, and the global git config and excludes. Missing files are
/// recorded too, so creating one is noticed.
fn outer_rules(root_abs: &Path) -> Vec<(PathBuf, u64)> {
    let mut paths = Vec::new();
    for dir in root_abs.ancestors().skip(1) {
        paths.extend(RULE_NAMES.iter().map(|n| dir.join(n)));
        paths.push(dir.join(".git"));
        paths.push(dir.join(".git").join("info").join("exclude"));
    }
    paths.extend(ignore::gitignore::gitconfig_excludes_path());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".config")));
    paths.extend(home.map(|h| h.join(".gitconfig")));
    if let Some(x) = xdg {
        paths.push(x.join("git").join("config"));
        paths.push(x.join("git").join("ignore"));
    }
    paths.into_iter().map(|p| (p.clone(), stamp(&p))).collect()
}

type ClassBits = Vec<Vec<u64>>;

fn combine(parts: impl Iterator<Item = ClassBits>, and: bool) -> Option<ClassBits> {
    parts.reduce(|mut a, b| {
        for (x, y) in a.iter_mut().zip(b) {
            for (p, q) in x.iter_mut().zip(y) {
                if and {
                    *p &= q;
                } else {
                    *p |= q;
                }
            }
        }
        a
    })
}

/// Per filter class, one bit per file: may this file match the plan.
/// None means every file may match.
fn eval_base(
    base: &Probe,
    plan: &Plan,
    rows: &mut HashMap<(usize, usize), Vec<u64>>,
) -> Option<ClassBits> {
    match plan {
        Plan::Any => None,
        Plan::Lit(s) => {
            let hashes = sig::literal_hashes(s);
            if hashes.is_empty() {
                return None;
            }
            let mut out = Vec::with_capacity(sig::CLASSES);
            for class in 0..sig::CLASSES {
                let mut acc = vec![u64::MAX; base.row_words(class)];
                for &h in &hashes {
                    if acc.iter().all(|&w| w == 0) {
                        break;
                    }
                    let r = sig::row(h, sig::MIN_BITS + class as u32);
                    let row = match rows.entry((class, r)) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        // A read error means nothing can be ruled out.
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(base.read_row(class, r).ok()?)
                        }
                    };
                    acc.iter_mut().zip(row.iter()).for_each(|(a, b)| *a &= b);
                }
                out.push(acc);
            }
            Some(out)
        }
        Plan::And(parts) => combine(parts.iter().filter_map(|p| eval_base(base, p, rows)), true),
        Plan::Or(parts) => {
            let all: Option<Vec<ClassBits>> =
                parts.iter().map(|p| eval_base(base, p, rows)).collect();
            combine(all?.into_iter(), false)
        }
    }
}

fn sig_allows(plan: &Plan, s: &Sig) -> bool {
    match plan {
        Plan::Any => true,
        Plan::Lit(lit) => s.may_hold(&sig::literal_hashes(lit)),
        Plan::And(parts) => parts.iter().all(|p| sig_allows(p, s)),
        Plan::Or(parts) => parts.iter().any(|p| sig_allows(p, s)),
    }
}

/// What the cache knows about one file.
#[derive(Clone, Copy)]
pub struct Known {
    size: u64,
    mtime: u64,
    seen: u64,
    pub flag: u8,
    has_sig: bool,
    allowed: bool,
}

impl Known {
    /// The file is the same as when its record was taken.
    pub fn trusted(&self, st: Stat) -> bool {
        self.size == st.size
            && self.mtime == st.mtime
            && self.mtime.saturating_add(FRESH_NS) < self.seen
    }

    /// The filter allows a match, or there is no filter. Such files are read
    /// first, so a search that stops early rarely needs the others.
    pub fn may_match(&self) -> bool {
        !self.has_sig || self.allowed
    }

    /// The file is unchanged and its filter proves it cannot match.
    pub fn rules_out(&self, st: Stat) -> bool {
        self.has_sig && !self.allowed && self.trusted(st)
    }
}

/// What a scan learned about one file.
pub enum Fact {
    Fresh {
        stat: Stat,
        seen: u64,
        flag: u8,
        sig: Option<Sig>,
    },
    /// Same as the cached record.
    Unchanged,
}

impl Fact {
    fn into_rec(self, rel: String) -> Option<FileRec> {
        match self {
            Fact::Fresh {
                stat,
                seen,
                flag,
                sig,
            } => Some(FileRec {
                rel,
                size: stat.size,
                mtime: stat.mtime,
                seen,
                flag,
                sig,
            }),
            Fact::Unchanged => None,
        }
    }
}

pub struct Entry<'a> {
    pub dir: &'a str,
    pub name: &'a str,
    pub known: Known,
}

enum Items<'a> {
    Base(std::ops::Range<usize>),
    Recs(Vec<&'a FileRec>),
}

/// The files of one folder.
pub struct Group<'a> {
    pub dir: &'a str,
    items: Items<'a>,
}

/// Base and delta merged, with a query plan applied.
pub struct View {
    dir: PathBuf,
    root: PathBuf,
    root_abs: PathBuf,
    base: Base,
    dead: Vec<bool>,
    recs: BTreeMap<String, FileRec>,
    delta_files: BTreeMap<String, Option<FileRec>>,
    delta_dirs: BTreeMap<String, Option<DirRec>>,
    allowed: Option<ClassBits>,
    plan: Plan,
    dirty: bool,
}

impl View {
    fn known_base(&self, i: usize) -> Known {
        let b = &self.base;
        let class = b.class(i);
        let has_sig = class != store::NO_SIG;
        let allowed = !has_sig
            || self.allowed.as_ref().is_none_or(|bits| {
                let s = b.slot(i) as usize;
                bits[usize::from(class)][s >> 6] & (1 << (s & 63)) != 0
            });
        Known {
            size: b.size(i),
            mtime: b.mtime(i),
            seen: b.seen(i),
            flag: b.flag(i),
            has_sig,
            allowed,
        }
    }

    fn known_rec(&self, r: &FileRec) -> Known {
        Known {
            size: r.size,
            mtime: r.mtime,
            seen: r.seen,
            flag: r.flag,
            has_sig: r.sig.is_some(),
            allowed: r.sig.as_ref().is_none_or(|s| sig_allows(&self.plan, s)),
        }
    }

    pub fn known(&self, rel: &str) -> Option<Known> {
        if let Some(r) = self.recs.get(rel) {
            return Some(self.known_rec(r));
        }
        self.base
            .find(rel)
            .filter(|&i| !self.dead[i])
            .map(|i| self.known_base(i))
    }

    /// Folder path for opening, relative to where the search runs.
    pub fn dir_path(&self, dir: &str) -> PathBuf {
        join(&self.root, dir)
    }

    /// Every live file, grouped by folder.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let b = &self.base;
        let mut out: Vec<Group> = (0..b.group_count())
            .map(|k| Group {
                dir: b.group_dir(k),
                items: Items::Base(b.group_range(k)),
            })
            .collect();
        let mut extra: BTreeMap<&str, Vec<&FileRec>> = BTreeMap::new();
        for r in self.recs.values() {
            extra.entry(parent_of(&r.rel)).or_default().push(r);
        }
        out.extend(extra.into_iter().map(|(dir, recs)| Group {
            dir,
            items: Items::Recs(recs),
        }));
        out
    }

    /// The live files of one group.
    pub fn entries<'a>(&'a self, g: &'a Group<'a>) -> Vec<Entry<'a>> {
        match &g.items {
            Items::Base(range) => range
                .clone()
                .filter(|&i| !self.dead[i])
                .map(|i| Entry {
                    dir: g.dir,
                    name: self.base.name(i),
                    known: self.known_base(i),
                })
                .collect(),
            Items::Recs(recs) => recs
                .iter()
                .map(|r| Entry {
                    dir: g.dir,
                    name: name_of(&r.rel),
                    known: self.known_rec(r),
                })
                .collect(),
        }
    }

    /// Remembers what a warm search learned about one file.
    pub fn learn(&mut self, rel: &str, fact: Fact) {
        if let Some(rec) = fact.into_rec(rel.to_string()) {
            self.put_file(rel, Some(rec));
            self.dirty = true;
        }
    }
}

/// Where a search should look.
pub enum Route {
    /// Search the cached file list. Run a DirCheck and View::apply alongside
    /// to bring it up to date.
    Cache(Box<View>),
    /// Walk the tree. rebuild says the cache is missing or unusable.
    Walk { rebuild: bool },
}

/// True when the plan names a literal of at least 3 bytes that every match
/// must contain, so the filters can rule files out.
fn selective(plan: &Plan) -> bool {
    match plan {
        Plan::Any => false,
        Plan::Lit(s) => s.len() >= 3,
        Plan::And(parts) => parts.iter().any(selective),
        Plan::Or(parts) => !parts.is_empty() && parts.iter().all(selective),
    }
}

/// Picks the cache or a walk for one search. Only the fixed start of the cache
/// and the filter rows the plan needs are read before the choice. A search
/// that stops after a few hits walks when many files may match, because the
/// walk finds those hits sooner.
pub fn route(root: &Path, plan: Plan, early_stop: bool) -> Route {
    let Some((root_abs, dir)) = root_key(root)
        .ok()
        .and_then(|abs| store_dir(&abs).map(|d| (abs, d)))
    else {
        return Route::Walk { rebuild: false };
    };
    let Some(probe) = Probe::open(&dir) else {
        return Route::Walk { rebuild: true };
    };
    if !selective(&plan) {
        return Route::Walk { rebuild: false };
    }
    let allowed = eval_base(&probe, &plan, &mut HashMap::new());
    let count = allowed.as_ref().map_or(probe.n, |bits| {
        bits.iter().flatten().map(|w| w.count_ones() as usize).sum()
    });
    if early_stop && count * 10 > probe.n {
        return Route::Walk { rebuild: false };
    }
    trace(|| format!("{count} of {} files may match", probe.n));
    probe.touch(SystemTime::now());
    match probe.load(&root_abs) {
        Some(base) => Route::Cache(Box::new(view_of(base, dir, root, root_abs, plan, allowed))),
        None => Route::Walk { rebuild: true },
    }
}

/// Base and delta merged, as they are on disk.
fn load_view(root: &Path, plan: Plan) -> Option<View> {
    let root_abs = root_key(root).ok()?;
    let dir = store_dir(&root_abs)?;
    let base = Base::load(&dir, &root_abs)?;
    let allowed = eval_base(&base, &plan, &mut HashMap::new());
    Some(view_of(base, dir, root, root_abs, plan, allowed))
}

fn view_of(
    base: Base,
    dir: PathBuf,
    root: &Path,
    root_abs: PathBuf,
    plan: Plan,
    allowed: Option<ClassBits>,
) -> View {
    let delta = store::read_delta(&dir, base.built_at).unwrap_or_default();
    let mut view = View {
        dead: vec![false; base.len()],
        dir,
        root: root.to_path_buf(),
        root_abs,
        base,
        recs: BTreeMap::new(),
        delta_files: BTreeMap::new(),
        delta_dirs: BTreeMap::new(),
        allowed,
        plan,
        dirty: false,
    };
    for (rel, d) in delta.dirs {
        view.put_dir(&rel, d);
    }
    for (rel, f) in delta.files {
        view.put_file(&rel, f);
    }
    view.dirty = false;
    view
}

/// Checks folder mtimes and rule files. Any number of threads may call
/// work, alongside other work, before finish collects the results.
pub struct DirCheck<'a> {
    root: &'a Path,
    view: &'a View,
    /// Built by the first thread that gets here, so a search that stops early
    /// never pays for it.
    dirs: std::sync::OnceLock<Vec<(&'a str, u64, u64)>>,
    base: &'a Base,
    next: AtomicUsize,
    next_rule: AtomicUsize,
    rules_same: atomic::AtomicBool,
}

/// Folders whose mtime changed, or None when a full walk is needed.
pub struct DirReport(Option<Vec<(String, Option<u64>)>>);

impl View {
    /// Replaces, adds or removes one file in the merged self and the delta.
    fn put_file(&mut self, rel: &str, rec: Option<FileRec>) {
        if let Some(i) = self.base.find(rel) {
            self.dead[i] = true;
        }
        self.recs.remove(rel);
        if let Some(r) = &rec {
            self.recs.insert(rel.to_string(), r.clone());
        }
        self.delta_files.insert(rel.to_string(), rec);
        self.dirty = true;
    }

    fn put_dir(&mut self, rel: &str, rec: Option<DirRec>) {
        self.delta_dirs.insert(rel.to_string(), rec);
        self.dirty = true;
    }

    /// Every live folder as (path, mtime, seen): base folders not replaced by
    /// the delta, then the delta's own.
    fn dir_list(&self) -> Vec<(&str, u64, u64)> {
        let b = &self.base;
        let mut out: Vec<(&str, u64, u64)> = (0..b.dir_len())
            .map(|i| b.dir_rel(i))
            .zip((0..b.dir_len()).map(|i| b.dir_stamp(i)))
            .filter(|(rel, _)| self.delta_dirs.is_empty() || !self.delta_dirs.contains_key(*rel))
            .map(|(rel, (m, s))| (rel, m, s))
            .collect();
        out.extend(
            self.delta_dirs
                .values()
                .flatten()
                .map(|d| (d.rel.as_str(), d.mtime, d.seen)),
        );
        out
    }

    fn has_dir(&self, rel: &str) -> bool {
        if let Some(d) = self.delta_dirs.get(rel) {
            return d.is_some();
        }
        let b = &self.base;
        let i = partition(b.dir_len(), |i| b.dir_rel(i) < rel);
        i < b.dir_len() && b.dir_rel(i) == rel
    }

    /// Live files directly in a folder.
    fn files_in(&self, dir: &str) -> Vec<String> {
        let b = &self.base;
        let range = b.group_of_dir(dir).map_or(0..0, |k| b.group_range(k));
        let mut out: Vec<String> = range
            .filter(|&i| !self.dead[i])
            .map(|i| join_rel(dir, b.name(i)))
            .collect();
        out.extend(self.recs.keys().filter(|r| parent_of(r) == dir).cloned());
        out
    }

    fn remove_tree(&mut self, dir: &str) {
        let gone: Vec<String> = self
            .dir_list()
            .into_iter()
            .map(|d| d.0)
            .filter(|d| *d == dir || under(d, dir))
            .map(str::to_string)
            .collect();
        for d in gone {
            self.put_dir(&d, None);
        }
        let b = &self.base;
        let files: Vec<String> = (0..b.group_count())
            .filter(|&k| b.group_dir(k) == dir || under(b.group_dir(k), dir))
            .flat_map(|k| b.group_range(k).map(move |i| (k, i)))
            .filter(|&(_, i)| !self.dead[i])
            .map(|(k, i)| join_rel(b.group_dir(k), b.name(i)))
            .chain(self.recs.keys().filter(|r| under(r, dir)).cloned())
            .collect();
        for f in files {
            self.put_file(&f, None);
        }
    }

    /// Relists one changed folder. False when an ignore rule appeared or went away,
    /// or a name is not UTF-8, which needs a full walk.
    fn relist(&mut self, rel: &str) -> bool {
        let seen = now_ns();
        let dir_abs = join(&self.root_abs, rel);
        let mut now_rules = Vec::new();
        dir_rules(&dir_abs, &mut now_rules);
        let known = self.base.rules_in(&dir_abs);
        if now_rules.len() != known.len() || now_rules.iter().any(|(p, _)| !known.contains(&p)) {
            return false;
        }
        let Ok(meta) = fs::metadata(&dir_abs) else {
            return false;
        };
        let (mut files, mut subdirs) = (Vec::new(), Vec::new());
        for e in walk::standard(&join(&self.root, rel), Some(1)).build() {
            let Ok(e) = e else { return false };
            if e.depth() != 1 {
                continue;
            }
            let Some(r) = rel_of(&self.root, e.path()) else {
                return false;
            };
            match e.file_type() {
                Some(t) if t.is_file() => files.push(r),
                Some(t) if t.is_dir() => subdirs.push(r),
                _ => {}
            }
        }
        let had = self.files_in(rel);
        for f in files.iter().filter(|f| !had.contains(f)) {
            self.put_file(f, Some(new_file(f)));
        }
        for f in had.iter().filter(|f| !files.contains(f)) {
            self.put_file(f, None);
        }
        let known_subdirs: Vec<String> = self
            .dir_list()
            .into_iter()
            .map(|d| d.0)
            .filter(|d| !d.is_empty() && *d != rel && parent_of(d) == rel)
            .map(str::to_string)
            .collect();
        for d in known_subdirs.iter().filter(|d| !subdirs.contains(d)) {
            self.remove_tree(d);
        }
        for d in subdirs.iter().filter(|d| !known_subdirs.contains(d)) {
            if !self.add_tree(d) {
                return false;
            }
        }
        let rec = DirRec {
            rel: rel.to_string(),
            mtime: mtime_ns(&meta),
            seen,
        };
        self.put_dir(rel, Some(rec));
        true
    }

    /// Walks a folder that is new since the cache was written.
    fn add_tree(&mut self, rel: &str) -> bool {
        let seen = now_ns();
        for e in walk::standard(&join(&self.root, rel), None).build() {
            let Ok(e) = e else { return false };
            let Some(r) = rel_of(&self.root, e.path()) else {
                return false;
            };
            match e.file_type() {
                Some(t) if t.is_dir() => {
                    let mut rules = Vec::new();
                    dir_rules(&join(&self.root_abs, &r), &mut rules);
                    let Ok(meta) = fs::metadata(e.path()) else {
                        return false;
                    };
                    if !rules.is_empty() {
                        return false;
                    }
                    let rec = DirRec {
                        rel: r.clone(),
                        mtime: mtime_ns(&meta),
                        seen,
                    };
                    self.put_dir(&r, Some(rec));
                }
                Some(t) if t.is_file() => self.put_file(&r, Some(new_file(&r))),
                _ => {}
            }
        }
        true
    }
}

impl<'a> DirCheck<'a> {
    pub fn new(view: &'a View) -> DirCheck<'a> {
        DirCheck {
            root: &view.root,
            view,
            dirs: std::sync::OnceLock::new(),
            base: &view.base,
            next: AtomicUsize::new(0),
            next_rule: AtomicUsize::new(0),
            rules_same: atomic::AtomicBool::new(true),
        }
    }

    /// Takes chunks of folders until none are left. Returns the changed ones.
    pub fn work(&self) -> Vec<(String, Option<u64>)> {
        let mut changed = Vec::new();
        loop {
            let r = self.next_rule.fetch_add(64, atomic::Ordering::Relaxed);
            if let Some(same) = self.base.rules_unchanged(r, 64, stamp) {
                if !same {
                    self.rules_same.store(false, atomic::Ordering::Relaxed);
                }
                continue;
            }
            let dirs = self.dirs.get_or_init(|| self.view.dir_list());
            let start = self.next.fetch_add(256, atomic::Ordering::Relaxed);
            if start >= dirs.len() {
                return changed;
            }
            for &(rel, mtime, seen) in dirs.iter().skip(start).take(256) {
                let now = fs::metadata(join(self.root, rel))
                    .ok()
                    .filter(fs::Metadata::is_dir)
                    .map(|m| mtime_ns(&m));
                if now != Some(mtime) || mtime.saturating_add(FRESH_NS) >= seen {
                    changed.push((rel.to_string(), now));
                }
            }
        }
    }

    pub fn finish(self, parts: impl IntoIterator<Item = Vec<(String, Option<u64>)>>) -> DirReport {
        let changed: Vec<_> = parts.into_iter().flatten().collect();
        let ok = self.rules_same.into_inner() && changed.len() <= MAX_RELIST;
        DirReport(ok.then_some(changed))
    }
}

impl View {
    /// Relists the changed folders. Returns the files that are new since the
    /// cache was written, or None when a full walk is needed.
    pub fn apply(&mut self, report: DirReport) -> Option<Vec<String>> {
        let changed = report.0?;
        let before: Vec<String> = self.recs.keys().cloned().collect();
        for (rel, m) in changed {
            if !self.has_dir(&rel) {
                continue; // already removed with a parent
            }
            let ok = match m {
                None if rel.is_empty() => false,
                None => {
                    self.remove_tree(&rel);
                    true
                }
                Some(_) => self.relist(&rel),
            };
            if !ok {
                return None;
            }
        }
        Some(
            self.recs
                .keys()
                .filter(|r| !before.contains(r))
                .cloned()
                .collect(),
        )
    }
}

/// First index in 0..n where pred is false. pred must be true then false.
fn partition(n: usize, pred: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if pred(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

fn new_file(rel: &str) -> FileRec {
    let generated = noise::is_generated(Path::new(rel));
    FileRec {
        rel: rel.to_string(),
        size: 0,
        mtime: 0,
        seen: 0,
        flag: if generated { FLAG_GENERATED } else { 0 },
        sig: None,
    }
}

/// What a complete walk saw.
#[derive(Default)]
pub struct Walked {
    dirs: Vec<DirRec>,
    rules: Vec<(PathBuf, u64)>,
    files: Vec<(String, Fact)>,
    /// A path could not be recorded, so the walk must not be saved.
    broken: bool,
}

impl Walked {
    pub fn dir(&mut self, root: &Path, path: &Path, started: u64) {
        let (Some(rel), Ok(abs), Ok(meta)) = (
            rel_of(root, path),
            std::path::absolute(path),
            fs::metadata(path),
        ) else {
            self.broken = true;
            return;
        };
        dir_rules(&abs, &mut self.rules);
        self.dirs.push(DirRec {
            rel,
            mtime: mtime_ns(&meta),
            seen: started,
        });
    }

    pub fn file(&mut self, root: &Path, path: &Path, fact: Fact) {
        match rel_of(root, path) {
            Some(rel) => self.files.push((rel, fact)),
            None => self.broken = true,
        }
    }

    pub fn broken(&mut self) {
        self.broken = true;
    }

    pub fn merge(&mut self, other: Walked) {
        self.dirs.extend(other.dirs);
        self.rules.extend(other.rules);
        self.files.extend(other.files);
        self.broken |= other.broken;
    }
}

/// Saves a complete walk as a new base. Unchanged files keep their old record.
pub fn save_walk(root: &Path, started: u64, walked: Walked, old: Option<&View>) -> bool {
    if walked.broken {
        return false;
    }
    let Ok(root_abs) = root_key(root) else {
        return false;
    };
    let Some(dir) = store_dir(&root_abs) else {
        return false;
    };
    let mut class_sigs: HashMap<u8, Vec<Sig>> = HashMap::new();
    let mut files = Vec::with_capacity(walked.files.len());
    for (rel, fact) in walked.files {
        let rec = match fact {
            Fact::Unchanged => old.and_then(|v| keep(v, rel.clone(), &mut class_sigs)),
            fresh => fresh.into_rec(rel.clone()),
        };
        files.push(rec.unwrap_or_else(|| new_file(&rel)));
    }
    files.sort_unstable_by(|a, b| order(&a.rel, &b.rel));
    let mut dirs = walked.dirs;
    dirs.sort_by(|a, b| a.rel.cmp(&b.rel));
    let mut rules = outer_rules(&root_abs);
    rules.extend(walked.rules);
    let snap = Snapshot {
        root: root_abs,
        built_at: started,
        rules,
        dirs,
        files,
    };
    let ok = store::write_base(&dir, &snap).is_ok();
    evict(&dir);
    ok
}

/// The cached record of an unchanged file, filter included.
fn keep(view: &View, rel: String, class_sigs: &mut HashMap<u8, Vec<Sig>>) -> Option<FileRec> {
    if let Some(r) = view.recs.get(&rel) {
        return Some(r.clone());
    }
    let i = view.base.find(&rel).filter(|&i| !view.dead[i])?;
    let b = &view.base;
    let sig = match b.class(i) {
        store::NO_SIG => None,
        c => {
            if let std::collections::hash_map::Entry::Vacant(e) = class_sigs.entry(c) {
                e.insert(b.class_sigs(usize::from(c)).ok()?);
            }
            Some(class_sigs[&c].get(b.slot(i) as usize)?.clone())
        }
    };
    Some(FileRec {
        rel,
        size: b.size(i),
        mtime: b.mtime(i),
        seen: b.seen(i),
        flag: b.flag(i),
        sig,
    })
}

/// Writes what a warm search learned as a small delta. When the delta has
/// grown large, a background rebuild folds it into a new base.
pub fn save_view(view: View, root: &Path) {
    if !view.dirty {
        return;
    }
    let changes = view.delta_files.len() + view.delta_dirs.len();
    if changes > (view.base.len() / 16).max(1024) && request_rebuild(root) {
        return;
    }
    let delta = Delta {
        dirs: view.delta_dirs.into_iter().collect(),
        files: view.delta_files.into_iter().collect(),
    };
    let _ = store::write_delta(&view.dir, view.base.built_at, &delta);
}

const LOCK_FILE: &str = "build.lock";
/// A lock older than this belongs to a builder that died.
const LOCK_STALE_SECS: u64 = 300;

/// Starts a background process that builds the cache of a root, unless one
/// is already running. True when a build is running or was started.
pub fn request_rebuild(root: &Path) -> bool {
    let (Ok(root_abs), Ok(exe)) = (root_key(root), std::env::current_exe()) else {
        return false;
    };
    let Some(dir) = store_dir(&root_abs) else {
        return false;
    };
    let lock = dir.join(LOCK_FILE);
    let busy = fs::metadata(&lock)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|age| age.as_secs() < LOCK_STALE_SECS));
    if busy {
        return true;
    }
    if fs::create_dir_all(&dir).is_err()
        || fs::write(&lock, std::process::id().to_string()).is_err()
    {
        return false;
    }
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(format!("--refresh-cache={}", root_abs.display()))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::spawn::detach(&mut cmd);
    let started = cmd.spawn().is_ok();
    if !started {
        let _ = fs::remove_file(&lock);
    }
    started
}

/// Sends what one walker thread recorded when the thread is done.
struct Recorder {
    walked: Walked,
    tx: std::sync::mpsc::Sender<Walked>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.tx.send(std::mem::take(&mut self.walked));
    }
}

/// What the builder learns about one file. Unchanged files are not read.
fn sign_file(path: &Path, old: Option<Known>, signer: &mut Signer) -> Option<Fact> {
    let seen = now_ns();
    if noise::is_generated(path) {
        let none = Stat { size: 0, mtime: 0 };
        return Some(Fact::Fresh {
            stat: none,
            seen,
            flag: FLAG_GENERATED,
            sig: None,
        });
    }
    let stat = Stat::path(path)?;
    if stat.size > noise::MAX_BYTES {
        return Some(Fact::Fresh {
            stat,
            seen,
            flag: FLAG_LARGE,
            sig: None,
        });
    }
    if old.is_some_and(|k| k.has_sig && k.trusted(stat)) {
        return Some(Fact::Unchanged);
    }
    let sig = fs::read(path).ok().map(|data| signer.sign(&data));
    Some(Fact::Fresh {
        stat,
        seen,
        flag: 0,
        sig,
    })
}

/// Walks a root and writes a new base: the body of the background builder.
pub fn rebuild(root: &Path) -> Result<String, String> {
    lower_priority();
    let root = root_key(root).map_err(|e| e.to_string())?;
    let lock = store_dir(&root).map(|d| d.join(LOCK_FILE));
    let old = load_view(&root, Plan::Any);
    let started = now_ns();
    let (tx, rx) = std::sync::mpsc::channel();
    walk::standard(&root, None).build_parallel().run(|| {
        let mut rec = Recorder {
            walked: Walked::default(),
            tx: tx.clone(),
        };
        let mut signer = Signer::default();
        let (root, old) = (&root, old.as_ref());
        Box::new(move |entry| {
            let Ok(e) = entry else {
                rec.walked.broken();
                return ignore::WalkState::Continue;
            };
            match e.file_type() {
                Some(t) if t.is_dir() => rec.walked.dir(root, e.path(), started),
                Some(t) if t.is_file() => {
                    let known = old.and_then(|v| rel_of(root, e.path()).and_then(|r| v.known(&r)));
                    if let Some(fact) = sign_file(e.path(), known, &mut signer) {
                        rec.walked.file(root, e.path(), fact);
                    }
                }
                _ => {}
            }
            ignore::WalkState::Continue
        })
    });
    drop(tx);
    let mut walked = Walked::default();
    rx.into_iter().for_each(|w| walked.merge(w));
    let files = walked.files.len();
    let saved = save_walk(&root, started, walked, old.as_ref());
    if let Some(l) = lock {
        let _ = fs::remove_file(l);
    }
    if saved {
        Ok(format!("cache written for {} files", files))
    } else {
        Err("cache not written".into())
    }
}

#[cfg(unix)]
fn lower_priority() {
    let _ = rustix::process::nice(10);
}

#[cfg(not(unix))]
fn lower_priority() {}

/// Removes the least recently used caches until the total fits the cap.
fn evict(keep: &Path) {
    let Some(home) = keep.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(home) else {
        return;
    };
    let mut roots: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let base = fs::metadata(e.path().join(store::BASE_FILE)).ok()?;
            let delta = fs::metadata(e.path().join(store::DELTA_FILE)).map_or(0, |m| m.len());
            Some((base.modified().ok()?, base.len() + delta, e.path()))
        })
        .collect();
    roots.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut total = 0u64;
    for (_, size, path) in roots {
        total += size;
        if total > MAX_TOTAL_BYTES && path != keep {
            let _ = fs::remove_dir_all(&path);
        }
    }
}

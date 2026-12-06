//! Modules and the imports between them, for --deps and --map. A module is
//! a folder cut to --depth.

use super::lang;
use super::render::Graph;
use super::{cap, Ctx, Format};
use crate::search::Query;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// Every supported source file below the search paths, with its module:
/// its folder, cut to the depth.
fn module_files(ctx: &Ctx) -> Result<Vec<(String, PathBuf)>, String> {
    let mut q = ctx.base.clone();
    q.regex = String::from("(?:)");
    q.exact = true;
    q.cache = false;
    let files: Vec<PathBuf> = walk_files(&q)?;
    Ok(files
        .into_iter()
        .filter(|p| lang::for_path(p).is_some())
        .map(|p| (module_of(&p, ctx.depth), p))
        .collect())
}

fn walk_files(q: &Query) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let (tx, rx) = std::sync::mpsc::channel();
    crate::walk::parallel(&q.walk)?.run(|| {
        let tx = tx.clone();
        Box::new(move |e| {
            if let Ok(e) = e {
                if e.file_type().is_some_and(|t| t.is_file())
                    && !crate::noise::is_generated(e.path())
                {
                    let _ = tx.send(e.into_path());
                }
            }
            ignore::WalkState::Continue
        })
    });
    drop(tx);
    out.extend(rx);
    out.sort();
    Ok(out)
}

fn module_of(path: &Path, depth: usize) -> String {
    let parts: Vec<String> = path
        .parent()
        .into_iter()
        .flat_map(|p| p.components())
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .take(depth.max(1))
        .collect();
    if parts.is_empty() {
        ".".into()
    } else {
        parts.join("/")
    }
}

/// Import edges between modules: each import is matched to a module of the
/// tree when it names one, and kept as an outside dependency otherwise.
fn import_graph(ctx: &Ctx, files: &[(String, PathBuf)]) -> Graph {
    let resolver = Resolver::new(files, ctx.depth);
    // Per file: its module and each module it imports, counted, so a big
    // tree holds one entry per file and target instead of one per import.
    let mut found = super::par_each(files, |(module, path)| {
        let Some(lang) = lang::for_path(path) else {
            return Vec::new();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let mut targets: BTreeMap<String, usize> = BTreeMap::new();
        for cap in lang.imports.captures_iter(&text) {
            // A Rust "mod name;" is a file or folder next to this one.
            let sub = cap.name("sub").map(|m| format!("./{}", m.as_str()));
            let Some(raw) = sub.or_else(|| {
                cap.iter()
                    .skip(1)
                    .flatten()
                    .next()
                    .map(|m| m.as_str().to_string())
            }) else {
                continue;
            };
            let target = resolver.resolve(&raw, path);
            if !target.is_empty() && target != *module {
                *targets.entry(target).or_default() += 1;
            }
        }
        vec![(module.as_str(), targets)]
    });
    // Threads finish in any order, the graph must not.
    found.sort_unstable_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(&b.1)));
    let mut g = Graph::default();
    for (module, targets) in found {
        g.node(module, "");
        for (target, n) in targets {
            for _ in 0..n {
                g.edge(module, &target);
            }
        }
    }
    g
}

/// Longest path suffix an import is matched on. Java packages need four
/// (com/acme/data/Repo), more only costs memory on big trees.
const MAX_SUFFIX: usize = 5;

/// Finds the module an import points at by matching its words against the
/// folder and file paths of the tree, so it works the same for Rust paths,
/// Go module paths, Java packages, PHP namespaces and Python modules.
struct Resolver {
    /// Lowercase path suffix, such as "data/repo", to the modules of the
    /// folders and files that end with it, in path order.
    by_suffix: HashMap<String, Vec<String>>,
    /// Whole lowercase path of a folder, or a file without its extension, to
    /// its module. For relative imports.
    exact: HashMap<String, String>,
    depth: usize,
}

impl Resolver {
    fn new(files: &[(String, PathBuf)], depth: usize) -> Self {
        let mut r = Resolver {
            by_suffix: HashMap::new(),
            exact: HashMap::new(),
            depth: depth.max(1),
        };
        let mut seen_dirs = HashSet::new();
        for (module, path) in files {
            let mut segs = parts_of(path.parent().unwrap_or(Path::new("")));
            for j in 1..=segs.len() {
                let dir = &segs[..j];
                if seen_dirs.insert(dir.join("/")) {
                    let m = r.module_of(dir);
                    r.add(dir, &m);
                }
            }
            if let Some(stem) = path.file_stem() {
                segs.push(stem.to_string_lossy().into_owned());
                r.add(&segs, module);
            }
        }
        r
    }

    fn module_of(&self, dir: &[String]) -> String {
        if dir.is_empty() {
            ".".into()
        } else {
            dir[..dir.len().min(self.depth)].join("/")
        }
    }

    fn add(&mut self, segs: &[String], module: &str) {
        self.exact
            .insert(segs.join("/").to_lowercase(), module.to_string());
        for i in segs.len().saturating_sub(MAX_SUFFIX)..segs.len() {
            let list = self
                .by_suffix
                .entry(segs[i..].join("/").to_lowercase())
                .or_default();
            if !list.iter().any(|m| m == module) {
                list.push(module.to_string());
            }
        }
    }

    /// The module RAW points at, or a short name for an outside package.
    fn resolve(&self, raw: &str, from: &Path) -> String {
        if let Some(parts) = relative(raw, from) {
            // The longest leading part that is a folder or file of the tree.
            // What follows it names items inside, such as a type.
            for k in (1..=parts.len()).rev() {
                if let Some(m) = self.exact.get(&parts[..k].join("/").to_lowercase()) {
                    return m.clone();
                }
            }
            // A file scant does not parse: the folder it is in.
            return self.module_of(&parts[..parts.len().saturating_sub(1)]);
        }
        let words = words(raw);
        let n = words.len();
        if n == 0 {
            return String::new();
        }
        // Longest match first. A window starts at the first word (Rust,
        // Java, Python) or ends at the last one (Go module paths, PHP
        // namespaces under another root). A lone last word is too often just
        // a type name, so it does not count.
        for len in (1..=n.min(MAX_SUFFIX)).rev() {
            for start in [0, n - len] {
                if len == 1 && start != 0 {
                    continue;
                }
                let key = words[start..start + len].join("/").to_lowercase();
                if let Some(modules) = self.by_suffix.get(&key) {
                    let (module, shared) = nearest(modules, from);
                    // One word that only names a folder deep in another
                    // part of the tree is more likely an outside package.
                    if len > 1 || shared > 0 || self.exact.contains_key(&key) {
                        return module;
                    }
                }
            }
        }
        outside(raw)
    }
}

/// Path components as strings, without "." parts.
fn parts_of(p: &Path) -> Vec<String> {
    p.components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect()
}

/// The folder parts of a relative import: ./x and ../x (JavaScript, C),
/// .x and ..x (Python), crate::x, super::x and self::x (Rust). None for
/// other imports.
fn relative(raw: &str, from: &Path) -> Option<Vec<String>> {
    let mut parts = parts_of(from.parent().unwrap_or(Path::new("")));
    if let Some(rest) = rust_relative(raw, from, &mut parts) {
        parts.extend(
            rest.split("::")
                .filter(|s| !s.is_empty() && *s != "*")
                .map(String::from),
        );
        return Some(parts);
    }
    if raw == "." || raw == ".." || raw.starts_with("./") || raw.starts_with("../") {
        for seg in strip_ext(raw).split('/') {
            match seg {
                "." | "" => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s.to_string()),
            }
        }
        return Some(parts);
    }
    let rest = raw.trim_start_matches('.');
    let dots = raw.len() - rest.len();
    if dots == 0 || rest.contains('/') {
        return None;
    }
    for _ in 1..dots {
        parts.pop();
    }
    parts.extend(rest.split('.').filter(|s| !s.is_empty()).map(String::from));
    Some(parts)
}

/// For a Rust path starting with crate, super or self, moves PARTS (the
/// folder of the file) to the folder the path starts from and returns the
/// rest of the path.
fn rust_relative<'a>(raw: &'a str, from: &Path, parts: &mut Vec<String>) -> Option<&'a str> {
    // lib.rs, main.rs and mod.rs stand for their folder, other files for a
    // module of their own name inside it.
    let stem = from
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_folder = matches!(stem.as_str(), "mod" | "lib" | "main");
    if let Some(rest) = raw.strip_prefix("crate::") {
        if let Some(src) = parts.iter().rposition(|p| p == "src") {
            parts.truncate(src + 1);
        }
        return Some(rest);
    }
    if let Some(mut rest) = raw.strip_prefix("super::") {
        if is_folder {
            parts.pop();
        }
        while let Some(r) = rest.strip_prefix("super::") {
            parts.pop();
            rest = r;
        }
        return Some(rest);
    }
    let rest = raw.strip_prefix("self::")?;
    if !is_folder {
        parts.push(stem);
    }
    Some(rest)
}

const SOURCE_EXT: &[&str] = &[
    "h", "hh", "hpp", "hxx", "c", "cc", "cpp", "js", "jsx", "mjs", "cjs", "ts", "tsx", "py", "rb",
    "php", "go", "rs", "java", "cs",
];

/// RAW without a source file extension, when it names a file.
fn strip_ext(raw: &str) -> &str {
    match raw.rsplit_once('.') {
        Some((stem, ext))
            if SOURCE_EXT.contains(&ext)
                && !stem.is_empty()
                && !stem.ends_with(['/', '.'])
                && (raw.contains(['/', '\\']) || matches!(ext, "h" | "hh" | "hpp" | "hxx")) =>
        {
            stem
        }
        _ => raw,
    }
}

/// The words of an import path, without Rust's crate, super and self.
fn words(raw: &str) -> Vec<&str> {
    strip_ext(raw)
        .split([':', '.', '/', '\\'])
        .map(|w| w.trim_start_matches('@'))
        .filter(|w| !w.is_empty() && !matches!(*w, "crate" | "super" | "self"))
        .collect()
}

/// A short name for a package outside the tree, in its own notation.
fn outside(raw: &str) -> String {
    let raw = strip_ext(raw);
    let keep = |sep: &str, n: usize| raw.split(sep).take(n).collect::<Vec<_>>().join(sep);
    if raw.contains("::") {
        keep("::", 2)
    } else if raw.contains('/') {
        let first = raw.split('/').next().unwrap_or_default();
        keep(
            "/",
            if first.contains('.') {
                3
            } else if first.starts_with('@') {
                2
            } else {
                1
            },
        )
    } else if raw.contains('\\') {
        keep("\\", 2)
    } else {
        keep(".", 2)
    }
}

/// Of several modules, the one closest to the importing file, and how many
/// leading folders they share.
fn nearest(modules: &[String], from: &Path) -> (String, usize) {
    let from = parts_of(from);
    let shared = |m: &str| m.split('/').zip(&from).take_while(|(a, b)| a == b).count();
    modules
        .iter()
        .map(|m| (shared(m), m))
        .max_by_key(|(s, m)| (*s, std::cmp::Reverse(*m)))
        .map(|(s, m)| (m.clone(), s))
        .unwrap_or_default()
}

pub(super) fn deps(ctx: &Ctx) -> Result<String, String> {
    let files = module_files(ctx)?;
    let g = import_graph(ctx, &files);
    if ctx.format != Format::Text {
        return Ok(g.render(ctx.format, "module dependencies"));
    }
    let mut edges: Vec<(&str, &str, usize)> = g.edges().collect();
    edges.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| (a.0, a.1).cmp(&(b.0, b.1))));
    // Edges inside the tree first, then outside packages.
    let inner: HashSet<&str> = files.iter().map(|(m, _)| m.as_str()).collect();
    edges.sort_by_key(|e| !inner.contains(e.1));
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{} import edges, modules of this tree first (module -> import, count)",
        edges.len()
    );
    for (a, b, n) in edges {
        let _ = writeln!(out, "{a} -> {b}  {n}");
    }
    Ok(cap(out, ctx.budget_chars))
}

/// Size, languages and inner dependencies of each module, for a first look
/// at an unknown tree.
pub(super) fn map(ctx: &Ctx) -> Result<String, String> {
    let files = module_files(ctx)?;
    let defs = regex::RegexBuilder::new(
        r"^\s*(?:(?:pub(?:\([^)]*\))?|export|public|private|protected|static|async|default|abstract|final)\s+)*(?:fn|def|class|struct|enum|trait|interface|func|function|impl|type|module)\b",
    )
    .multi_line(true)
    .build()
    .map_err(|e| e.to_string())?;
    #[derive(Default)]
    struct Stats {
        files: usize,
        lines: usize,
        defs: usize,
        langs: BTreeSet<&'static str>,
    }
    let counted = super::par_each(&files, |(m, p)| match std::fs::read_to_string(p) {
        Ok(text) => vec![(
            m.as_str(),
            text.lines().count(),
            defs.find_iter(&text).count(),
            lang::for_path(p).map(|l| l.name),
        )],
        Err(_) => Vec::new(),
    });
    let mut stats: BTreeMap<String, Stats> = BTreeMap::new();
    for (m, lines, n_defs, lang) in counted {
        let s = stats.entry(m.to_string()).or_default();
        s.files += 1;
        s.lines += lines;
        s.defs += n_defs;
        s.langs.extend(lang);
    }
    let g = import_graph(ctx, &files);
    let mut out = String::new();
    let _ = writeln!(out, "{} modules, {} source files", stats.len(), files.len());
    let mut rows: Vec<(&String, &Stats)> = stats.iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1.lines));
    for (m, s) in rows {
        let uses: Vec<&str> = g
            .edges()
            .filter(|e| e.0 == m && stats.contains_key(e.1))
            .map(|e| e.1)
            .collect();
        let used_by = g
            .edges()
            .filter(|e| e.1 == m && stats.contains_key(e.0))
            .count();
        let langs: Vec<&str> = s.langs.iter().copied().collect();
        let _ = writeln!(
            out,
            "{m}  {} files, {} lines, {} defs, {}, used by {used_by}{}",
            s.files,
            s.lines,
            s.defs,
            langs.join("+"),
            if uses.is_empty() {
                String::new()
            } else {
                format!(", uses {}", uses.join(" "))
            }
        );
    }
    Ok(out)
}

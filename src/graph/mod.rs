//! Code structure on demand: definitions, callers, callees, outlines, call
//! graphs, impact and module dependencies. Nothing is precomputed. A search
//! (fast through the cache or the index) finds the files that mention a name,
//! and only those files are parsed with tree-sitter.

mod lang;
mod render;
mod tags;

use crate::search::{self, Query};
pub use render::Format;
use render::Graph;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use tags::FileTags;

/// What to show.
pub enum Command {
    Def(String),
    Callers(String),
    Callees(String),
    Outline(PathBuf),
    Impact(String),
    Graph(String),
    Deps,
    Map,
}

/// Settings shared by every command.
pub struct Ctx {
    /// The search the command is built on: paths, filters and caps.
    pub base: Query,
    pub depth: usize,
    pub format: Format,
    pub budget_chars: usize,
}

/// Most nodes a graph or impact walk visits.
const MAX_NODES: usize = 120;
/// Most files one level of a graph or impact walk parses. The cut is noted
/// in the output.
const MAX_LEVEL_FILES: usize = 2_000;

/// Keeps the first files of a level and remembers that it cut.
fn level_files(mut files: Vec<PathBuf>, cut: &mut bool) -> Vec<PathBuf> {
    if files.len() > MAX_LEVEL_FILES {
        *cut = true;
        files.truncate(MAX_LEVEL_FILES);
    }
    files
}

pub fn run(cmd: &Command, ctx: &Ctx) -> Result<String, String> {
    let text = match cmd {
        Command::Def(name) => defs(ctx, name)?,
        Command::Callers(name) => callers(ctx, name)?,
        Command::Callees(name) => callees(ctx, name)?,
        Command::Outline(file) => outline(file)?,
        Command::Impact(name) => return impact(ctx, name),
        Command::Graph(name) => return graph(ctx, name),
        Command::Deps => return deps(ctx),
        Command::Map => map(ctx)?,
    };
    Ok(cap(text, ctx.budget_chars))
}

/// Cuts text to the output budget at a line end and says how much was left out.
fn cap(text: String, budget: usize) -> String {
    if text.len() <= budget {
        return text;
    }
    let mut cut = budget.min(text.len());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let cut = text[..cut].rfind('\n').map_or(0, |i| i + 1);
    let rest = text[cut..].lines().count();
    format!(
        "{}+{rest} more lines (raise -b, or narrow the path)\n",
        &text[..cut]
    )
}

/// One parsed file.
struct Parsed {
    path: PathBuf,
    data: Vec<u8>,
    tags: FileTags,
}

impl Parsed {
    fn line_text(&self, line: usize) -> String {
        let text = self
            .data
            .split(|&b| b == b'\n')
            .nth(line.saturating_sub(1))
            .unwrap_or_default();
        let s = String::from_utf8_lossy(text);
        let s = s.trim();
        if s.chars().count() > 120 {
            format!("{}…", s.chars().take(120).collect::<String>())
        } else {
            s.to_string()
        }
    }

    fn at(&self, line: usize) -> String {
        format!("{}:{line}", self.path.display())
    }
}

/// Files below the search paths that contain any of the names as a whole word.
fn files_naming(ctx: &Ctx, names: &[&str]) -> Result<Vec<PathBuf>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = ctx.base.clone();
    let alts: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
    q.regex = format!(r"\b(?:{})\b", alts.join("|"));
    q.case_insensitive = false;
    q.exact = true;
    q.show.perl = false;
    q.show.multiline = false;
    let report = search::run(&q)?;
    Ok(report
        .files
        .into_iter()
        .map(|f| PathBuf::from(f.path))
        .collect())
}

/// Parses files in parallel and keeps only what keep returns for each, so
/// file contents are dropped as soon as a file is done.
fn parse_each<T: Send>(paths: Vec<PathBuf>, keep: impl Fn(Parsed) -> Vec<T> + Sync) -> Vec<T> {
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| lang::for_path(p).is_some())
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(paths.len().max(1));
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some(p) =
                        paths.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let Ok(data) = std::fs::read(p) else { continue };
                        if data.len() as u64 > crate::noise::MAX_BYTES {
                            continue;
                        }
                        if let Some(tags) = tags::of(p, &data) {
                            mine.extend(keep(Parsed {
                                path: p.clone(),
                                data,
                                tags,
                            }));
                        }
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    })
}

/// Parses files in parallel. Files in other languages are left out.
fn parse(paths: Vec<PathBuf>) -> Vec<Parsed> {
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| lang::for_path(p).is_some())
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(paths.len().max(1));
    let mut out: Vec<Parsed> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some(p) =
                        paths.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let Ok(data) = std::fs::read(p) else { continue };
                        if data.len() as u64 > crate::noise::MAX_BYTES {
                            continue;
                        }
                        if let Some(tags) = tags::of(p, &data) {
                            mine.push(Parsed {
                                path: p.clone(),
                                data,
                                tags,
                            });
                        }
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn parse_naming(ctx: &Ctx, names: &[&str]) -> Result<Vec<Parsed>, String> {
    Ok(parse(files_naming(ctx, names)?))
}

/// Definitions first ranked by how close they are to a real definition:
/// functions and types before constants and fields.
fn defs(ctx: &Ctx, name: &str) -> Result<String, String> {
    let files = parse_naming(ctx, &[name])?;
    let mut out = String::new();
    let mut n = 0;
    for f in &files {
        for d in f.tags.defs().filter(|d| d.name == name) {
            n += 1;
            let _ = writeln!(
                out,
                "{}  {} {}\n    {}",
                f.at(d.line),
                f.tags.lang,
                d.kind,
                f.line_text(d.line)
            );
        }
    }
    if n == 0 {
        let _ = writeln!(
            out,
            "no definition of {name} in {} files that mention it",
            files.len()
        );
    }
    Ok(out)
}

/// Calls of a name, grouped by the definition they sit in.
fn callers(ctx: &Ctx, name: &str) -> Result<String, String> {
    let paths = files_naming(ctx, &[name])?;
    let n_files = paths.len();
    let mut sites = parse_each(paths, |f| {
        f.tags
            .calls()
            .filter(|c| c.name == name)
            .map(|c| {
                let caller = f
                    .tags
                    .enclosing(c.span.start)
                    .map_or("(top level)".to_string(), |d| d.name.clone());
                (f.path.clone(), c.line, caller, f.at(c.line))
            })
            .collect()
    });
    sites.sort();
    let mut by_caller: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (_, _, caller, at) in sites {
        by_caller.entry(caller).or_default().push(at);
    }
    let mut out = String::new();
    if by_caller.is_empty() {
        let _ = writeln!(
            out,
            "no calls of {name} in {} files that mention it",
            n_files
        );
    }
    let total: usize = by_caller.values().map(Vec::len).sum();
    if total > 0 {
        let _ = writeln!(
            out,
            "{total} calls of {name} from {} callers",
            by_caller.len()
        );
    }
    for (caller, sites) in &by_caller {
        let shown: Vec<&str> = sites.iter().take(4).map(String::as_str).collect();
        let more = if sites.len() > 4 {
            format!(" +{}", sites.len() - 4)
        } else {
            String::new()
        };
        let _ = writeln!(out, "{caller}  {}{more}", shown.join(" "));
    }
    Ok(out)
}

/// The names a definition calls, in its own body, and where each is defined.
fn callee_names(files: &[Parsed], name: &str) -> BTreeMap<String, usize> {
    let mut called: BTreeMap<String, usize> = BTreeMap::new();
    for f in files {
        for d in f.tags.defs().filter(|d| d.name == name) {
            for c in f
                .tags
                .calls()
                .filter(|c| d.span.start <= c.span.start && c.span.end <= d.span.end)
            {
                // Calls inside a nested definition belong to that one.
                if f.tags
                    .enclosing(c.span.start)
                    .is_some_and(|e| e.name == name)
                    && c.name != name
                {
                    *called.entry(c.name.clone()).or_default() += 1;
                }
            }
        }
    }
    called
}

/// Files with a line that looks like a definition of one of the names: after
/// a definition keyword, or followed by a parameter list that opens a body.
/// Narrower than every file that mentions a name, so far fewer are parsed.
fn files_defining(ctx: &Ctx, names: &[&str]) -> Result<Vec<PathBuf>, String> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let alts: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
    let alts = alts.join("|");
    let mut q = ctx.base.clone();
    q.regex = format!(
        r"\b(?:fn|def|func|function|class|struct|enum|trait|interface|type|module|macro_rules!)\s+(?:{alts})\b|\b(?:{alts})\s*(?:<[^;{{}}]*>)?\s*\([^;{{}}]*\)[^;{{}}]*\{{?\s*$"
    );
    q.case_insensitive = false;
    q.exact = true;
    q.show.perl = false;
    q.show.multiline = false;
    let report = search::run(&q)?;
    Ok(report
        .files
        .into_iter()
        .map(|f| PathBuf::from(f.path))
        .collect())
}

/// Most files parsed to place callees. The nearest to the caller go first,
/// since a callee is usually defined in the same package.
const MAX_DEF_FILES: usize = 300;

fn shared_prefix(a: &Path, b: &Path) -> usize {
    a.components()
        .zip(b.components())
        .take_while(|(x, y)| x == y)
        .count()
}

fn def_sites(
    ctx: &Ctx,
    names: &[&str],
    near: Option<&Path>,
) -> Result<BTreeMap<String, String>, String> {
    let mut files = files_defining(ctx, names)?;
    if let Some(near) = near {
        files.sort_by_key(|f| std::cmp::Reverse(shared_prefix(f, near)));
    }
    files.truncate(MAX_DEF_FILES);
    crate::cache::trace(|| format!("{} names, {} files define them", names.len(), files.len()));
    let mut found = parse_each(files, |f| {
        f.tags
            .defs()
            .filter(|d| names.contains(&d.name.as_str()))
            .map(|d| {
                (
                    f.path.clone(),
                    d.name.clone(),
                    format!("{} {}", f.at(d.line), d.kind),
                )
            })
            .collect()
    });
    crate::cache::trace(|| "parsed".into());
    // The same answer whatever order the threads finished in.
    found.sort();
    let mut at = BTreeMap::new();
    for (_, name, site) in found {
        at.entry(name).or_insert(site);
    }
    Ok(at)
}

fn callees(ctx: &Ctx, name: &str) -> Result<String, String> {
    let files = parse_naming(ctx, &[name])?;
    let called = callee_names(&files, name);
    let mut out = String::new();
    if called.is_empty() {
        let _ = writeln!(out, "no calls inside a definition of {name}");
        return Ok(out);
    }
    let names: Vec<&str> = called.keys().map(String::as_str).take(MAX_NODES).collect();
    let near = files
        .iter()
        .find(|f| f.tags.defs().any(|d| d.name == name))
        .map(|f| f.path.as_path());
    let at = def_sites(ctx, &names, near)?;
    let _ = writeln!(out, "{name} calls {} names", called.len());
    for (callee, n) in &called {
        let times = if *n > 1 {
            format!(" x{n}")
        } else {
            String::new()
        };
        let place = at.get(callee).map_or(
            "not found nearby (library, builtin or far away)",
            String::as_str,
        );
        let _ = writeln!(out, "{callee}{times}  {place}");
    }
    Ok(out)
}

fn outline(file: &Path) -> Result<String, String> {
    let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let tags = tags::of(file, &data).ok_or_else(|| {
        format!(
            "{}: not a supported language ({})",
            file.display(),
            lang::names().join(", ")
        )
    })?;
    let defs: Vec<&tags::Tag> = tags.defs().collect();
    let mut out = String::new();
    for d in &defs {
        let depth = defs
            .iter()
            .filter(|o| {
                o.span.start <= d.span.start && d.span.end <= o.span.end && o.span != d.span
            })
            .count();
        let _ = writeln!(
            out,
            "{:>5}  {}{} {}",
            d.line,
            "  ".repeat(depth),
            d.kind,
            d.name
        );
    }
    if defs.is_empty() {
        out.push_str("no definitions\n");
    }
    Ok(out)
}

/// Callers of a name, then their callers, up to the depth.
fn walk_callers(
    ctx: &Ctx,
    name: &str,
    g: &mut Graph,
    cut: &mut bool,
) -> Result<Vec<Vec<String>>, String> {
    let mut seen: BTreeSet<String> = BTreeSet::from([name.to_string()]);
    let mut frontier = vec![name.to_string()];
    let mut levels = Vec::new();
    for _ in 0..ctx.depth {
        let names: Vec<&str> = frontier.iter().map(String::as_str).collect();
        let mut next = Vec::new();
        let mut found = parse_each(level_files(files_naming(ctx, &names)?, cut), |f| {
            f.tags
                .calls()
                .filter(|c| names.contains(&c.name.as_str()))
                .filter_map(|c| {
                    let caller = f.tags.enclosing(c.span.start)?;
                    Some((
                        f.path.clone(),
                        caller.name.clone(),
                        f.at(caller.line),
                        c.name.clone(),
                    ))
                })
                .collect()
        });
        found.sort();
        for (_, caller, at, callee) in found {
            g.node(&caller, &at);
            g.edge(&caller, &callee);
            if seen.len() < MAX_NODES && seen.insert(caller.clone()) {
                next.push(caller);
            }
        }
        if next.is_empty() {
            break;
        }
        levels.push(next.clone());
        frontier = next;
    }
    Ok(levels)
}

/// Names a name calls, then what those call, up to the depth.
fn walk_callees(ctx: &Ctx, name: &str, g: &mut Graph, cut: &mut bool) -> Result<(), String> {
    let mut seen: BTreeSet<String> = BTreeSet::from([name.to_string()]);
    let mut frontier = vec![name.to_string()];
    for _ in 0..ctx.depth {
        let names: Vec<&str> = frontier.iter().map(String::as_str).collect();
        let mut found = parse_each(level_files(files_defining(ctx, &names)?, cut), |f| {
            f.tags
                .defs()
                .filter(|d| names.contains(&d.name.as_str()))
                .map(|d| {
                    let called: Vec<String> = f
                        .tags
                        .calls()
                        .filter(|c| {
                            d.span.start <= c.span.start
                                && c.span.end <= d.span.end
                                && c.name != d.name
                        })
                        .filter(|c| {
                            f.tags
                                .enclosing(c.span.start)
                                .is_some_and(|e| e.name == d.name)
                        })
                        .map(|c| c.name.clone())
                        .collect();
                    (f.path.clone(), d.name.clone(), f.at(d.line), called)
                })
                .collect()
        });
        found.sort();
        let mut next = Vec::new();
        for (_, from, at, called) in found {
            g.node(&from, &at);
            for callee in called {
                g.edge(&from, &callee);
                if seen.len() < MAX_NODES && seen.insert(callee.clone()) {
                    next.push(callee);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    Ok(())
}

fn impact(ctx: &Ctx, name: &str) -> Result<String, String> {
    let mut g = Graph::default();
    let mut cut = false;
    let levels = walk_callers(ctx, name, &mut g, &mut cut)?;
    if ctx.format != Format::Text {
        return Ok(render::render(&g, ctx.format, &format!("impact of {name}")));
    }
    let mut out = String::new();
    if cut {
        let _ = writeln!(out, "partial: a level named more than {MAX_LEVEL_FILES} files, narrow the path for all of them");
    }
    if levels.is_empty() {
        let _ = writeln!(out, "nothing calls {name}");
    }
    for (i, level) in levels.iter().enumerate() {
        let shown: Vec<String> = level
            .iter()
            .map(|n| match g.nodes.get(n) {
                Some(at) if !at.is_empty() => format!("{n} ({at})"),
                _ => n.clone(),
            })
            .collect();
        let _ = writeln!(
            out,
            "depth {}: {} callers\n  {}",
            i + 1,
            level.len(),
            shown.join("\n  ")
        );
    }
    Ok(cap(out, ctx.budget_chars))
}

fn graph(ctx: &Ctx, name: &str) -> Result<String, String> {
    let mut g = Graph::default();
    let mut cut = false;
    walk_callers(ctx, name, &mut g, &mut cut)?;
    walk_callees(ctx, name, &mut g, &mut cut)?;
    // Calls to names with no definition in the tree (library methods,
    // builtins) would drown the graph, so they are left out.
    let defined = |n: &str| n == name || g.nodes.get(n).is_some_and(|at| !at.is_empty());
    let keep: Vec<(String, String, usize)> =
        g.edges.iter().filter(|e| defined(&e.1)).cloned().collect();
    g.edges = keep;
    let linked: BTreeSet<String> = g
        .edges
        .iter()
        .flat_map(|e| [e.0.clone(), e.1.clone()])
        .chain([name.to_string()])
        .collect();
    g.nodes.retain(|n, _| linked.contains(n));
    let mut out = render::render(&g, ctx.format, &format!("calls around {name}"));
    if cut && ctx.format == Format::Text {
        out.insert_str(0, &format!("partial: a level named more than {MAX_LEVEL_FILES} files, narrow the path for all of them\n"));
    }
    Ok(if ctx.format == Format::Text {
        cap(out, ctx.budget_chars)
    } else {
        out
    })
}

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
    let modules: BTreeSet<&str> = files.iter().map(|(m, _)| m.as_str()).collect();
    let mut g = Graph::default();
    for (module, path) in files {
        let Some(lang) = lang::for_path(path) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        g.node(module, "");
        for cap in lang.imports.captures_iter(&text) {
            let Some(raw) = cap.iter().skip(1).flatten().next().map(|m| m.as_str()) else {
                continue;
            };
            let target = resolve(raw, path, &modules, ctx.depth);
            if !target.is_empty() && target != *module {
                g.edge(module, &target);
            }
        }
    }
    g
}

/// The module an import points at. Relative paths are resolved against the
/// importing file. Others are matched by their leading words to a module of
/// the tree, or kept as written up to the second separator.
fn resolve(raw: &str, from: &Path, modules: &BTreeSet<&str>, depth: usize) -> String {
    if raw.starts_with('.') && (raw.contains('/') || raw.starts_with("./") || raw == ".") {
        let base = from.parent().unwrap_or(Path::new(""));
        let mut parts: Vec<String> = base
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        for seg in raw.split('/') {
            match seg {
                "." | "" => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s.to_string()),
            }
        }
        parts.pop(); // the file itself
        let m = parts
            .into_iter()
            .take(depth.max(1))
            .collect::<Vec<_>>()
            .join("/");
        return if m.is_empty() { ".".into() } else { m };
    }
    let words: Vec<&str> = raw
        .split([':', '.', '/', '\\'])
        .filter(|w| !w.is_empty() && *w != "crate" && *w != "super" && *w != "self")
        .collect();
    for m in modules {
        let last = m.rsplit('/').next().unwrap_or(m);
        if words.first().is_some_and(|w| *w == last) {
            return (*m).to_string();
        }
    }
    words.iter().take(2).copied().collect::<Vec<_>>().join("::")
}

fn deps(ctx: &Ctx) -> Result<String, String> {
    let files = module_files(ctx)?;
    let g = import_graph(ctx, &files);
    if ctx.format != Format::Text {
        return Ok(render::render(&g, ctx.format, "module dependencies"));
    }
    let mut edges = g.edges.clone();
    edges.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| (&a.0, &a.1).cmp(&(&b.0, &b.1))));
    // Edges inside the tree first, then outside packages.
    let inner = |m: &str| files.iter().any(|(f, _)| f == m);
    edges.sort_by_key(|e| !inner(&e.1));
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
fn map(ctx: &Ctx) -> Result<String, String> {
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
    let mut stats: BTreeMap<String, Stats> = BTreeMap::new();
    for (m, p) in &files {
        let Ok(text) = std::fs::read_to_string(p) else {
            continue;
        };
        let s = stats.entry(m.clone()).or_default();
        s.files += 1;
        s.lines += text.lines().count();
        s.defs += defs.find_iter(&text).count();
        if let Some(l) = lang::for_path(p) {
            s.langs.insert(l.name);
        }
    }
    let g = import_graph(ctx, &files);
    let mut out = String::new();
    let _ = writeln!(out, "{} modules, {} source files", stats.len(), files.len());
    let mut rows: Vec<(&String, &Stats)> = stats.iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1.lines));
    for (m, s) in rows {
        let uses: Vec<&str> = g
            .edges
            .iter()
            .filter(|e| &e.0 == m && stats.contains_key(&e.1))
            .map(|e| e.1.as_str())
            .collect();
        let used_by = g
            .edges
            .iter()
            .filter(|e| &e.1 == m && stats.contains_key(&e.0))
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

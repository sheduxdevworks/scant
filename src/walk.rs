use crate::noise;
use ignore::{overrides::OverrideBuilder, types::TypesBuilder, WalkBuilder, WalkParallel};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct WalkSpec {
    pub roots: Vec<PathBuf>,
    pub globs: Vec<String>,
    pub types: Vec<String>,
    pub hidden: bool,
    pub use_ignore: bool,
    pub skip_noise: bool,
}

impl WalkSpec {
    /// Rules the index is built with. Searches use the index only when they match these.
    pub fn standard(root: PathBuf) -> WalkSpec {
        WalkSpec {
            roots: vec![root],
            globs: Vec::new(),
            types: Vec::new(),
            hidden: false,
            use_ignore: true,
            skip_noise: true,
        }
    }

    pub fn matches_index_rules(&self) -> bool {
        self.use_ignore && self.skip_noise && !self.hidden
    }
}

/// Glob and type filters applied to a plain list of paths (no directory walk).
pub struct PathFilter {
    overrides: Option<ignore::overrides::Override>,
    types: Option<ignore::types::Types>,
}

impl PathFilter {
    pub fn new(spec: &WalkSpec) -> Result<PathFilter, String> {
        let overrides = if spec.globs.is_empty() {
            None
        } else {
            let mut ob = OverrideBuilder::new(".");
            for g in &spec.globs {
                ob.add(g).map_err(|e| e.to_string())?;
            }
            Some(ob.build().map_err(|e| e.to_string())?)
        };
        let types = if spec.types.is_empty() {
            None
        } else {
            let mut tb = TypesBuilder::new();
            tb.add_defaults();
            spec.types.iter().for_each(|t| {
                tb.select(t);
            });
            Some(tb.build().map_err(|e| e.to_string())?)
        };
        Ok(PathFilter { overrides, types })
    }

    /// No globs and no types, so every path is allowed.
    pub fn is_empty(&self) -> bool {
        self.overrides.is_none() && self.types.is_none()
    }

    pub fn allows(&self, path: &std::path::Path) -> bool {
        self.overrides
            .as_ref()
            .is_none_or(|o| !o.matched(path, false).is_ignore())
            && self
                .types
                .as_ref()
                .is_none_or(|t| !t.matched(path, false).is_ignore())
    }
}

/// Walker with the hidden, ignore and skip list rules of a spec, starting at one path.
fn builder(start: &Path, spec: &WalkSpec) -> WalkBuilder {
    let mut wb = WalkBuilder::new(start);
    wb.hidden(!spec.hidden)
        .git_ignore(spec.use_ignore)
        .git_global(spec.use_ignore)
        .git_exclude(spec.use_ignore);
    if spec.skip_noise {
        wb.filter_entry(|e| {
            let is_dir = e.file_type().is_some_and(|t| t.is_dir());
            !(is_dir
                && e.depth() > 0
                && noise::is_skip_dir(e.file_name().to_string_lossy().as_ref()))
        });
    }
    wb
}

/// Walker with the standard rules, the ones the index and the cache are built with.
pub fn standard(start: &Path, max_depth: Option<usize>) -> WalkBuilder {
    let mut wb = builder(start, &WalkSpec::standard(start.to_path_buf()));
    wb.max_depth(max_depth);
    wb
}

pub fn parallel(spec: &WalkSpec) -> Result<WalkParallel, String> {
    let mut wb = builder(&spec.roots[0], spec);
    for p in &spec.roots[1..] {
        wb.add(p);
    }
    if !spec.globs.is_empty() {
        let mut ob = OverrideBuilder::new(".");
        for g in &spec.globs {
            ob.add(g).map_err(|e| e.to_string())?;
        }
        wb.overrides(ob.build().map_err(|e| e.to_string())?);
    }
    if !spec.types.is_empty() {
        let mut tb = TypesBuilder::new();
        tb.add_defaults();
        for t in &spec.types {
            tb.select(t);
        }
        wb.types(tb.build().map_err(|e| e.to_string())?);
    }
    Ok(wb.build_parallel())
}

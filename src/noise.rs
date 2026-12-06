use std::path::Path;

pub const MAX_BYTES: u64 = 1 << 20;
const BINARY_PROBE: usize = 8192;
const MINIFIED_AVG_LINE: usize = 400;
const SKIP_DIRS: [&str; 8] = [
    "node_modules",
    "target",
    "dist",
    "build",
    ".git",
    ".next",
    "__pycache__",
    ".venv",
];
const SKIP_SUFFIXES: [&str; 8] = [
    ".lock",
    ".min.js",
    ".min.css",
    ".map",
    "package-lock.json",
    "pnpm-lock.yaml",
    "go.sum",
    ".bun.lockb",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Binary = 1,
    Minified = 2,
    Large = 3,
    Generated = 4,
}

pub fn is_skip_dir(name: &str) -> bool {
    SKIP_DIRS.contains(&name)
}

pub fn is_generated(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    SKIP_SUFFIXES.iter().any(|s| name.ends_with(s))
}

/// Content based noise check: binary first, then minified (long average line).
pub fn classify(data: &[u8]) -> Option<Reason> {
    if memchr::memchr(0, &data[..data.len().min(BINARY_PROBE)]).is_some() {
        return Some(Reason::Binary);
    }
    if data.len() / (memchr::memchr_iter(b'\n', data).count() + 1) > MINIFIED_AVG_LINE {
        return Some(Reason::Minified);
    }
    None
}

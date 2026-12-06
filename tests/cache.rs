//! End to end checks of the automatic search cache. Each test gets its own
//! tree and its own cache folder, and builds the cache in the foreground.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

struct Tree {
    dir: PathBuf,
    cache: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let base = std::env::temp_dir().join(format!("scant-cache-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("tree");
        let cache = base.join("cache");
        fs::create_dir_all(dir.join("src")).unwrap();
        for i in 0..40 {
            fs::write(
                dir.join("src").join(format!("f{i}.rs")),
                format!("fn item_{i}() {{ let v = {i}; }}\n"),
            )
            .unwrap();
        }
        let tree = Tree { dir, cache };
        tree.age();
        tree
    }

    /// Moves every file mtime an hour back, so records count as settled.
    /// Folders keep fresh mtimes, which only makes the cache relist them.
    fn age(&self) {
        let old = SystemTime::now() - Duration::from_secs(3600);
        for p in walk(&self.dir).into_iter().filter(|p| p.is_file()) {
            let f = fs::File::options().write(true).open(&p).unwrap();
            f.set_modified(old).unwrap();
        }
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn scant(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_scant"))
            .args(args)
            .current_dir(&self.dir)
            .env("SCANT_CACHE_DIR", &self.cache)
            .env("SCANT_CACHE_MIN_FILES", "10")
            .env("SCANT_CACHE_TRACE", "1")
            .env("SCANT_NO_UPDATE_CHECK", "1")
            .env_remove("SCANT_NO_CACHE")
            .output()
            .unwrap()
    }

    fn build(&self) {
        let root = self.dir.to_string_lossy().into_owned();
        let out = self.scant(&[&format!("--refresh-cache={root}")]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Runs a search and checks that the warm cache path answered it.
    fn search_warm(&self, pattern: &str) -> String {
        let out = self.scant(&["-l", pattern]);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("warm"), "cache not used: {err}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.dir.parent().unwrap());
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![dir.to_path_buf()];
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

#[test]
fn unchanged_files_are_found() {
    let t = Tree::new("same");
    t.build();
    assert!(t.search_warm("item_7").contains("f7.rs"));
}

/// Random files and random queries: the cache must never drop a match.
/// Words come from a small alphabet so trigrams collide in the filters, and
/// queries mix literals, case, word bounds, classes and alternations.
#[test]
fn random_queries_match_a_plain_scan() {
    let t = Tree::new("random");
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    // k, s and their Unicode case folds (Kelvin sign, long s) on purpose.
    let letters: Vec<char> = "abcdekKsSx_\u{212A}\u{17F}".chars().collect();
    let word = |next: &mut dyn FnMut(u64) -> u64| -> String {
        let len = 3 + next(5);
        (0..len)
            .map(|_| letters[next(letters.len() as u64) as usize])
            .collect()
    };
    for i in 0..120 {
        let lines: Vec<String> = (0..1 + next(8))
            .map(|_| {
                (0..1 + next(6))
                    .map(|_| word(&mut next))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        t.write(&format!("r{}/f{i}.txt", i % 7), &(lines.join("\n") + "\n"));
    }
    t.age();
    t.build();
    let queries: Vec<(String, &[&str])> = (0..150)
        .map(|q| {
            let w = word(&mut next);
            let flags: &[&str] = match q % 6 {
                1 | 5 => &["-i"],
                2 => &["-w"],
                _ => &[],
            };
            let pattern = match q % 6 {
                3 => format!("{}|{}", w, word(&mut next)),
                4 => format!("{}[a-e]", w.chars().take(2).collect::<String>()),
                5 => w.to_uppercase(),
                _ => w,
            };
            (pattern, flags)
        })
        .collect();
    // Files matching each query, and whether the cache answered it.
    let run = |pattern: &str, flags: &[&str], extra: &[&str]| {
        // --all would skip the cache, a high -n keeps every file.
        let mut args = vec!["-l", "-n", "100000"];
        args.extend_from_slice(flags);
        args.extend_from_slice(extra);
        args.push("--");
        args.push(pattern);
        let out = t.scant(&args);
        let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(String::from)
            .collect();
        files.sort();
        let err = String::from_utf8_lossy(&out.stderr);
        // Which fast path answered: the warm cache or the index.
        (files, err.contains("warm") || err.contains("index: "))
    };
    let mut checked = 0;
    let mut warm = 0;
    for (pattern, flags) in &queries {
        let (cached, was_warm) = run(pattern, flags, &[]);
        let (plain, _) = run(pattern, flags, &["--no-cache"]);
        warm += usize::from(was_warm);
        assert_eq!(cached, plain, "cache, query {pattern:?} {flags:?}");
        checked += usize::from(!plain.is_empty());
    }
    assert!(checked > 30, "too few queries matched anything: {checked}");
    // Broad queries go to the walk on purpose, the rest must use the cache.
    assert!(warm > 60, "the cache answered only {warm} of 150 queries");
    // The same queries through the trigram index.
    assert!(t.scant(&["--build-index=."]).status.success());
    let mut used = 0;
    for (pattern, flags) in &queries {
        let (indexed, by_index) = run(pattern, flags, &[]);
        let (plain, _) = run(pattern, flags, &["--no-index", "--no-cache"]);
        used += usize::from(by_index);
        assert_eq!(indexed, plain, "index, query {pattern:?} {flags:?}");
    }
    assert!(used > 60, "the index narrowed only {used} of 150 queries");
}

#[cfg(unix)]
#[test]
fn cache_folders_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tree::new("private");
    t.build();
    let dirs: Vec<_> = fs::read_dir(&t.cache)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    assert!(!dirs.is_empty());
    for d in dirs {
        let mode = fs::metadata(&d).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", d.display());
    }
}

#[test]
fn file_edited_after_the_cache_is_still_found() {
    let t = Tree::new("edit");
    t.build();
    t.write("src/f3.rs", "fn edited() { let needle_edit_42 = 1; }\n");
    assert!(t.search_warm("needle_edit_42").contains("f3.rs"));
}

#[test]
fn deleted_file_is_not_reported() {
    let t = Tree::new("delete");
    t.write("src/gone.rs", "const NEEDLE_GONE: u8 = 1;\n");
    t.age();
    t.build();
    assert!(t.search_warm("NEEDLE_GONE").contains("gone.rs"));
    fs::remove_file(t.dir.join("src/gone.rs")).unwrap();
    assert!(!t.search_warm("NEEDLE_GONE").contains("gone.rs"));
}

#[test]
fn new_files_and_folders_are_found() {
    let t = Tree::new("new");
    t.build();
    t.write("src/fresh.rs", "const NEEDLE_NEW: u8 = 1;\n");
    t.write("src/deep/er/x.rs", "const NEEDLE_NEW: u8 = 2;\n");
    let found = t.search_warm("NEEDLE_NEW");
    assert!(
        found.contains("fresh.rs") && found.contains("x.rs"),
        "{found}"
    );
}

#[test]
fn new_ignore_rule_is_respected() {
    let t = Tree::new("rules");
    t.build();
    t.write(".ignore", "src/f1*.rs\n");
    let out = t.scant(&["-l", "item_1"]);
    let found = String::from_utf8_lossy(&out.stdout);
    assert!(!found.contains("f1"), "ignored files reported: {found}");
}

#[test]
fn no_cache_flag_and_env_skip_the_cache() {
    let t = Tree::new("off");
    t.build();
    let out = t.scant(&["--no-cache", "-l", "item_7"]);
    assert!(!String::from_utf8_lossy(&out.stderr).contains("warm"));
    let out = Command::new(env!("CARGO_BIN_EXE_scant"))
        .args(["-l", "item_7"])
        .current_dir(&t.dir)
        .env("SCANT_CACHE_DIR", &t.cache)
        .env("SCANT_CACHE_TRACE", "1")
        .env("SCANT_NO_CACHE", "1")
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&out.stderr).contains("warm"));
    assert!(String::from_utf8_lossy(&out.stdout).contains("f7.rs"));
}

#[cfg(unix)]
#[test]
fn cache_built_through_a_symlink_is_used_from_the_real_path() {
    let t = Tree::new("link");
    let link = t.dir.parent().unwrap().join("link");
    std::os::unix::fs::symlink(&t.dir, &link).unwrap();
    let out = t.scant(&[&format!("--refresh-cache={}", link.display())]);
    assert!(out.status.success());
    assert!(t.search_warm("item_7").contains("f7.rs"));
}

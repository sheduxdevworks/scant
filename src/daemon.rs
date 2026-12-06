//! Background process that keeps the index in memory and answers candidate
//! queries over a unix socket. A file watcher marks changed files dirty, and
//! dirty files are always handed to the client for a direct scan, so answers
//! stay correct without rebuilding on every edit.

use crate::index::{self, Index};
use crate::noise;
use crate::plan;
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const IDLE_EXIT: Duration = Duration::from_secs(30 * 60);
const REBUILD_AFTER_DIRTY: usize = 2000;
const MAX_NEW_DIR_FILES: usize = 20_000;
const IO_TIMEOUT: Duration = Duration::from_secs(2);

struct State {
    index: Index,
    dirty: HashSet<String>,
    /// Events seen while a rebuild runs. They stay dirty after the swap.
    pending: Option<HashSet<String>>,
    invalid: bool,
    last_used: Instant,
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the daemon says about a query.
pub struct Candidates {
    pub root: PathBuf,
    pub rels: Vec<String>,
}

/// Ask a running daemon for candidate files. None means: search the normal way.
pub fn candidates(roots: &[PathBuf], regex: &str, case_insensitive: bool) -> Option<Candidates> {
    if regex.contains('\n') {
        return None;
    }
    let first = std::path::absolute(roots.first()?).ok()?;
    let root = first.ancestors().find(|d| index::socket_path(d).exists())?.to_path_buf();
    let all_inside = roots.iter().all(|r| std::path::absolute(r).is_ok_and(|a| a.starts_with(&root)));
    if !all_inside {
        return None;
    }
    let mut stream = connect(&root)?;
    writeln!(stream, "Q\t{}\t{}", u8::from(case_insensitive), regex).ok()?;
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    reader.read_line(&mut head).ok()?;
    let count: usize = head.trim().strip_prefix("L ")?.parse().ok()?;
    let rels: Vec<String> = reader.lines().take(count).collect::<Result<_, _>>().ok()?;
    (rels.len() == count).then_some(Candidates { root, rels })
}

fn connect(root: &Path) -> Option<UnixStream> {
    let stream = UnixStream::connect(index::socket_path(root)).ok()?;
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    Some(stream)
}

/// Start the daemon for root (building the index first if needed).
pub fn start(root: &Path) -> Result<String, String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    if connect(&root).is_some() {
        return Ok("daemon already running".into());
    }
    if Index::load_root(&root).is_none() {
        index::build(&root)?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(exe)
        .arg(format!("--serve={}", root.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if connect(&root).is_some() {
            return Ok(format!("daemon started for {}", root.display()));
        }
    }
    Err("daemon did not come up (index missing or inotify limit?)".into())
}

pub fn stop(root: &Path) -> Result<String, String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let mut stream = connect(&root).ok_or("no daemon running")?;
    writeln!(stream, "STOP").map_err(|e| e.to_string())?;
    Ok("daemon stopped".into())
}

/// Run the daemon in this process. Blocks until idle exit or STOP.
pub fn serve(root: &Path) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let index = Index::load_root(&root).ok_or("no index, run --build-index first")?;
    let sock = index::socket_path(&root);
    let _ = fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).map_err(|e| e.to_string())?;
    // Edits made while no daemon ran are not in any event stream, so seed them now.
    let dirty: HashSet<String> = index.stale_paths().into_iter().collect();
    let state: Shared = Arc::new(Mutex::new(State {
        index,
        dirty,
        pending: None,
        invalid: false,
        last_used: Instant::now(),
    }));
    let _watcher = watch(&root, &state)?;
    let upkeep_state = Arc::clone(&state);
    let upkeep_root = root.clone();
    std::thread::spawn(move || upkeep(&upkeep_state, &upkeep_root));
    for conn in listener.incoming().flatten() {
        let state = Arc::clone(&state);
        let root = root.clone();
        std::thread::spawn(move || handle(conn, &state, &root));
    }
    Ok(())
}

fn handle(stream: UnixStream, state: &Shared, root: &Path) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let mut line = String::new();
    let Ok(half) = stream.try_clone() else { return };
    if BufReader::new(half.take(1 << 16)).read_line(&mut line).is_err() {
        return;
    }
    let mut stream = stream;
    if line.trim() == "STOP" {
        let _ = fs::remove_file(index::socket_path(root));
        std::process::exit(0);
    }
    let mut parts = line.trim_end_matches('\n').splitn(3, '\t');
    let (Some("Q"), Some(ci), Some(regex)) = (parts.next(), parts.next(), parts.next()) else { return };
    let reply = answer(state, regex, ci == "1");
    let _ = stream.write_all(reply.as_bytes());
}

fn answer(state: &Shared, regex: &str, ci: bool) -> String {
    let plan = plan::plan(regex, ci);
    let mut st = lock(state);
    st.last_used = Instant::now();
    if st.invalid {
        return "*\n".into();
    }
    let Some(base) = st.index.candidate_rels(&plan) else { return "*\n".into() };
    let mut rels: Vec<&str> = base.into_iter().filter(|r| !st.dirty.contains(*r)).collect();
    rels.extend(st.dirty.iter().map(String::as_str));
    let mut out = format!("L {}\n", rels.len());
    rels.iter().for_each(|r| {
        out.push_str(r);
        out.push('\n');
    });
    out
}

fn watch(root: &Path, state: &Shared) -> Result<notify::RecommendedWatcher, String> {
    let (st, base) = (Arc::clone(state), root.to_path_buf());
    // CORE leaves out access events: reading files during searches would
    // otherwise flood the kernel queue and force constant rebuilds.
    let config = notify::Config::default().with_event_kinds(notify::EventKindMask::CORE);
    let mut watcher = notify::RecommendedWatcher::new(
        move |res: notify::Result<notify::Event>| on_event(&st, &base, res),
        config,
    )
    .map_err(|e| e.to_string())?;
    watcher.watch(root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    Ok(watcher)
}

fn on_event(state: &Shared, root: &Path, res: notify::Result<notify::Event>) {
    let mut st = lock(state);
    let Ok(event) = res else {
        st.invalid = true;
        return;
    };
    if event.need_rescan() {
        st.invalid = true;
    } else if !matches!(event.kind, EventKind::Access(_)) {
        event.paths.iter().for_each(|p| mark(&mut st, root, p));
    }
}

fn note(st: &mut State, rel: String) {
    if let Some(pending) = st.pending.as_mut() {
        pending.insert(rel.clone());
    }
    st.dirty.insert(rel);
}

fn mark(st: &mut State, root: &Path, path: &Path) {
    let Ok(rel) = path.strip_prefix(root) else { return };
    let noisy = rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') || noise::is_skip_dir(&name)
    });
    if noisy {
        return;
    }
    if path.is_dir() {
        let mut added = 0;
        for entry in ignore::WalkBuilder::new(path).build().flatten() {
            if entry.file_type().is_some_and(|t| t.is_file()) {
                if let Ok(r) = entry.path().strip_prefix(root) {
                    note(st, r.to_string_lossy().into_owned());
                    added += 1;
                }
            }
            if added > MAX_NEW_DIR_FILES {
                st.invalid = true;
                return;
            }
        }
    } else {
        note(st, rel.to_string_lossy().into_owned());
    }
}

/// Idle exit and rebuilds. Dirty files seen before a rebuild are cleared after it.
fn upkeep(state: &Shared, root: &Path) {
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let (idle, needs_rebuild) = {
            let mut st = lock(state);
            let needs = st.invalid || st.dirty.len() > REBUILD_AFTER_DIRTY;
            if needs {
                st.pending = Some(HashSet::new());
            }
            (st.last_used.elapsed() > IDLE_EXIT, needs)
        };
        if idle {
            let _ = fs::remove_file(index::socket_path(root));
            std::process::exit(0);
        }
        if needs_rebuild {
            rebuild(state, root);
        }
    }
}

/// Build a fresh index, then swap it in. Files changed during the build stay dirty.
fn rebuild(state: &Shared, root: &Path) {
    let fresh = index::build(root).ok().and_then(|_| Index::load_root(root));
    let stale: HashSet<String> = fresh.as_ref().map(|f| f.stale_paths().into_iter().collect()).unwrap_or_default();
    let mut st = lock(state);
    let pending = st.pending.take().unwrap_or_default();
    if let Some(index) = fresh {
        st.index = index;
        st.dirty = stale.into_iter().chain(pending).collect();
        st.invalid = false;
    }
}

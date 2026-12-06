//! Background process that keeps the index in memory and answers candidate
//! queries over a loopback TCP port. A file watcher marks changed files dirty,
//! and dirty files are always handed to the client for a direct scan, so
//! answers stay correct without rebuilding on every edit.
//!
//! The port and a random token live in ROOT/.scant/daemon (owner only on Unix).
//! Requests without the token are dropped, so other local users cannot query it.

use crate::index::{self, Index};
use crate::noise;
use crate::plan;
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const IDLE_EXIT: Duration = Duration::from_secs(30 * 60);
const REBUILD_AFTER_DIRTY: usize = 2000;
/// Without a file watcher, compare the disk with the index every this many 2 second ticks.
const POLL_EVERY_TICKS: u32 = 7;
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

struct Endpoint {
    addr: SocketAddr,
    token: String,
}

fn read_endpoint(root: &Path) -> Option<Endpoint> {
    let text = fs::read_to_string(index::daemon_path(root)).ok()?;
    let mut lines = text.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let token = lines.next()?.trim().to_string();
    Some(Endpoint {
        addr: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        token,
    })
}

fn connect(root: &Path) -> Option<(TcpStream, String)> {
    let ep = read_endpoint(root)?;
    let stream = TcpStream::connect_timeout(&ep.addr, IO_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    Some((stream, ep.token))
}

/// 256 random bits from the operating system's CSPRNG.
fn new_token() -> Result<String, String> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| format!("no secure random source, {e}"))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Ask a running daemon for candidate files. None means: search the normal way.
pub fn candidates(roots: &[PathBuf], regex: &str, case_insensitive: bool) -> Option<Candidates> {
    if regex.contains('\n') {
        return None;
    }
    let first = std::path::absolute(roots.first()?).ok()?;
    let root = first
        .ancestors()
        .find(|d| index::daemon_path(d).exists())?
        .to_path_buf();
    let all_inside = roots
        .iter()
        .all(|r| std::path::absolute(r).is_ok_and(|a| a.starts_with(&root)));
    if !all_inside {
        return None;
    }
    let (mut stream, token) = connect(&root)?;
    writeln!(
        stream,
        "Q\t{token}\t{}\t{regex}",
        u8::from(case_insensitive)
    )
    .ok()?;
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    reader.read_line(&mut head).ok()?;
    let count: usize = head.trim().strip_prefix("L ")?.parse().ok()?;
    let rels: Vec<String> = reader.lines().take(count).collect::<Result<_, _>>().ok()?;
    (rels.len() == count).then_some(Candidates { root, rels })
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
    let mut cmd = Command::new(exe);
    cmd.arg(format!("--serve={}", root.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut cmd);
    cmd.spawn().map_err(|e| e.to_string())?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if connect(&root).is_some() {
            return Ok(format!("daemon started for {}", root.display()));
        }
    }
    Err("daemon did not come up (index missing or watcher limit?)".into())
}

#[cfg(unix)]
fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(windows)]
fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
}

#[cfg(not(any(unix, windows)))]
fn detach(_cmd: &mut Command) {}

pub fn stop(root: &Path) -> Result<String, String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let (mut stream, token) = connect(&root).ok_or("no daemon running")?;
    writeln!(stream, "STOP\t{token}").map_err(|e| e.to_string())?;
    Ok("daemon stopped".into())
}

fn write_endpoint(root: &Path, port: u16, token: &str) -> Result<(), String> {
    let path = index::daemon_path(root);
    let _ = fs::remove_file(&path);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).map_err(|e| e.to_string())?;
    write!(file, "{port}\n{token}\n").map_err(|e| e.to_string())
}

/// Run the daemon in this process. Blocks until idle exit or STOP.
pub fn serve(root: &Path) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let index = Index::load_root(&root).ok_or("no index, run --build-index first")?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token = Arc::new(new_token()?);
    // Edits made while no daemon ran are not in any event stream, so seed them now.
    let dirty: HashSet<String> = index.stale_paths().into_iter().collect();
    let state: Shared = Arc::new(Mutex::new(State {
        index,
        dirty,
        pending: None,
        invalid: false,
        last_used: Instant::now(),
    }));
    // Without a watcher (OS limit, unsupported filesystem) the daemon polls the disk instead.
    let watcher = if std::env::var_os("SCANT_NO_WATCH").is_some() {
        None
    } else {
        watch(&root, &state).ok()
    };
    let polling = watcher.is_none();
    write_endpoint(&root, port, &token)?;
    let (upkeep_state, upkeep_root) = (Arc::clone(&state), root.clone());
    std::thread::spawn(move || upkeep(&upkeep_state, &upkeep_root, polling));
    let _keep_alive = &watcher;
    for conn in listener.incoming().flatten() {
        let (state, root, token) = (Arc::clone(&state), root.clone(), Arc::clone(&token));
        std::thread::spawn(move || handle(conn, &state, &root, &token));
    }
    Ok(())
}

fn same_token(given: &str, token: &str) -> bool {
    given.len() == token.len()
        && given
            .bytes()
            .zip(token.bytes())
            .fold(0u8, |d, (a, b)| d | (a ^ b))
            == 0
}

fn handle(stream: TcpStream, state: &Shared, root: &Path, token: &str) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let mut line = String::new();
    let Ok(half) = stream.try_clone() else { return };
    if BufReader::new(half.take(1 << 16))
        .read_line(&mut line)
        .is_err()
    {
        return;
    }
    let mut stream = stream;
    let mut parts = line.trim_end_matches(['\n', '\r']).splitn(4, '\t');
    let (Some(verb), Some(given)) = (parts.next(), parts.next()) else {
        return;
    };
    if !same_token(given, token) {
        return;
    }
    match verb {
        "STOP" => {
            let _ = fs::remove_file(index::daemon_path(root));
            std::process::exit(0);
        }
        "Q" => {
            let (Some(ci), Some(regex)) = (parts.next(), parts.next()) else {
                return;
            };
            let _ = stream.write_all(answer(state, regex, ci == "1").as_bytes());
        }
        _ => {}
    }
}

fn answer(state: &Shared, regex: &str, ci: bool) -> String {
    let plan = plan::plan(regex, ci);
    let mut st = lock(state);
    st.last_used = Instant::now();
    if st.invalid {
        return "*\n".into();
    }
    let Some(base) = st.index.candidate_rels(&plan) else {
        return "*\n".into();
    };
    let mut rels: Vec<&str> = base
        .into_iter()
        .filter(|r| !st.dirty.contains(*r))
        .collect();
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
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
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
    let Ok(rel) = path.strip_prefix(root) else {
        return;
    };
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
                    note(st, index::rel_string(r));
                    added += 1;
                }
            }
            if added > MAX_NEW_DIR_FILES {
                st.invalid = true;
                return;
            }
        }
    } else {
        note(st, index::rel_string(rel));
    }
}

/// Idle exit and rebuilds.
fn upkeep(state: &Shared, root: &Path, polling: bool) {
    let mut tick = 0u32;
    loop {
        std::thread::sleep(Duration::from_secs(2));
        tick = tick.wrapping_add(1);
        if polling && tick.is_multiple_of(POLL_EVERY_TICKS) {
            let mut st = lock(state);
            let stale = st.index.stale_paths();
            st.dirty.extend(stale);
        }
        let (idle, needs_rebuild) = {
            let mut st = lock(state);
            let needs = st.invalid || st.dirty.len() > REBUILD_AFTER_DIRTY;
            if needs {
                st.pending = Some(HashSet::new());
            }
            (st.last_used.elapsed() > IDLE_EXIT, needs)
        };
        if idle {
            let _ = fs::remove_file(index::daemon_path(root));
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
    let stale: HashSet<String> = fresh
        .as_ref()
        .map(|f| f.stale_paths().into_iter().collect())
        .unwrap_or_default();
    let mut st = lock(state);
    let pending = st.pending.take().unwrap_or_default();
    if let Some(index) = fresh {
        st.index = index;
        st.dirty = stale.into_iter().chain(pending).collect();
        st.invalid = false;
    }
}

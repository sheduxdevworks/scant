//! Update checks. Designed to be fair to the user.
//!
//! * Only people at a terminal ever see a notice. Pipes, CI and agents get no network call and no extra output.
//! * The check runs in a background thread with a short timeout and never delays a search.
//! * At most one check per day, and one notice per day per version.
//! * Nothing is installed without a yes. "n" snoozes for a day, "s" skips that version.
//! * SCANT_NO_UPDATE_CHECK=1 turns it all off.
//!
//! There is no HTTP client in the binary. Checks and updates call curl, and the
//! update itself re-runs the official installer, which verifies the SHA256.

use std::fs;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com/repos/sheduxdevworks/scant/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const DAY: u64 = 24 * 60 * 60;
const NOTES_LINES: usize = 8;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn state_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Caches"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
    };
    base.map(|b| b.join("scant"))
}

#[derive(Default)]
struct State {
    checked: u64,
    latest: String,
    notes: String,
    shown: u64,
    skip: String,
}

impl State {
    fn load() -> State {
        let Some(dir) = state_dir() else {
            return State::default();
        };
        let text = fs::read_to_string(dir.join("update.txt")).unwrap_or_default();
        let mut s = State {
            notes: fs::read_to_string(dir.join("update-notes.txt")).unwrap_or_default(),
            ..State::default()
        };
        for line in text.lines() {
            match line.split_once('=') {
                Some(("checked", v)) => s.checked = v.parse().unwrap_or(0),
                Some(("latest", v)) => s.latest = v.to_string(),
                Some(("shown", v)) => s.shown = v.parse().unwrap_or(0),
                Some(("skip", v)) => s.skip = v.to_string(),
                _ => {}
            }
        }
        s
    }

    fn save(&self) {
        let Some(dir) = state_dir() else { return };
        let _ = fs::create_dir_all(&dir);
        let body = format!(
            "checked={}\nlatest={}\nshown={}\nskip={}\n",
            self.checked, self.latest, self.shown, self.skip
        );
        let _ = fs::write(dir.join("update.txt"), body);
        let _ = fs::write(dir.join("update-notes.txt"), &self.notes);
    }
}

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split('.')
        .map(|p| {
            p.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    !latest.is_empty() && parse_version(latest) > parse_version(current)
}

/// Pull a JSON string value out of the GitHub response without a JSON library.
fn json_string(json: &str, key: &str) -> Option<String> {
    let at = json.find(&format!("\"{key}\":\""))? + key.len() + 4;
    let mut out = String::new();
    let mut chars = json[at..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => {}
                't' => out.push(' '),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(
                        u32::from_str_radix(&hex, 16)
                            .ok()
                            .and_then(char::from_u32)
                            .unwrap_or('?'),
                    );
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

fn fetch_latest() -> Option<(String, String)> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "4",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: scant-update-check",
            API,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json = String::from_utf8_lossy(&out.stdout);
    let tag = json_string(&json, "tag_name")?;
    let body = json_string(&json, "body").unwrap_or_default();
    Some((tag.trim_start_matches('v').to_string(), body))
}

fn short_notes(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("**Full Changelog**"))
        .take(NOTES_LINES)
        .map(|l| format!("  {}", l.trim_start_matches(['#', ' '])))
        .collect::<Vec<_>>()
        .join("\n")
}

fn disabled() -> bool {
    std::env::var_os("SCANT_NO_UPDATE_CHECK").is_some() || std::env::var_os("CI").is_some()
}

fn interactive() -> bool {
    std::io::stderr().is_terminal() && std::io::stdout().is_terminal()
}

/// Called at the start of every normal run. Cheap, silent unless a human can act on it.
pub fn on_start() -> Option<std::thread::JoinHandle<()>> {
    cleanup_old_binary();
    if disabled() || !interactive() {
        return None;
    }
    let mut state = State::load();
    let due = now().saturating_sub(state.shown) > DAY;
    if is_newer(&state.latest, CURRENT) && state.skip != state.latest && due {
        offer(&mut state);
    }
    if now().saturating_sub(state.checked) <= DAY {
        return None;
    }
    // The check runs beside the search. The caller joins the handle at the end,
    // which costs at most the curl timeout and only once a day at a terminal.
    Some(std::thread::spawn(|| {
        let mut fresh = State::load();
        fresh.checked = now();
        if let Some((latest, body)) = fetch_latest() {
            fresh.latest = latest;
            fresh.notes = short_notes(&body);
        }
        fresh.save();
    }))
}

fn offer(state: &mut State) {
    eprintln!("\nscant {} is available, you have {CURRENT}.", state.latest);
    if !state.notes.is_empty() {
        eprintln!("{}", state.notes);
    }
    eprint!("Update now? [y]es, [n]ot now, [s]kip this version: ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    state.shown = now();
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => {
            state.save();
            match run_update() {
                Ok(msg) => eprintln!("{msg}\n"),
                Err(e) => eprintln!("update failed, nothing was changed. {e}\n"),
            }
            return;
        }
        "s" | "skip" => state.skip = state.latest.clone(),
        _ => eprintln!("OK, asking again tomorrow. Update any time with: scant --update\n"),
    }
    state.save();
}

/// scant --check-update. Works anywhere, always checks now, never prompts.
pub fn check_now() -> Result<String, String> {
    let (latest, body) = fetch_latest().ok_or(
        "could not read the latest release (offline, curl missing, or no release published yet)",
    )?;
    let mut state = State::load();
    state.checked = now();
    state.latest = latest.clone();
    state.notes = short_notes(&body);
    state.save();
    if is_newer(&latest, CURRENT) {
        Ok(format!(
            "scant {latest} is available, you have {CURRENT}.\n{}\nUpdate with: scant --update",
            state.notes
        ))
    } else {
        Ok(format!("scant {CURRENT} is up to date."))
    }
}

fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("exe.old"));
    }
}

/// scant --update. Re-runs the official installer, which verifies the checksum.
pub fn run_update() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or("cannot find the install folder")?
        .to_path_buf();
    if exe.components().any(|c| c.as_os_str() == ".cargo") {
        return Err("scant was installed with cargo, run: cargo install scant".into());
    }
    let status = if cfg!(windows) {
        let old = exe.with_extension("exe.old");
        let _ = fs::remove_file(&old);
        fs::rename(&exe, &old).map_err(|e| e.to_string())?;
        let script = format!("$env:SCANT_INSTALL_DIR='{}'; irm https://sheduxdevworks.github.io/scant/install.ps1 | iex", dir.display());
        let result = Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .status();
        if !exe.exists() {
            let _ = fs::rename(&old, &exe);
        }
        result
    } else {
        Command::new("sh")
            .args([
                "-c",
                "curl -fsSL https://sheduxdevworks.github.io/scant/install.sh | sh",
            ])
            .env("SCANT_INSTALL_DIR", &dir)
            .status()
    };
    match status {
        Ok(s) if s.success() => Ok("scant updated.".into()),
        Ok(s) => Err(format!("the installer exited with {s}")),
        Err(e) => Err(e.to_string()),
    }
}

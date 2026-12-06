//! The agent hook. Claude Code runs `scant --hook` before each Bash or Grep
//! tool call. When the call searches files with grep, rg, ag, ack or git
//! grep, the hook denies it and tells the agent the scant command to run
//! instead. Filtering another command's output (`ls | grep x`) stays allowed.
//! Any input the hook cannot read is allowed, so a broken hook never blocks
//! an agent. SCANT_HOOK=off turns it off for one session.

use super::shell::{self, quote};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Reads one hook call from stdin and prints the decision. Always succeeds.
pub fn run() {
    if std::env::var("SCANT_HOOK").is_ok_and(|v| v == "off" || v == "0") {
        return;
    }
    let mut raw = String::new();
    if std::io::stdin().read_to_string(&mut raw).is_err() {
        return;
    }
    let Ok(input) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    if let Some(reason) = decide(&input, &scant_command()) {
        let out = json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }});
        println!("{out}");
    }
}

/// The reason to deny this tool call, or None to let it run.
pub fn decide(input: &Value, scant: &str) -> Option<String> {
    let tool = input["tool_input"].as_object()?;
    let cwd = input["cwd"].as_str().map(PathBuf::from).unwrap_or_default();
    let found = match input["tool_name"].as_str()? {
        "Grep" => Some(from_grep_tool(tool)),
        "Bash" => find_search(tool.get("command")?.as_str()?, &cwd, 0),
        _ => None,
    }?;
    Some(found.reason(scant))
}

/// A search the hook replaces: the scant arguments and what they leave out.
#[derive(Debug, Default)]
struct Found {
    args: Vec<String>,
    notes: Vec<&'static str>,
}

impl Found {
    fn reason(&self, scant: &str) -> String {
        let mut cmd = vec![scant.to_string()];
        cmd.extend(self.args.iter().map(|a| quote(a)));
        let mut text = format!(
            "Use scant for file search here, grep and rg are blocked by the scant hook. Run this instead:\n\n    {}\n\n",
            cmd.join(" ")
        );
        for note in &self.notes {
            text.push_str(note);
            text.push('\n');
        }
        text.push_str(
            "scant prints capped, grouped matches. -l lists files, -c counts, -A/-B/-C add context, \
             -g GLOB and -t TYPE filter, --all removes the caps. --def NAME and --callers NAME find \
             definitions and call sites. grep after a pipe, on another command's output, is allowed.",
        );
        text
    }
}

/// The first command in LINE that searches files, if any.
fn find_search(line: &str, cwd: &Path, depth: usize) -> Option<Found> {
    if depth > 3 {
        return None;
    }
    shell::commands(line)
        .iter()
        .find_map(|c| check(&c.words, c.piped, cwd, depth))
}

const PREFIXES: &[&str] = &[
    "sudo", "command", "builtin", "exec", "env", "nice", "nohup", "time", "timeout", "stdbuf",
    "if", "then", "else", "elif", "do", "while", "until", "!", "{",
];

fn check(words: &[String], mut piped: bool, cwd: &Path, depth: usize) -> Option<Found> {
    let mut xargs = false;
    let mut i = 0;
    while let Some(w) = words.get(i) {
        let name = base(w);
        if is_assignment(w) {
            i += 1;
        } else if name == "xargs" {
            // xargs turns its input into file names, so this searches files.
            piped = false;
            xargs = true;
            i += 1;
            while let Some(f) = words.get(i).filter(|f| f.starts_with('-')) {
                let takes = matches!(
                    f.as_str(),
                    "-I" | "-n" | "-P" | "-d" | "-L" | "-s" | "-E" | "-a"
                );
                i += if takes { 2 } else { 1 };
            }
        } else if PREFIXES.contains(&name) {
            i += 1;
            while words
                .get(i)
                .is_some_and(|f| f.starts_with('-') || is_assignment(f))
            {
                i += 1;
            }
            if name == "timeout"
                && words
                    .get(i)
                    .is_some_and(|d| d.starts_with(|c: char| c.is_ascii_digit()))
            {
                i += 1;
            }
        } else {
            break;
        }
    }
    let words = &words[i.min(words.len())..];
    let name = base(words.first()?);
    let rest = &words[1..];
    match name {
        "grep" | "egrep" | "fgrep" | "ugrep" | "ug" => {
            parse(Tool::Grep(name), rest, Search { piped, xargs }, cwd)
        }
        "rg" => parse(Tool::Rg, rest, Search { piped, xargs }, cwd),
        "ag" | "ack" | "ack-grep" => parse(Tool::Ack, rest, Search { piped, xargs }, cwd),
        "git" => {
            let mut j = 0;
            while let Some(f) = rest.get(j).filter(|f| f.starts_with('-')) {
                j += if matches!(f.as_str(), "-C" | "-c") {
                    2
                } else {
                    1
                };
            }
            (rest.get(j)? == "grep").then(|| {
                parse(
                    Tool::GitGrep,
                    &rest[j + 1..],
                    Search {
                        piped: false,
                        xargs,
                    },
                    cwd,
                )
            })?
        }
        "sh" | "bash" | "zsh" | "dash" => {
            let at = rest.iter().position(|w| w == "-c")?;
            find_search(rest.get(at + 1)?, cwd, depth + 1)
        }
        "find" | "fd" => {
            let at = rest
                .iter()
                .position(|w| matches!(w.as_str(), "-exec" | "-execdir" | "-x" | "--exec"))?;
            let end = rest[at + 1..]
                .iter()
                .position(|w| w == ";" || w == "+")
                .map_or(rest.len(), |e| at + 1 + e);
            check(&rest[at + 1..end], false, cwd, depth)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tool<'a> {
    Grep(&'a str),
    Rg,
    Ack,
    GitGrep,
}

#[derive(PartialEq)]
enum Syntax {
    Basic,
    Extended,
    Fixed,
}

/// Reads the arguments of a search command into scant arguments. None means
/// the command does not search files and may run.
/// Where a search command gets its input from.
#[derive(Clone, Copy)]
struct Search {
    /// Its standard input is another command's output.
    piped: bool,
    /// xargs passes it file names.
    xargs: bool,
}

fn parse(tool: Tool, args: &[String], from: Search, cwd: &Path) -> Option<Found> {
    let Search { piped, xargs } = from;
    let mut found = Found::default();
    let mut flags: Vec<String> = Vec::new();
    let mut patterns: Vec<String> = Vec::new();
    let mut positional: Vec<String> = Vec::new();
    let mut recursive =
        tool != Tool::Grep("grep") && tool != Tool::Grep("egrep") && tool != Tool::Grep("fgrep");
    let mut syntax = match tool {
        Tool::Grep("fgrep") => Syntax::Fixed,
        Tool::Grep("grep") | Tool::GitGrep => Syntax::Basic,
        _ => Syntax::Extended,
    };
    let mut note = |n: &'static str| {
        if !found.notes.contains(&n) {
            found.notes.push(n);
        }
    };
    let mut i = 0;
    let mut only_positional = false;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if only_positional || arg == "-" || !arg.starts_with('-') {
            positional.push(arg.clone());
            continue;
        }
        if arg == "--" {
            only_positional = true;
            continue;
        }
        // Long options, with the value after = or in the next word.
        if let Some(long) = arg.strip_prefix("--") {
            let (key, inline) = match long.split_once('=') {
                Some((k, v)) => (k, Some(v.to_string())),
                None => (long, None),
            };
            let value = |i: &mut usize| {
                inline.clone().or_else(|| {
                    *i += 1;
                    args.get(*i - 1).cloned()
                })
            };
            match key {
                "help" | "version" | "files" | "type-list" | "cached" => return None,
                "regexp" => patterns.extend(value(&mut i)),
                "include" | "glob" | "iglob" => {
                    flags.push("-g".into());
                    flags.extend(value(&mut i));
                }
                "exclude" | "exclude-dir" => {
                    flags.push("-g".into());
                    flags.extend(value(&mut i).map(|v| format!("!{v}")));
                }
                "type" => {
                    flags.push("-t".into());
                    flags.extend(value(&mut i));
                }
                "after-context" | "before-context" | "context" | "max-count" | "replace" => {
                    let short = match key {
                        "after-context" => "-A",
                        "before-context" => "-B",
                        "context" => "-C",
                        "max-count" => "-m",
                        _ => "-r",
                    };
                    flags.push(short.into());
                    flags.extend(value(&mut i));
                }
                "ignore-case" => flags.push("-i".into()),
                "case-sensitive" => flags.push("-s".into()),
                "word-regexp" => flags.push("-w".into()),
                "fixed-strings" | "literal" => syntax = Syntax::Fixed,
                "extended-regexp" => syntax = Syntax::Extended,
                "basic-regexp" => syntax = Syntax::Basic,
                "perl-regexp" | "pcre2" => {
                    syntax = Syntax::Extended;
                    flags.push("-P".into());
                }
                "files-with-matches" => flags.push("-l".into()),
                "count" => flags.push("-c".into()),
                "only-matching" => flags.push("-o".into()),
                "multiline" => flags.push("-U".into()),
                "hidden" => flags.push("--hidden".into()),
                "no-ignore" => flags.push("--no-ignore".into()),
                "recursive" | "dereference-recursive" => recursive = true,
                "invert-match" => note(NO_INVERT),
                "files-without-match" => note(NO_WITHOUT),
                "line-regexp" => note(NO_LINE),
                _ => {}
            }
            continue;
        }
        // A cluster of short flags such as -rniE or -A3.
        let chars: Vec<char> = arg[1..].chars().collect();
        let mut k = 0;
        while k < chars.len() {
            let c = chars[k];
            k += 1;
            let takes = match tool {
                Tool::Rg => "efmABCgtTrjME".contains(c),
                Tool::Ack => "ABCmGg".contains(c),
                _ => "efmABCdD".contains(c),
            };
            let value = if takes {
                let v: String = chars[k..].iter().collect();
                k = chars.len();
                if v.is_empty() {
                    i += 1;
                    args.get(i - 1).cloned()
                } else {
                    Some(v)
                }
            } else {
                None
            };
            match (c, tool) {
                ('h' | 'V', Tool::Rg | Tool::Ack) | ('V', _) => return None,
                ('f' | 'g', Tool::Ack) => return None,
                ('e', _) => patterns.extend(value),
                ('A' | 'B' | 'C' | 'm', _) => {
                    flags.push(format!("-{c}"));
                    flags.extend(value);
                }
                ('g', Tool::Rg) => {
                    flags.push("-g".into());
                    flags.extend(value);
                }
                ('t', Tool::Rg) => {
                    flags.push("-t".into());
                    flags.extend(value);
                }
                ('r', Tool::Rg) => {
                    flags.push("-r".into());
                    flags.extend(value);
                }
                ('i' | 'y', _) => flags.push("-i".into()),
                ('s', Tool::Rg) => flags.push("-s".into()),
                ('w' | 'l' | 'c' | 'o', _) => flags.push(format!("-{c}")),
                ('U', Tool::Rg) => flags.push("-U".into()),
                ('P', _) => {
                    syntax = Syntax::Extended;
                    flags.push("-P".into());
                }
                ('F', _) | ('Q', Tool::Ack) => syntax = Syntax::Fixed,
                ('E', Tool::Grep(_) | Tool::GitGrep) => syntax = Syntax::Extended,
                ('G', Tool::Grep(_) | Tool::GitGrep) => syntax = Syntax::Basic,
                ('r' | 'R', _) => recursive = true,
                ('u', Tool::Rg) => {
                    if flags.contains(&"--no-ignore".to_string()) {
                        flags.push("--hidden".into());
                    } else {
                        flags.push("--no-ignore".into());
                    }
                }
                ('.', Tool::Rg) => flags.push("--hidden".into()),
                ('v', _) => note(NO_INVERT),
                ('L', _) => note(NO_WITHOUT),
                ('x', _) => note(NO_LINE),
                _ => {}
            }
        }
    }
    if patterns.is_empty() {
        if positional.is_empty() {
            return None;
        }
        patterns.push(positional.remove(0));
    }
    if positional.iter().any(|p| p == "-") {
        return None;
    }
    if positional.is_empty() && !xargs && (piped || !recursive) {
        // Reads its input, not files.
        return None;
    }
    if tool == Tool::GitGrep
        && positional
            .iter()
            .any(|p| !cwd.join(p).exists() && !Path::new(p).exists())
    {
        // A revision, which scant cannot search.
        return None;
    }
    let pattern = join_patterns(&patterns, &syntax);
    if syntax == Syntax::Fixed && patterns.len() == 1 {
        flags.push("-F".into());
    }
    found.args = flags;
    if pattern.starts_with('-') {
        found.args.push("--".into());
    }
    found.args.push(pattern);
    found
        .args
        .extend(positional.into_iter().filter(|p| p != "."));
    Some(found)
}

const NO_INVERT: &str = "scant has no -v. Run scant, then filter its output with | grep -v.";
const NO_WITHOUT: &str = "scant has no -L. List matching files with -l and compare.";
const NO_LINE: &str = "scant has no -x. Anchor the pattern with ^ and $ instead.";

/// One regex for all patterns, in the syntax scant reads.
fn join_patterns(patterns: &[String], syntax: &Syntax) -> String {
    let one = |p: &String| match syntax {
        Syntax::Basic => basic_to_extended(p),
        Syntax::Extended => p.replace("\\<", "\\b").replace("\\>", "\\b"),
        Syntax::Fixed if patterns.len() > 1 => regex_syntax::escape(p),
        Syntax::Fixed => p.clone(),
    };
    if patterns.len() == 1 {
        one(&patterns[0])
    } else {
        patterns.iter().map(one).collect::<Vec<_>>().join("|")
    }
}

/// POSIX basic regex to the extended syntax: \( \| \{ \+ \? lose their
/// backslash, the bare characters gain one, \< and \> become \b.
fn basic_to_extended(p: &str) -> String {
    let mut out = String::with_capacity(p.len() + 4);
    let mut chars = p.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(n @ ('(' | ')' | '|' | '{' | '}' | '+' | '?')) => out.push(n),
                Some('<' | '>') => out.push_str("\\b"),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push_str("\\\\"),
            },
            '(' | ')' | '|' | '{' | '}' | '+' | '?' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// The built-in Grep tool of Claude Code, as scant arguments.
fn from_grep_tool(input: &serde_json::Map<String, Value>) -> Found {
    let mut args = Vec::new();
    let flag = |k: &str| input.get(k).and_then(Value::as_bool).unwrap_or(false);
    if flag("-i") {
        args.push("-i".to_string());
    }
    if flag("multiline") {
        args.push("-U".into());
    }
    match input.get("output_mode").and_then(Value::as_str) {
        Some("content") => {}
        Some("count") => args.push("-c".into()),
        _ => args.push("-l".into()),
    }
    for k in ["-A", "-B", "-C"] {
        if let Some(n) = input.get(k).and_then(Value::as_u64) {
            args.push(k.into());
            args.push(n.to_string());
        }
    }
    if let Some(g) = input.get("glob").and_then(Value::as_str) {
        args.push("-g".into());
        args.push(g.into());
    }
    if let Some(t) = input.get("type").and_then(Value::as_str) {
        args.push("-t".into());
        args.push(t.into());
    }
    let pattern = input
        .get("pattern")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if pattern.starts_with('-') {
        args.push("--".into());
    }
    args.push(pattern);
    if let Some(p) = input
        .get("path")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty() && *p != ".")
    {
        args.push(p.into());
    }
    Found {
        args,
        notes: Vec::new(),
    }
}

fn base(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    name.strip_suffix(".exe").unwrap_or(name)
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(k, _)| {
        !k.is_empty()
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !k.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// "scant" when the scant on PATH is this binary, else its full path.
fn scant_command() -> String {
    let Ok(me) = std::env::current_exe().and_then(fs::canonicalize) else {
        return "scant".into();
    };
    let on_path = std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            ["scant", "scant.exe"]
                .iter()
                .any(|n| fs::canonicalize(dir.join(n)).is_ok_and(|p| p == me))
        })
    });
    if on_path {
        "scant".into()
    } else {
        quote(&me.to_string_lossy())
    }
}

const MARK: &str = "--hook";

fn settings_path(file: &str) -> Result<PathBuf, String> {
    if !file.is_empty() {
        return Ok(PathBuf::from(file));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".claude").join("settings.json"))
}

fn is_ours(handler: &Value) -> bool {
    handler["command"]
        .as_str()
        .is_some_and(|c| c.contains("scant") && c.trim_end().ends_with(MARK))
}

/// Removes our handlers from the PreToolUse list. Returns how many it removed.
fn remove_ours(settings: &mut Value) -> usize {
    let Some(groups) = settings
        .pointer_mut("/hooks/PreToolUse")
        .and_then(Value::as_array_mut)
    else {
        return 0;
    };
    let mut removed = 0;
    for group in groups.iter_mut() {
        if let Some(list) = group["hooks"].as_array_mut() {
            let before = list.len();
            list.retain(|h| !is_ours(h));
            removed += before - list.len();
        }
    }
    groups.retain(|g| g["hooks"].as_array().is_none_or(|l| !l.is_empty()));
    removed
}

fn load(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => {
            let v: Value = serde_json::from_str(&text).map_err(|e| {
                format!(
                    "{} is not valid JSON ({e}), left it unchanged",
                    path.display()
                )
            })?;
            if v.is_object() {
                Ok(v)
            } else {
                Err(format!(
                    "{} is not a JSON object, left it unchanged",
                    path.display()
                ))
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes through a temporary file, so a crash never leaves half a file.
fn save(path: &Path, settings: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".scant-bak");
        fs::copy(path, &backup).map_err(|e| e.to_string())?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".scant-tmp");
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())? + "\n";
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Adds the hook to a Claude Code settings file (default ~/.claude/settings.json).
/// Running it again replaces the old entry, so it never adds a second one.
pub fn install(file: &str) -> Result<String, String> {
    let path = settings_path(file)?;
    let mut settings = load(&path)?;
    remove_ours(&mut settings);
    let exe = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|e| e.to_string())?;
    let command = format!("{} {MARK}", quote(&exe.to_string_lossy()));
    let handler = json!({"matcher": "Bash|Grep", "hooks": [{"type": "command", "command": command, "timeout": 10}]});
    let root = settings
        .as_object_mut()
        .ok_or("settings is not an object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" is not an object")?;
    let list = hooks.entry("PreToolUse").or_insert_with(|| json!([]));
    list.as_array_mut()
        .ok_or("\"hooks.PreToolUse\" is not a list")?
        .push(handler);
    save(&path, &settings)?;
    Ok(format!(
        "hook installed in {}. Claude Code now sends grep and rg searches to scant. \
         Undo with scant --uninstall-hook",
        path.display()
    ))
}

/// Removes the hook from a Claude Code settings file.
pub fn uninstall(file: &str) -> Result<String, String> {
    let path = settings_path(file)?;
    let mut settings = load(&path)?;
    if remove_ours(&mut settings) == 0 {
        return Ok(format!("no scant hook in {}", path.display()));
    }
    save(&path, &settings)?;
    Ok(format!("hook removed from {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(cmd: &str) -> Option<String> {
        let input =
            json!({"tool_name": "Bash", "cwd": "/nonexistent", "tool_input": {"command": cmd}});
        decide(&input, "scant").map(|r| r.lines().nth(2).unwrap_or("").trim().to_string())
    }

    #[test]
    fn denies_file_searches() {
        assert_eq!(
            bash(r#"grep -rn "fn main" src"#).as_deref(),
            Some("scant 'fn main' src")
        );
        assert_eq!(
            bash("grep -rniE 'foo|bar' .").as_deref(),
            Some("scant -i 'foo|bar'")
        );
        assert_eq!(
            bash(r"grep -rn 'a\|b(' src").as_deref(),
            Some(r"scant 'a|b\(' src")
        );
        assert_eq!(
            bash("grep -rl --include=*.rs -w Foo .").as_deref(),
            Some("scant -l -g '*.rs' -w Foo")
        );
        assert_eq!(
            bash("cd src && rg -n -A3 -t rust todo").as_deref(),
            Some("scant -A 3 -t rust todo")
        );
        assert_eq!(
            bash("rg -F 'a.b' lib | head").as_deref(),
            Some("scant -F a.b lib")
        );
        assert_eq!(
            bash("grep -c foo file.txt").as_deref(),
            Some("scant -c foo file.txt")
        );
        assert_eq!(bash("grep -r -e x -e y .").as_deref(), Some("scant 'x|y'"));
        assert_eq!(bash("git grep -n init").as_deref(), Some("scant init"));
        assert_eq!(
            bash("find . -name '*.py' -exec grep -l TODO {} +").as_deref(),
            Some("scant -l TODO '{}'")
        );
        assert_eq!(bash("ls | xargs grep foo").as_deref(), Some("scant foo"));
        assert_eq!(
            bash(r#"bash -c "rg foo src""#).as_deref(),
            Some("scant foo src")
        );
        assert_eq!(
            bash("LC_ALL=C grep -r -e -x .").as_deref(),
            Some("scant -- -x")
        );
        assert_eq!(
            bash("if grep -q TODO main.rs; then echo y; fi").as_deref(),
            Some("scant TODO main.rs")
        );
        assert!(bash("grep -rv foo .").is_some());
    }

    #[test]
    fn allows_the_rest() {
        for cmd in [
            "ls | grep foo",
            "cargo test 2>&1 | grep -E 'FAIL|panic'",
            "echo hi | rg h",
            "grep foo",
            "grep foo < file.txt",
            "rg --files",
            "rg --version",
            "grep --help",
            "git grep foo HEAD~3",
            "echo grep foo src",
            "cat a | grep -c x",
            "scant foo src",
        ] {
            assert_eq!(bash(cmd), None, "{cmd}");
        }
    }

    #[test]
    fn grep_tool() {
        let input = json!({"tool_name": "Grep", "tool_input": {
            "pattern": "fn \\w+", "path": "src", "glob": "*.rs", "output_mode": "content", "-i": true, "-C": 2
        }});
        let reason = decide(&input, "scant").unwrap();
        assert!(
            reason.contains("scant -i -C 2 -g '*.rs' 'fn \\w+' src"),
            "{reason}"
        );
        let other = json!({"tool_name": "Read", "tool_input": {"file_path": "x"}});
        assert_eq!(decide(&other, "scant"), None);
        assert_eq!(decide(&json!("junk"), "scant"), None);
    }

    #[test]
    fn install_is_idempotent_and_keeps_other_settings() {
        let dir = std::env::temp_dir().join(format!("scant-hook-{}", std::process::id()));
        let file = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&file, r#"{"model":"x","hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"other"}]}]}}"#).unwrap();
        let f = file.to_str().unwrap();
        install(f).unwrap();
        install(f).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["model"], "x");
        let groups = v["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(groups.len(), 2);
        assert!(is_ours(&groups[1]["hooks"][0]));
        assert!(dir.join("settings.json.scant-bak").exists());
        uninstall(f).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "other");
        fs::write(&file, "not json").unwrap();
        assert!(install(f).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "not json");
        fs::remove_dir_all(&dir).unwrap();
    }
}

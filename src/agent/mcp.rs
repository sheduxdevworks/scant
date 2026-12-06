//! A Model Context Protocol server on stdin and stdout. Each tool runs the
//! same code as the command line, in process, and returns capped text.

use crate::cli::Args;
use clap::Parser;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Component, Path};

struct Tool {
    name: &'static str,
    about: &'static str,
    /// Command line flag the main argument goes to. None for a search pattern.
    flag: Option<&'static str>,
    /// Name of the main argument, and whether it is required.
    arg: Option<(&'static str, &'static str)>,
    extra: &'static [(&'static str, &'static str, &'static str)],
}

const PATH: (&str, &str, &str) = (
    "path",
    "string",
    "Folder or file to look in, default the current folder",
);
const DEPTH: (&str, &str, &str) = (
    "depth",
    "integer",
    "Levels to follow, or folder depth for modules, default 2",
);
const FORMAT: (&str, &str, &str) = (
    "format",
    "string",
    "text, mermaid, dot, json or html, default text",
);

const TOOLS: &[Tool] = &[
    Tool {
        name: "search",
        about: "Search code with a regex. Output is capped, grouped by file, definitions first.",
        flag: None,
        arg: Some(("pattern", "Regex, or a literal with fixed")),
        extra: &[
            PATH,
            ("glob", "string", "Glob filter, prefix ! to exclude"),
            (
                "type",
                "string",
                "File type filter: rust, py, js, ts, go and so on",
            ),
            ("fixed", "boolean", "Treat the pattern as a literal"),
            ("ignore_case", "boolean", "Case insensitive"),
            ("max", "integer", "Most matches to show, default 40"),
        ],
    },
    Tool {
        name: "definition",
        about: "Where a function, method, class or type is defined.",
        flag: Some("--def"),
        arg: Some(("name", "Symbol name")),
        extra: &[PATH],
    },
    Tool {
        name: "callers",
        about: "Who calls a function, grouped by calling function.",
        flag: Some("--callers"),
        arg: Some(("name", "Function or method name")),
        extra: &[PATH],
    },
    Tool {
        name: "callees",
        about: "What a function calls, and where each callee is defined.",
        flag: Some("--callees"),
        arg: Some(("name", "Function or method name")),
        extra: &[PATH],
    },
    Tool {
        name: "outline",
        about: "Definitions in one file, nested.",
        flag: Some("--outline"),
        arg: Some(("file", "Path of a source file")),
        extra: &[],
    },
    Tool {
        name: "impact",
        about: "Everything that calls a function directly or through others.",
        flag: Some("--impact"),
        arg: Some(("name", "Function or method name")),
        extra: &[PATH, DEPTH, FORMAT],
    },
    Tool {
        name: "graph",
        about: "Call graph around a function: callers and callees.",
        flag: Some("--graph"),
        arg: Some(("name", "Function or method name")),
        extra: &[PATH, DEPTH, FORMAT],
    },
    Tool {
        name: "deps",
        about: "Import dependencies between modules (folders).",
        flag: Some("--deps"),
        arg: None,
        extra: &[PATH, DEPTH, FORMAT],
    },
    Tool {
        name: "map",
        about: "Overview of a tree: modules, size, languages, who uses whom.",
        flag: Some("--map"),
        arg: None,
        extra: &[PATH, DEPTH],
    },
];

fn schema(t: &Tool) -> Value {
    let mut props = serde_json::Map::new();
    let mut required = Vec::new();
    if let Some((name, about)) = t.arg {
        props.insert(name.into(), json!({"type": "string", "description": about}));
        required.push(name);
    }
    for (name, ty, about) in t.extra {
        props.insert((*name).into(), json!({"type": ty, "description": about}));
    }
    json!({"name": t.name, "description": t.about, "inputSchema": {"type": "object", "properties": props, "required": required}})
}

/// The command line a tool call stands for.
fn argv(t: &Tool, args: &Value) -> Result<Vec<String>, String> {
    let get = |k: &str| args.get(k);
    let text = |k: &str| get(k).and_then(Value::as_str).map(str::to_string);
    let mut v = vec!["scant".to_string()];
    match (t.flag, t.arg) {
        (None, Some((name, _))) => {
            let p = text(name).ok_or_else(|| format!("{name} is required"))?;
            v.push("-e".into());
            v.push(p);
        }
        (Some(flag), Some((name, _))) => {
            let a = text(name).ok_or_else(|| format!("{name} is required"))?;
            v.push(format!("{flag}={a}"));
        }
        (Some(flag), None) => v.push(flag.into()),
        (None, None) => {}
    }
    for (k, flag) in [("glob", "-g"), ("type", "-t"), ("format", "--format")] {
        if let Some(s) = text(k) {
            v.push(format!("{flag}={s}"));
        }
    }
    for (k, flag) in [("max", "-n"), ("depth", "--depth")] {
        if let Some(n) = get(k).and_then(Value::as_u64) {
            v.push(format!("{flag}={n}"));
        }
    }
    for (k, flag) in [("fixed", "-F"), ("ignore_case", "-i")] {
        if get(k).and_then(Value::as_bool) == Some(true) {
            v.push(flag.into());
        }
    }
    if let Some(p) = text("path") {
        v.push("--".into());
        if t.flag.is_none() {
            v.push(String::new());
        }
        v.push(p);
    }
    Ok(fix_pattern(v))
}

/// "-e PATTERN" keeps patterns that start with a dash safe. clap has no -e,
/// so it is turned back into a positional after "--".
fn fix_pattern(v: Vec<String>) -> Vec<String> {
    let Some(i) = v.iter().position(|a| a == "-e") else {
        return v;
    };
    let pattern = v[i + 1].clone();
    let mut rest: Vec<String> = v
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i && *j != i + 1)
        .map(|(_, a)| a.clone())
        .collect();
    match rest.iter().position(|a| a == "--") {
        Some(d) => {
            rest[d + 1] = pattern; // replaces the empty placeholder
        }
        None => {
            rest.push("--".into());
            rest.push(pattern);
        }
    }
    rest
}

/// Keeps tool calls inside the folder the server was started in. A client
/// (or a prompt injected into it) must not read files elsewhere.
fn inside(root: &Path, given: &str) -> Result<(), String> {
    let target = root.join(given);
    let resolved = std::fs::canonicalize(&target).or_else(|_| {
        // A path that does not exist reads nothing, but still may not climb out.
        if target.components().any(|c| c == Component::ParentDir) {
            Err(())
        } else {
            Ok(target.clone())
        }
    });
    match resolved {
        Ok(p) if p.starts_with(root) => Ok(()),
        _ => Err(format!(
            "{given} is outside {}, the folder this server serves",
            root.display()
        )),
    }
}

fn call(t: &Tool, args: &Value) -> Result<String, String> {
    let root = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .map_err(|e| e.to_string())?;
    for key in ["path", "file"] {
        if let Some(p) = args.get(key).and_then(Value::as_str) {
            inside(&root, p)?;
        }
    }
    let argv = argv(t, args)?;
    let parsed = Args::try_parse_from(&argv).map_err(|e| e.to_string())?;
    if let Some(cmd) = parsed.structure() {
        return crate::graph::run(&cmd, &parsed.structure_ctx()?);
    }
    let report = crate::search::run(&parsed.query())?;
    Ok(crate::search::render::render(&report, &parsed.output()))
}

fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn handle(msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18");
            reply(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "scant", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Code search and code structure for this repository. Prefer these tools over reading files to find where something is defined, used or called."
                }),
            )
        }
        "ping" => reply(&id, json!({})),
        "tools/list" => reply(
            &id,
            json!({"tools": TOOLS.iter().map(schema).collect::<Vec<_>>()}),
        ),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let (text, error) = match TOOLS.iter().find(|t| t.name == name) {
                Some(t) => match call(t, &args) {
                    Ok(text) => (text, false),
                    Err(e) => (e, true),
                },
                None => (format!("unknown tool {name}"), true),
            };
            reply(
                &id,
                json!({"content": [{"type": "text", "text": text}], "isError": error}),
            )
        }
        _ => {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("unknown method {method}")}})
        }
    })
}

/// Reads one JSON-RPC message per line until stdin closes.
pub fn serve() -> Result<(), String> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = match serde_json::from_str::<Value>(&line) {
            Ok(msg) => handle(&msg),
            Err(e) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}}),
            ),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}").map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_calls_become_command_lines() {
        let t = |n| TOOLS.iter().find(|t| t.name == n).unwrap();
        assert_eq!(
            argv(
                t("search"),
                &json!({"pattern": "-x", "path": "src", "max": 5})
            )
            .unwrap(),
            ["scant", "-n=5", "--", "-x", "src"]
        );
        assert_eq!(
            argv(t("search"), &json!({"pattern": "fn"})).unwrap(),
            ["scant", "--", "fn"]
        );
        assert_eq!(
            argv(t("callers"), &json!({"name": "run", "path": "src"})).unwrap(),
            ["scant", "--callers=run", "--", "src"]
        );
        assert_eq!(
            argv(t("deps"), &json!({"depth": 1, "format": "mermaid"})).unwrap(),
            ["scant", "--deps", "--format=mermaid", "--depth=1"]
        );
        for tool in TOOLS {
            assert!(
                Args::try_parse_from(
                    argv(tool, &json!({"name": "x", "pattern": "x", "file": "x"})).unwrap()
                )
                .is_ok(),
                "{}",
                tool.name
            );
        }
    }

    #[test]
    fn paths_stay_inside_the_root() {
        let root = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        assert!(inside(&root, "src").is_ok());
        assert!(inside(&root, "src/main.rs").is_ok());
        assert!(inside(&root, "not/there").is_ok());
        assert!(inside(&root, "..").is_err());
        assert!(inside(&root, "src/../../x").is_err());
        assert!(inside(&root, "/etc").is_err());
        assert!(inside(&root, root.parent().unwrap().to_str().unwrap()).is_err());
        let call = handle(&json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "search", "arguments": {"pattern": "root", "path": "/etc"}}}))
        .unwrap();
        assert_eq!(call["result"]["isError"], true);
    }

    #[test]
    fn protocol() {
        let init = handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "scant");
        assert!(
            handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none()
        );
        let list = handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
        assert_eq!(
            list["result"]["tools"].as_array().unwrap().len(),
            TOOLS.len()
        );
        let bad = handle(&json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }
}

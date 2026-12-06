//! End to end checks of the code structure commands and the MCP server.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn tree(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scant-structure-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("core")).unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("core/lib.rs"),
        "pub fn parse_input(s: &str) -> usize {\n    s.len()\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("app/main.rs"),
        "use core::parse_input;\n\nfn run() -> usize {\n    parse_input(\"a\") + helper()\n}\n\nfn helper() -> usize {\n    parse_input(\"b\")\n}\n",
    )
    .unwrap();
    fs::write(dir.join("app/tool.py"), "from core import thing\n\ndef parse_input(x):\n    return x\n\ndef go():\n    parse_input(1)\n").unwrap();
    dir
}

fn scant(dir: &PathBuf, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_scant"))
        .args(args)
        .current_dir(dir)
        .env("SCANT_NO_CACHE", "1")
        .env("SCANT_NO_UPDATE_CHECK", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Windows prints its own separator, the checks below use /.
    String::from_utf8(out.stdout).unwrap().replace('\\', "/")
}

#[test]
fn definitions_callers_callees_outline() {
    let d = tree("basic");
    let defs = scant(&d, &["--def", "parse_input"]);
    assert!(
        defs.contains("core/lib.rs:1") && defs.contains("app/tool.py:3"),
        "{defs}"
    );
    let callers = scant(&d, &["--callers", "parse_input"]);
    for c in ["run", "helper", "go"] {
        assert!(callers.contains(c), "{callers}");
    }
    let callees = scant(&d, &["--callees", "run"]);
    assert!(
        callees.contains("helper") && callees.contains("app/main.rs:7"),
        "{callees}"
    );
    let outline = scant(&d, &["--outline", "app/main.rs"]);
    assert!(
        outline.contains("function run") && outline.contains("function helper"),
        "{outline}"
    );
    let impact = scant(&d, &["--impact", "parse_input"]);
    assert!(
        impact.contains("depth 1: 3 callers") && impact.contains("go"),
        "{impact}"
    );
    let deeper = scant(&d, &["--impact", "helper"]);
    assert!(
        deeper.contains("depth 1") && deeper.contains("run"),
        "{deeper}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn graph_formats_deps_and_map() {
    let d = tree("graph");
    let json: serde_json::Value =
        serde_json::from_str(&scant(&d, &["--graph", "helper", "--format", "json"])).unwrap();
    let edges = json["edges"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["from"] == "run" && e["to"] == "helper"),
        "{json}"
    );
    assert!(scant(&d, &["--graph", "helper", "--format", "mermaid"]).starts_with("graph LR"));
    assert!(scant(&d, &["--graph", "helper", "--format", "html"]).contains("<svg"));
    let deps = scant(&d, &["--deps", "--depth", "1"]);
    assert!(deps.contains("app -> core"), "{deps}");
    let map = scant(&d, &["--map", "--depth", "1"]);
    assert!(
        map.contains("app") && map.contains("rust+python") || map.contains("python+rust"),
        "{map}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn callees_point_at_the_nearest_definition() {
    let d = std::env::temp_dir().join(format!("scant-structure-near-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    for (path, text) in [
        ("aaa/other.rs", "fn helper() -> u8 {\n    1\n}\n"),
        (
            "zzz/main.rs",
            "fn run() -> u8 {\n    helper()\n}\n\nfn helper() -> u8 {\n    2\n}\n",
        ),
    ] {
        let p = d.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let callees = scant(&d, &["--callees", "run"]);
    assert!(callees.contains("zzz/main.rs:5"), "{callees}");
    let _ = fs::remove_dir_all(&d);
}

/// One import style per language, each pointing at another folder of the tree.
#[test]
fn deps_resolve_imports_of_each_language() {
    let d = std::env::temp_dir().join(format!("scant-structure-deps-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let files = [
        ("src/graph/mod.rs", "use crate::search::Query;\nuse std::fs;\n"),
        ("src/search/mod.rs", "pub struct Query;\nmod render;\n#[cfg(test)]\nmod tests {\n    use super::*;\n}\n"),
        ("src/search/render.rs", "use super::Query;\nuse crate::graph::mod_helper;\n"),
        ("tests/it.rs", "fn main() {}\n"),
        ("go.mod", "module example.com/proj\n\ngo 1.22\n"),
        ("pkg/api/api.go", "package api\n\nimport (\n\t\"fmt\"\n\t\"example.com/proj/internal/store\"\n)\n"),
        ("internal/store/store.go", "package store\n"),
        ("src/main/java/com/acme/web/Ctl.java", "package com.acme.web;\nimport com.acme.data.Repo;\nimport java.util.List;\nclass Ctl {}\n"),
        ("src/main/java/com/acme/data/Repo.java", "package com.acme.data;\nclass Repo {}\n"),
        ("py/app/views.py", "from lib.util import helper\nimport os\n"),
        ("py/lib/util.py", "def helper():\n    pass\n"),
        ("web/ui/a.ts", "import { b } from \"../core/b\";\nimport React from \"react\";\n"),
        ("web/core/b.ts", "export const b = 1;\n"),
        ("c/net/sock.c", "#include \"util/buf.h\"\n#include <stdio.h>\n"),
        ("c/util/buf.h", "int buf;\n"),
        ("php/Http/Ctl.php", "<?php\nnamespace App\\Http;\nuse App\\Models\\User;\n"),
        ("php/Models/User.php", "<?php\nnamespace App\\Models;\nclass User {}\n"),
    ];
    for (path, text) in files {
        let p = d.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let deps = scant(&d, &["--deps", "--depth", "2"]);
    for edge in [
        "src/graph -> src/search",
        "src/search -> src/graph",
        "pkg/api -> internal/store",
        "py/app -> py/lib",
        "web/ui -> web/core",
        "c/net -> c/util",
        "php/Http -> php/Models",
    ] {
        assert!(deps.contains(edge), "{edge} missing in\n{deps}");
    }
    for wrong in [
        "-> tests",
        "-> super",
        "-> crate",
        "src/search -> src/search",
    ] {
        assert!(!deps.contains(wrong), "{wrong} in\n{deps}");
    }
    let deep = scant(&d, &["--deps", "--depth", "6"]);
    assert!(
        deep.contains("src/main/java/com/acme/web -> src/main/java/com/acme/data"),
        "{deep}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn mcp_session() {
    let d = tree("mcp");
    let mut child = Command::new(env!("CARGO_BIN_EXE_scant"))
        .arg("--mcp")
        .current_dir(&d)
        .env("SCANT_NO_CACHE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"callers","arguments":{"name":"parse_input"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search","arguments":{"pattern":"parse_input","fixed":true}}}"#,
    ];
    child
        .stdin
        .take()
        .unwrap()
        .write_all((input.join("\n") + "\n").as_bytes())
        .unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout)
        .unwrap()
        .replace("\\\\", "/");
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert!(lines[1]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("helper"));
    assert!(lines[2]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("core/lib.rs"));
    let _ = fs::remove_dir_all(&d);
}

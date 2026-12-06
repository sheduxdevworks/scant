//! Definitions and calls in one file, from its tree-sitter tags query.

use super::lang::{self, Lang};
use std::cell::RefCell;
use std::ops::Range;
use std::path::Path;
use tree_sitter::{Parser, QueryCursor, StreamingIterator};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Def,
    Call,
    Ref,
}

#[derive(Clone, Debug)]
pub struct Tag {
    pub role: Role,
    /// What the grammar calls it: function, method, class, module, call ...
    pub kind: String,
    pub name: String,
    pub line: usize,
    /// Bytes of the whole definition or call.
    pub span: Range<usize>,
    /// Byte where the name starts.
    pub name_at: usize,
}

/// Everything found in one file.
pub struct FileTags {
    pub lang: &'static str,
    pub tags: Vec<Tag>,
}

impl FileTags {
    pub fn defs(&self) -> impl Iterator<Item = &Tag> {
        self.tags.iter().filter(|t| t.role == Role::Def)
    }

    pub fn calls(&self) -> impl Iterator<Item = &Tag> {
        self.tags.iter().filter(|t| t.role == Role::Call)
    }

    /// The innermost definition around a byte position.
    pub fn enclosing(&self, at: usize) -> Option<&Tag> {
        self.defs()
            .filter(|d| d.span.start <= at && at < d.span.end)
            .min_by_key(|d| d.span.end - d.span.start)
    }
}

thread_local! {
    static PARSER: RefCell<Parser> = RefCell::new(Parser::new());
}

/// Parses a file. None when its language is not supported or it does not parse.
pub fn of(path: &Path, data: &[u8]) -> Option<FileTags> {
    let lang = lang::for_path(path)?;
    let tree = PARSER.with(|p| {
        let mut p = p.borrow_mut();
        p.set_language(&lang.language).ok()?;
        p.parse(data, None)
    })?;
    Some(FileTags {
        lang: lang.name,
        tags: collect(lang, &tree, data),
    })
}

fn collect(lang: &Lang, tree: &tree_sitter::Tree, data: &[u8]) -> Vec<Tag> {
    let names = lang.query.capture_names();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&lang.query, tree.root_node(), data);
    let mut out = Vec::new();
    while let Some(m) = matches.next() {
        let mut name = None;
        let mut role = None;
        for c in m.captures {
            let cap = names[c.index as usize];
            if cap == "name" {
                name = Some(c.node);
            } else if let Some(kind) = cap.strip_prefix("definition.") {
                role = Some((Role::Def, kind, c.node));
            } else if let Some(kind) = cap.strip_prefix("reference.") {
                let r = if kind == "call" || kind == "send" {
                    Role::Call
                } else {
                    Role::Ref
                };
                role = Some((r, kind, c.node));
            }
        }
        let (Some(n), Some((role, kind, mut node))) = (name, role) else {
            continue;
        };
        // C and C++ tag only the declarator of a function. Its definition,
        // body included, is the node above.
        while role == Role::Def && node.kind().contains("declarator") {
            match node.parent() {
                Some(p) => node = p,
                None => break,
            }
        }
        let Ok(text) = n.utf8_text(data) else {
            continue;
        };
        out.push(Tag {
            role,
            kind: kind.to_string(),
            name: text.to_string(),
            line: n.start_position().row + 1,
            span: node.byte_range(),
            name_at: n.start_byte(),
        });
    }
    // A name can be tagged twice: by two patterns, or (in Ruby, where a bare
    // word may be a call) as the name of a definition and as a call.
    let def_names: std::collections::HashSet<usize> = out
        .iter()
        .filter(|t| t.role == Role::Def)
        .map(|t| t.name_at)
        .collect();
    out.retain(|t| t.role == Role::Def || !def_names.contains(&t.name_at));
    out.sort_by(|a, b| {
        (a.name_at, a.role as u8, b.span.len()).cmp(&(b.name_at, b.role as u8, a.span.len()))
    });
    out.dedup_by(|a, b| a.role == b.role && a.name_at == b.name_at);
    out.sort_by_key(|t| (t.span.start, t.name_at));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(file: &str, src: &str) -> FileTags {
        of(Path::new(file), src.as_bytes()).unwrap()
    }

    #[test]
    fn rust_defs_and_calls_with_callers() {
        let t = tags("a.rs", "fn helper() {}\nfn main() {\n    helper();\n}\n");
        let defs: Vec<_> = t.defs().map(|d| d.name.as_str()).collect();
        assert_eq!(defs, ["helper", "main"]);
        let call = t.calls().find(|c| c.name == "helper").unwrap();
        assert_eq!(call.line, 3);
        assert_eq!(t.enclosing(call.span.start).unwrap().name, "main");
    }

    #[test]
    fn every_language_finds_method_calls() {
        let cases = [
            (
                "a.rs",
                "fn main() {\n    let x = A;\n    x.helper();\n    A::other();\n}\n",
            ),
            ("a.py", "def main():\n    x.helper()\n    A.other()\n"),
            ("a.js", "function main() { x.helper(); A.other(); }\n"),
            ("a.ts", "function main(): void { x.helper(); A.other(); }\n"),
            ("a.tsx", "function main() { x.helper(); A.other(); }\n"),
            ("a.go", "package a\nfunc main() { x.helper(); a.other() }\n"),
            (
                "A.java",
                "class A { void main() { x.helper(); A.other(); } }\n",
            ),
            (
                "a.c",
                "int main(void) { x->helper(); s.other(); return 0; }\n",
            ),
            (
                "a.cpp",
                "int main() { x->helper(); A::other(); return 0; }\n",
            ),
            (
                "a.cs",
                "class A { void main() { x.helper(); A.other(); } }\n",
            ),
            ("a.rb", "def main\n  x.helper\n  A.other()\nend\n"),
            (
                "a.php",
                "<?php\nfunction main() { $x->helper(); A::other(); }\n",
            ),
        ];
        let mut missing = Vec::new();
        for (file, src) in cases {
            let t = tags(file, src);
            for name in ["helper", "other"] {
                let found = t.calls().any(|c| {
                    c.name == name && t.enclosing(c.span.start).is_some_and(|d| d.name == "main")
                });
                if !found {
                    missing.push(format!("{file} {name}: {:?}", t.tags));
                }
            }
        }
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }

    #[test]
    fn every_language_finds_a_function_and_a_call() {
        let cases = [
            (
                "a.py",
                "def helper():\n    pass\n\ndef main():\n    helper()\n",
            ),
            (
                "a.js",
                "function helper() {}\nfunction main() { helper(); }\n",
            ),
            (
                "a.ts",
                "function helper(): void {}\nfunction main(): void { helper(); }\n",
            ),
            (
                "a.tsx",
                "function helper() {}\nfunction main() { helper(); }\n",
            ),
            (
                "a.go",
                "package a\nfunc helper() {}\nfunc main() { helper() }\n",
            ),
            (
                "A.java",
                "class A { void helper() {} void main() { helper(); } }\n",
            ),
            (
                "a.c",
                "void helper(void) {}\nint main(void) { helper(); return 0; }\n",
            ),
            (
                "a.cpp",
                "void helper() {}\nint main() { helper(); return 0; }\n",
            ),
            (
                "a.cs",
                "class A { void helper() {} void main() { helper(); } }\n",
            ),
            ("a.rb", "def helper\nend\ndef main\n  helper()\nend\n"),
            (
                "a.php",
                "<?php\nfunction helper() {}\nfunction main() { helper(); }\n",
            ),
        ];
        for (file, src) in cases {
            let t = tags(file, src);
            assert!(
                t.defs().any(|d| d.name == "helper"),
                "{file}: no def, {:?}",
                t.tags
            );
            let call = t.calls().find(|c| c.name == "helper");
            let call = call.unwrap_or_else(|| panic!("{file}: no call, {:?}", t.tags));
            assert_eq!(
                t.enclosing(call.span.start).map(|d| d.name.as_str()),
                Some("main"),
                "{file} {:?}",
                t.tags
            );
        }
    }
}

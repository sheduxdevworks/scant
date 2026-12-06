//! The languages scant parses, by file extension. Each has a tree-sitter
//! grammar and the tags query its grammar ships (the one GitHub code
//! navigation uses), plus a call query where the shipped one finds no calls.

use std::path::Path;
use std::sync::OnceLock;
use tree_sitter::{Language, Query};

pub struct Lang {
    pub name: &'static str,
    pub language: Language,
    pub query: Query,
    /// Lines that import another module or file.
    pub imports: regex::Regex,
}

const TS_CALLS: &str = r#"
(call_expression function: [(identifier) @name (member_expression property: (property_identifier) @name)]) @reference.call
(new_expression constructor: (identifier) @name) @reference.call
"#;
const PHP_CALLS: &str = r#"
(function_call_expression function: [(name) @name (qualified_name (name) @name)]) @reference.call
(member_call_expression name: (name) @name) @reference.call
(scoped_call_expression name: (name) @name) @reference.call
"#;
/// Marker: the JavaScript tags plus TS_CALLS.
const TS_EXTRA: &str = "typescript";
const RUST_CALLS: &str = r#"
(call_expression function: (scoped_identifier name: (identifier) @name)) @reference.call
(call_expression function: (generic_function function: [(identifier) @name (scoped_identifier name: (identifier) @name) (field_expression field: (field_identifier) @name)])) @reference.call
(macro_invocation macro: (identifier) @name) @reference.call
"#;
const C_CALLS: &str = r#"
(call_expression function: [(identifier) @name (field_expression field: (field_identifier) @name)]) @reference.call
"#;
const CPP_CALLS: &str = r#"
(call_expression function: [(identifier) @name (field_expression field: (field_identifier) @name) (qualified_identifier name: (identifier) @name)]) @reference.call
"#;
const CS_CALLS: &str = r#"
(invocation_expression function: [(identifier) @name (member_access_expression name: (identifier) @name)]) @reference.call
(object_creation_expression type: (identifier) @name) @reference.call
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Id {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Go,
    Java,
    C,
    Cpp,
    CSharp,
    Ruby,
    Php,
}

const ALL: [Id; 12] = [
    Id::Rust,
    Id::Python,
    Id::JavaScript,
    Id::TypeScript,
    Id::Tsx,
    Id::Go,
    Id::Java,
    Id::C,
    Id::Cpp,
    Id::CSharp,
    Id::Ruby,
    Id::Php,
];

fn id_for(path: &Path) -> Option<Id> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => Id::Rust,
        "py" | "pyi" => Id::Python,
        "js" | "mjs" | "cjs" | "jsx" => Id::JavaScript,
        "ts" | "mts" | "cts" => Id::TypeScript,
        "tsx" => Id::Tsx,
        "go" => Id::Go,
        "java" => Id::Java,
        "c" | "h" => Id::C,
        "cc" | "cpp" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" => Id::Cpp,
        "cs" => Id::CSharp,
        "rb" => Id::Ruby,
        "php" => Id::Php,
        _ => return None,
    })
}

fn build(id: Id) -> Lang {
    let (name, language, tags, extra, imports): (&str, Language, &str, &str, &str) = match id {
        Id::Rust => (
            "rust",
            tree_sitter_rust::LANGUAGE.into(),
            tree_sitter_rust::TAGS_QUERY,
            RUST_CALLS,
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:use|extern crate)\s+([\w:]+)|mod\s+(?P<sub>\w+)\s*;)",
        ),
        Id::Python => (
            "python",
            tree_sitter_python::LANGUAGE.into(),
            tree_sitter_python::TAGS_QUERY,
            "",
            r"^\s*(?:from\s+([\w.]+)\s+import|import\s+([\w.]+))",
        ),
        Id::JavaScript => (
            "javascript",
            tree_sitter_javascript::LANGUAGE.into(),
            tree_sitter_javascript::TAGS_QUERY,
            "",
            r#"(?:^\s*import\b[^'"]*|require\(\s*)['"]([^'"]+)['"]"#,
        ),
        Id::TypeScript => (
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            tree_sitter_typescript::TAGS_QUERY,
            TS_EXTRA,
            r#"(?:^\s*(?:import|export)\b[^'"]*from\s*|require\(\s*|^\s*import\s+)['"]([^'"]+)['"]"#,
        ),
        Id::Tsx => (
            "tsx",
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            tree_sitter_typescript::TAGS_QUERY,
            TS_EXTRA,
            r#"(?:^\s*(?:import|export)\b[^'"]*from\s*|require\(\s*|^\s*import\s+)['"]([^'"]+)['"]"#,
        ),
        Id::Go => (
            "go",
            tree_sitter_go::LANGUAGE.into(),
            tree_sitter_go::TAGS_QUERY,
            "",
            r#"^\s*(?:import\s+)?(?:\w+\s+)?"([\w./-]+)"\s*$"#,
        ),
        Id::Java => (
            "java",
            tree_sitter_java::LANGUAGE.into(),
            tree_sitter_java::TAGS_QUERY,
            "",
            r"^\s*import\s+(?:static\s+)?([\w.]+)",
        ),
        Id::C => (
            "c",
            tree_sitter_c::LANGUAGE.into(),
            tree_sitter_c::TAGS_QUERY,
            C_CALLS,
            r#"^\s*#\s*include\s*[<"]([^>"]+)[>"]"#,
        ),
        Id::Cpp => (
            "cpp",
            tree_sitter_cpp::LANGUAGE.into(),
            tree_sitter_cpp::TAGS_QUERY,
            CPP_CALLS,
            r#"^\s*#\s*include\s*[<"]([^>"]+)[>"]"#,
        ),
        Id::CSharp => (
            "csharp",
            tree_sitter_c_sharp::LANGUAGE.into(),
            tree_sitter_c_sharp::TAGS_QUERY,
            CS_CALLS,
            r"^\s*using\s+(?:static\s+)?([\w.]+)\s*;",
        ),
        Id::Ruby => (
            "ruby",
            tree_sitter_ruby::LANGUAGE.into(),
            tree_sitter_ruby::TAGS_QUERY,
            "",
            r#"^\s*require(?:_relative)?\s*\(?\s*['"]([^'"]+)['"]"#,
        ),
        Id::Php => (
            "php",
            tree_sitter_php::LANGUAGE_PHP.into(),
            tree_sitter_php::TAGS_QUERY,
            PHP_CALLS,
            r#"^\s*(?:use\s+([\w\\]+)|(?:require|include)(?:_once)?\s*\(?\s*['"]([^'"]+)['"])"#,
        ),
    };
    // TypeScript ships only the tags it adds to JavaScript, so it gets both.
    let ts_extra;
    let extra = if extra == TS_EXTRA {
        ts_extra = format!("{}\n{TS_CALLS}", tree_sitter_javascript::TAGS_QUERY);
        ts_extra.as_str()
    } else {
        extra
    };
    let source = format!("{tags}\n{extra}");
    let query = Query::new(&language, &source).unwrap_or_else(|e| panic!("{name} tags query: {e}"));
    let imports = regex::RegexBuilder::new(imports)
        .multi_line(true)
        .build()
        .unwrap_or_else(|e| panic!("{name} import pattern: {e}"));
    Lang {
        name,
        language,
        query,
        imports,
    }
}

static LANGS: [OnceLock<Lang>; 12] = [const { OnceLock::new() }; 12];

/// The language of a file, by extension. Grammars and queries are set up on
/// first use, so a search that never parses pays nothing.
pub fn for_path(path: &Path) -> Option<&'static Lang> {
    let id = id_for(path)?;
    let i = ALL.iter().position(|&a| a == id)?;
    Some(LANGS[i].get_or_init(|| build(id)))
}

/// Names of every supported language, for help text and docs.
pub fn names() -> Vec<&'static str> {
    [
        "rust",
        "python",
        "javascript",
        "typescript",
        "tsx",
        "go",
        "java",
        "c",
        "cpp",
        "csharp",
        "ruby",
        "php",
    ]
    .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_query_and_pattern_compiles() {
        for id in ALL {
            let l = build(id);
            assert!(l.query.capture_names().contains(&"name"), "{}", l.name);
        }
        assert_eq!(names().len(), ALL.len());
    }
}

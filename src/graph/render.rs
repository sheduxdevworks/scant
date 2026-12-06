//! Graph output: plain text edges, Mermaid, Graphviz dot, JSON and a single
//! self-contained HTML page that draws the graph with no network access.

use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Text,
    Mermaid,
    Dot,
    Json,
    Html,
}

impl Format {
    pub fn parse(s: &str) -> Result<Format, String> {
        Ok(match s {
            "text" => Format::Text,
            "mermaid" => Format::Mermaid,
            "dot" => Format::Dot,
            "json" => Format::Json,
            "html" => Format::Html,
            other => {
                return Err(format!(
                    "unknown format {other}, use text, mermaid, dot, json or html"
                ))
            }
        })
    }
}

/// A directed graph with labelled nodes. Node ids are their labels.
#[derive(Default)]
pub struct Graph {
    /// Label and where the node is defined, when known.
    pub nodes: BTreeMap<String, String>,
    pub edges: Vec<(String, String, usize)>,
}

impl Graph {
    pub fn node(&mut self, name: &str, at: &str) {
        let slot = self.nodes.entry(name.to_string()).or_default();
        if slot.is_empty() {
            *slot = at.to_string();
        }
    }

    /// Adds an edge, or bumps its weight when it is already there.
    pub fn edge(&mut self, from: &str, to: &str) {
        self.node(from, "");
        self.node(to, "");
        match self.edges.iter_mut().find(|e| e.0 == from && e.1 == to) {
            Some(e) => e.2 += 1,
            None => self.edges.push((from.to_string(), to.to_string(), 1)),
        }
    }
}

fn esc_json(s: &str) -> String {
    serde_json::Value::String(s.to_string()).to_string()
}

fn esc_label(s: &str) -> String {
    s.replace('"', "'")
}

pub fn render(g: &Graph, format: Format, title: &str) -> String {
    let ids: BTreeMap<&str, usize> = g
        .nodes
        .keys()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let mut out = String::new();
    match format {
        Format::Text => {
            for (a, b, n) in &g.edges {
                let times = if *n > 1 {
                    format!("  x{n}")
                } else {
                    String::new()
                };
                let _ = writeln!(out, "{a} -> {b}{times}");
            }
            if g.edges.is_empty() {
                out.push_str("no edges\n");
            }
        }
        Format::Mermaid => {
            out.push_str("graph LR\n");
            for (name, i) in &ids {
                let _ = writeln!(out, "  n{i}[\"{}\"]", esc_label(name));
            }
            for (a, b, _) in &g.edges {
                let _ = writeln!(out, "  n{} --> n{}", ids[a.as_str()], ids[b.as_str()]);
            }
        }
        Format::Dot => {
            out.push_str(
                "digraph scant {\n  rankdir=LR;\n  node [shape=box, fontname=\"monospace\"];\n",
            );
            for (a, b, n) in &g.edges {
                let _ = writeln!(
                    out,
                    "  \"{}\" -> \"{}\" [weight={n}];",
                    esc_label(a),
                    esc_label(b)
                );
            }
            out.push_str("}\n");
        }
        Format::Json => out = json(g),
        Format::Html => {
            // A name like </script> must not end the script block.
            let data = json(g).replace("</", "<\\/");
            out = HTML
                .replace("__TITLE__", &html_escape(title))
                .replace("__DATA__", &data);
        }
    }
    out
}

fn json(g: &Graph) -> String {
    let nodes: Vec<String> = g
        .nodes
        .iter()
        .map(|(n, at)| format!("{{\"id\":{},\"at\":{}}}", esc_json(n), esc_json(at)))
        .collect();
    let edges: Vec<String> = g
        .edges
        .iter()
        .map(|(a, b, n)| {
            format!(
                "{{\"from\":{},\"to\":{},\"count\":{n}}}",
                esc_json(a),
                esc_json(b)
            )
        })
        .collect();
    format!(
        "{{\"nodes\":[{}],\"edges\":[{}]}}\n",
        nodes.join(","),
        edges.join(",")
    )
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

const HTML: &str = include_str!("graph.html");

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Graph {
        let mut g = Graph::default();
        g.edge("main", "helper");
        g.edge("main", "helper");
        g.edge("helper", "log");
        g
    }

    #[test]
    fn formats() {
        let g = sample();
        assert_eq!(
            render(&g, Format::Text, ""),
            "main -> helper  x2\nhelper -> log\n"
        );
        assert!(render(&g, Format::Mermaid, "").contains("-->"));
        assert!(render(&g, Format::Dot, "").starts_with("digraph"));
        let j: serde_json::Value = serde_json::from_str(&render(&g, Format::Json, "")).unwrap();
        assert_eq!(j["edges"].as_array().unwrap().len(), 2);
        let h = render(&g, Format::Html, "<x>");
        assert!(h.contains("&lt;x&gt;") && h.contains("\"helper\"") && !h.contains("__DATA__"));
    }
}

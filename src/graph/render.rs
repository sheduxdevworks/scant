//! Graph output: plain text edges, Mermaid, Graphviz dot, JSON and a single
//! self-contained HTML page that draws the graph with no network access.

use std::collections::{BTreeMap, HashMap, HashSet};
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
    nodes: BTreeMap<String, String>,
    edges: Vec<(String, String, usize)>,
    /// Where each edge is in edges, so adding one is not a linear search.
    index: HashMap<(String, String), usize>,
}

impl Graph {
    pub fn node(&mut self, name: &str, at: &str) {
        let slot = self.nodes.entry(name.to_string()).or_default();
        if slot.is_empty() {
            *slot = at.to_string();
        }
    }

    /// Where NODE is defined, when that is known.
    pub fn at(&self, node: &str) -> Option<&str> {
        self.nodes
            .get(node)
            .map(String::as_str)
            .filter(|at| !at.is_empty())
    }

    /// Edges as (from, to, count), in the order they were first added.
    pub fn edges(&self) -> impl Iterator<Item = (&str, &str, usize)> {
        self.edges
            .iter()
            .map(|(a, b, n)| (a.as_str(), b.as_str(), *n))
    }

    /// Drops edges to names with no known definition (library methods,
    /// builtins), then nodes left with no edge. KEEP always stays.
    pub fn prune_undefined(&mut self, keep: &str) {
        let defined: HashSet<String> = self
            .nodes
            .iter()
            .filter(|(n, at)| *n == keep || !at.is_empty())
            .map(|(n, _)| n.clone())
            .collect();
        self.retain_edges(|e| defined.contains(&e.1));
        let linked: HashSet<&str> = self
            .edges
            .iter()
            .flat_map(|e| [e.0.as_str(), e.1.as_str()])
            .chain([keep])
            .collect();
        let linked: HashSet<String> = linked.into_iter().map(String::from).collect();
        self.nodes.retain(|n, _| linked.contains(n));
    }

    /// Keeps only the edges KEEP accepts.
    fn retain_edges(&mut self, keep: impl Fn(&(String, String, usize)) -> bool) {
        self.edges.retain(keep);
        self.index = self
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| ((e.0.clone(), e.1.clone()), i))
            .collect();
    }

    /// Adds an edge, or bumps its weight when it is already there.
    pub fn edge(&mut self, from: &str, to: &str) {
        self.node(from, "");
        self.node(to, "");
        let key = (from.to_string(), to.to_string());
        match self.index.get(&key) {
            Some(&i) => self.edges[i].2 += 1,
            None => {
                self.index.insert(key, self.edges.len());
                self.edges.push((from.to_string(), to.to_string(), 1));
            }
        }
    }
}

fn esc_json(s: &str) -> String {
    serde_json::Value::String(s.to_string()).to_string()
}

fn esc_label(s: &str) -> String {
    s.replace('"', "'")
}

impl Graph {
    /// Prints the graph in FORMAT.
    pub fn render(&self, format: Format, title: &str) -> String {
        let g = self;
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
            Format::Json => out = g.json(),
            Format::Html => {
                // A name like </script> must not end the script block.
                let data = g.json().replace("</", "<\\/");
                out = HTML
                    .replace("__TITLE__", &html_escape(title))
                    .replace("__DATA__", &data);
            }
        }
        out
    }

    fn json(&self) -> String {
        let g = self;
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
            g.render(Format::Text, ""),
            "main -> helper  x2\nhelper -> log\n"
        );
        assert!(g.render(Format::Mermaid, "").contains("-->"));
        assert!(g.render(Format::Dot, "").starts_with("digraph"));
        let j: serde_json::Value = serde_json::from_str(&g.render(Format::Json, "")).unwrap();
        assert_eq!(j["edges"].as_array().unwrap().len(), 2);
        let h = g.render(Format::Html, "<x>");
        assert!(h.contains("&lt;x&gt;") && h.contains("\"helper\"") && !h.contains("__DATA__"));
    }
}

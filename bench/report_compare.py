#!/usr/bin/env python3
"""Merge bench/results-compare/*.json (and per tool parts in bench/tmp) into docs/comparison-bench.md."""
import glob, json, os

ORDER = ["scant (daemon)", "scant (cache)", "scant (no index)", "ripgrep", "ugrep", "The Silver Searcher (ag)", "platinum searcher (pt)", "sift", "git grep (no index)", "GNU grep", "ack", "qgrep", "codesearch (csearch)", "tgrep (Microsoft)", "fast-grep (fgr)", "zoekt", "fastripgrep (frg)", "hypergrep", "ix (no shard)"]

def load():
    corpora = {}
    for p in sorted(glob.glob("bench/results-compare/*.json")):
        m = json.load(open(p))
        corpora[m["corpus"]] = m
    return corpora

def cell(rows, tool, q, key):
    r = next((x for x in rows if x["tool"] == tool and x["query"] == q), None)
    if r is None: return "n/a"
    if r[key] is None: return "timeout"
    return f'{r[key]:,.1f}' if key == "ms" else f'{r[key]:,}'

def section(name, m):
    rows = m["rows"]
    queries = []
    for r in rows:
        if r["query"] not in queries: queries.append(r["query"])
    tools = [t for t in ORDER if any(r["tool"] == t for r in rows) or t in m.get("builds", {}) or t in m.get("notes", {})]
    md = [f"## {name}\n", f"{m['files']:,} files, {m['source_mb']:,.0f} MB. Median of {m['runs']} warm runs.\n"]
    md.append("### Index cost\n\n| Tool | Build time | Index size | Index as share of source |\n|---|---|---|---|")
    for t in tools:
        b = m.get("builds", {}).get(t)
        note = m.get("notes", {}).get(t)
        if note:
            md.append(f"| {t} | {note} | | |")
        elif b and b.get("build_s") is not None:
            md.append(f"| {t} | {b['build_s']} s | {b['index_mb']:,.0f} MB | {100 * b['index_mb'] / m['source_mb']:.1f} percent |")
        else:
            md.append(f"| {t} | no index | | |")
    for key, title in (("ms", "Search time in milliseconds"), ("tokens", "Output in estimated tokens (bytes / 4)")):
        md.append(f"\n### {title}\n\n| Query | " + " | ".join(tools) + " |\n|---|" + "---|" * len(tools))
        for q in queries:
            md.append(f"| {q} | " + " | ".join(cell(rows, t, q, key) for t in tools) + " |")
    return "\n".join(md) + "\n"

def main():
    corpora = load()
    head = open("bench/compare-notes.md").read() if os.path.exists("bench/compare-notes.md") else ""
    out = ["# Benchmark against other code search tools\n", head]
    for name, m in corpora.items():
        out.append(section(name, m))
    open("docs/comparison-bench.md", "w").write("\n".join(out))

if __name__ == "__main__":
    main()

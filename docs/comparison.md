# Compared with other tools

This page says where scant is better, where it is the same, and where another tool is the right choice. Numbers marked measured come from [Benchmarks](benchmarks.md). Everything about other tools comes from their own documentation and was not measured here.

## ripgrep

| | ripgrep | scant |
|---|---|---|
| Speed, no index (measured) | 265 ms on a 2.8 GB tree | 255 ms. The same engine, so about equal |
| Speed with index and daemon (measured) | no index mode | 3 to 51 ms on the same tree |
| Output size on a broad query (measured) | 1,312,505 tokens | 638 tokens |
| Output control | prints everything | caps, budget, ranking, footer |
| PCRE2, multiline, replace, context lines, compressed files, JSON output | yes | no |
| Agent skill included | no | yes, inside the binary |

Choose ripgrep when you need its extra features or when you search a small tree once. Choose scant when the reader is a model, or when you search a big tree repeatedly.

## grep

GNU grep was about 12 to 15 times slower than both on the 2.8 GB tree (3.2 to 3.9 seconds, measured) and prints everything. There is no reason to use it for code search on a large tree.

## Indexed code search tools

These tools use a trigram or similar index to speed up search. The facts below are from their public documentation. None were benchmarked for this page, so there are no speed claims against them.

| Tool | What it says it does |
|---|---|
| microsoft/tgrep | Rust, trigram index, serve daemon. Reports large speedups on big repositories and a loss to ripgrep on one Kubernetes run |
| hypergrep | Rust, trigram index, daemon, symbol and call graph output, aimed at agents |
| fast-grep-rust | Rust, trigram postings with Roaring bitmaps and memory mapping |
| fff | Rust, resident process, file watcher, frecency ranking, MCP server |
| Zoekt, Sourcegraph | Go, trigram index with content stored, shards about three times the corpus size |

## What is actually different about scant

1. **The output is designed for a context window.** Budget in tokens, definition first ranking, trimmed lines, a footer that tells the agent what to do next.
2. **The index is small.** No content, no positions. 3 to 5 percent of source size, against about 3x for Zoekt.
3. **The index cannot hide a match.** Changed, new, unreadable and very recent files are always scanned, and the daemon reconciles with the disk at start. There is a test for edits made while no daemon ran.
4. **Install is one command, on every platform.** Static binaries for Linux, macOS and Windows, checksum verified. The agent skill is inside the binary.
5. **It degrades safely.** No daemon means the index file alone, no index means a normal search, a lost watcher event means a normal search.

## Honest weak points

* Version 0.x. Flags may change.
* Fewer search features than ripgrep.
* The daemon is per root, and uses a file watcher, which has OS limits on very large trees.
* On a small tree there is nothing to gain over ripgrep except the output rules.

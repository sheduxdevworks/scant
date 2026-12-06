# Compared with other tools

This page says where scant is better, where it is the same, and where another tool is the right choice. Numbers marked measured come from [Benchmarks](benchmarks.md). Everything about other tools comes from their own documentation and was not measured here.

## ripgrep

| | ripgrep | scant |
|---|---|---|
| Speed on a 2.8 GB tree, first search (measured) | 288 to 325 ms | 9.3 to 80 ms for queries that fill the output, 296 ms for a query with no match, a tie |
| Speed on the same tree, later searches with no setup (measured) | the same, 288 to 325 ms | 9.6 to 58 ms with the automatic cache |
| Speed with index and daemon (measured) | no index mode | 3.3 to 40 ms on the same tree |
| Output size on a broad query (measured) | 980,610 tokens | 601 tokens |
| Output control | prints everything | caps, budget, ranking, footer |
| PCRE2 style lookaround (`-P`), multiline (`-U`), replace (`-r`), context lines, JSON output | yes | yes |
| Compressed files (`-z`), encodings, preprocessors | yes | no |
| Agent skill included | no | yes, inside the binary |

Choose ripgrep when you need its extra features or when you search a small tree once. Choose scant when the reader is a model, or when you search a big tree repeatedly.

## grep

GNU grep was about 12 to 15 times slower than both on the 2.8 GB tree (3.2 to 3.9 seconds, measured) and prints everything. There is no reason to use it for code search on a large tree.

## Indexed code search tools

These tools use a trigram or similar index. They were installed and measured on the same two folders as scant. Full tables, method and caveats are in [Benchmark against other code search tools](comparison-bench.md).

On the 2.8 GB, 155k file cargo registry.

| Tool | Index build | Index size | Typical search | Notes |
|---|---|---|---|---|
| scant with daemon | 11 s | 99 MB (3.1 percent) | 4.3 to 49 ms | daemon was running |
| scant, automatic cache | 1.2 s, in the background | 57 MB (1.8 percent) | 9.2 to 59 ms | no daemon, no setup step |
| qgrep | 4.5 s | 483 MB (15 percent) | 23 to 69 ms | no daemon needed, stores compressed contents |
| codesearch (csearch) | 15 s | 234 MB (8 percent) | 4 to 388 ms | no daemon needed |
| microsoft/tgrep | 23 s | 1,441 MB (50 percent) | 84 to 332 ms | its serve mode was not started |
| fast-grep (fgr) | 137 s | 6,419 MB (224 percent) | 254 to 361 ms | its daemon was not started |
| ix | no shard built | none | 2.7 to 3.3 s | plain scan here |
| zoekt | | | | produced no result within the memory and time limits |
| fastripgrep (frg) | killed at 6 GB memory | | | may finish with more memory |
| hypergrep | killed at 6 GB memory | | | may finish with more memory |

Tools without an index on the same tree. ugrep 448 to 497 ms, platinum searcher 510 to 590 ms, sift 470 to 865 ms, The Silver Searcher 0.96 to 1.3 s, git grep 0.94 to 4.3 s, GNU grep 3.2 to 3.9 s, ack 7.8 to 9.2 s. ripgrep is the fastest of them at 275 to 306 ms.

What this shows. qgrep is the strongest rival. It needs no daemon and answers in 23 to 69 ms. scant with no daemon and no setup answers in 9.2 to 59 ms, faster than qgrep on four of the six queries and slower on the rare literal (40 ms against 29 ms) and the query with no match (59 ms against 23 ms), with a cache eight times smaller. With its daemon scant answers in 4.3 to 49 ms. The scant rows were measured on a busier desktop than the qgrep row, see the notes in the full tables. Against the others scant has the smallest index by a wide margin and the shortest searches, but part of the search gap is the daemon, because the others were not run in their resident modes. The index size and build time numbers do not depend on that. Their output on a broad query is the full match list (about 940,000 to 990,000 tokens for the broadest query), scant prints about 570.

On the 47 MB Rust standard library, tgrep (4 to 10 ms) and fgr (7 to 9 ms) are close to scant with the daemon (2 to 6 ms), and they all beat ripgrep (10 to 14 ms). On a small tree the index tools differ by a few milliseconds and the output size is the bigger difference.

Descriptions from each project's own documentation.

| Tool | What it says it does |
|---|---|
| microsoft/tgrep | Rust, trigram index, serve daemon |
| hypergrep | Rust, trigram index, daemon, symbol and call graph output, aimed at agents |
| fast-grep-rust | Rust, sparse n-gram index, delta updates, daemon, integration guides for agents |
| fastripgrep | Rust, sparse n-gram index, agent mode with JSON output |
| ix | Rust, sparse trigram index, ixd service |
| Zoekt, Sourcegraph | Go, trigram index with content stored, shards about three times the corpus size |

## What is actually different about scant

1. **The output is designed for a context window.** Budget in tokens, definition first ranking, trimmed lines, a footer that tells the agent what to do next.
2. **The index is small.** No content, no positions. 3.4 percent of source on the 2.8 GB tree, measured, against 50 percent for tgrep and 224 percent for fgr in the same test. Zoekt is documented at about 3x.
3. **The index cannot hide a match.** Changed, new, unreadable and very recent files are always scanned, and the daemon reconciles with the disk at start. There is a test for edits made while no daemon ran.
4. **Install is one command, on every platform.** Static binaries for Linux, macOS and Windows, checksum verified. The agent skill is inside the binary.
5. **It degrades safely.** No daemon means the index file alone, no index means a normal search, a lost watcher event means a normal search.

## Honest weak points

* Version 0.x. Flags may change. Changes that break a flag are listed in the changelog and only happen in a minor version until 1.0.
* ripgrep still has more options. Searching inside compressed files, other text encodings and preprocessors are missing in scant. Everything an agent normally needs is there.
* The daemon is per root. If the OS file watcher is not available or its limit is hit, the daemon does not stop. It compares the disk with the index every 14 seconds instead, so a very fresh edit can wait that long, and files modified in the last 2 seconds are always searched directly.
* On a small tree there is nothing to gain over ripgrep except the output rules.

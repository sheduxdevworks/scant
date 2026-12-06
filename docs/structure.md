# Code structure

scant answers questions about how code fits together, with no setup step and no graph to build or keep fresh.

| Command | Answers |
|---|---|
| `scant --def NAME` | Where NAME is defined, with the line |
| `scant --callers NAME` | Who calls NAME, grouped by calling function |
| `scant --callees NAME` | What NAME calls, and where each callee is defined |
| `scant --outline FILE` | The definitions in one file, nested |
| `scant --impact NAME` | Everything that calls NAME, directly or through others, up to `--depth` |
| `scant --graph NAME` | The call graph around NAME, callers and callees |
| `scant --deps` | Import dependencies between modules (folders cut to `--depth`) |
| `scant --map` | A first look at an unknown tree, with modules, size, languages and who uses whom |

Each takes an optional path, as in `scant --callers parse src/`. `--depth N` sets how many levels `--impact` and `--graph` follow (default 2), and how deep folders count as modules for `--deps` and `--map`. Output is capped like a search, so `-b` raises the budget.

## Graphs to look at

`--graph`, `--impact` and `--deps` take `--format text|mermaid|dot|json|html`.

```sh
scant --graph handle_request --format html > graph.html   # one file, opens offline
scant --deps --format mermaid                              # paste into a Markdown file
scant --graph handle_request --format dot | dot -Tsvg > g.svg
```

The HTML page has the graph data inline and draws it with a few lines of script. It loads nothing from the network. Hovering a node shows where it is defined.

## Languages

Rust, Python, JavaScript, TypeScript, TSX, Go, Java, C, C++, C#, Ruby and PHP. Each is parsed with its tree-sitter grammar and the tags query that ships with it, the same one GitHub code navigation uses. Where a grammar's query finds no calls (TypeScript, C, C++, C#, PHP, and Rust calls through a path such as `String::from`), scant adds a small call query of its own.

## How it works

Nothing is precomputed. For `--callers parse`, a normal scant search finds the files that contain the word `parse`. On a big tree that search goes through the [automatic cache](cache.md) or the index, so it reads only files that can contain the word. Only those files are parsed, in parallel, and dropped right after. Edits are therefore always seen, there is no graph that can go stale, and memory stays near what the parsed files need.

Names are matched by text. Two functions with the same name in different modules are both reported by `--def` and `--callers`. `--callees` places each callee at the definition nearest the caller, the same file first, then the same folder and so on up.

## How imports are matched

`--deps` and `--map` match each import to a folder or file of the tree by its words, so one rule covers every language.

| Import | Matched to |
|---|---|
| `use crate::search::Query` (Rust) | `src/search`, counted from the crate's `src` |
| `use super::x`, `mod x;` (Rust) | the file or folder next to the importing one |
| `"example.com/proj/internal/store"` (Go) | `internal/store`, the end of the module path |
| `import com.acme.data.Repo` (Java) | `.../com/acme/data/Repo.java` |
| `use App\Models\User` (PHP) | `.../Models/User.php` |
| `from .models import x`, `from lib.util import y` (Python) | the module next to it, `lib/util.py` |
| `import "../core/b"` (JavaScript, TypeScript) | `../core/b.ts` |
| `#include "util/buf.h"` (C, C++) | `util/buf.h` |

When two folders match, the one nearest the importing file wins. Anything else is an outside package and keeps a short name such as `std::fs`, `react` or `github.com/x/y`. On the 2.8 GB cargo registry (150,000 files) `--deps` takes 3.2 s and `--map` 4.0 s, reading every source file on all cores.

## MCP server for agents

`scant --mcp` runs a Model Context Protocol server on stdin and stdout. It offers the tools `search`, `definition`, `callers`, `callees`, `outline`, `impact`, `graph`, `deps` and `map`, each with the same capped output as the command line.

```sh
claude mcp add scant -- scant --mcp
```

Other clients take the same command in their MCP settings, `{"command": "scant", "args": ["--mcp"]}`.

It speaks MCP 2024-11-05, 2025-03-26 and 2025-06-18 and marks every tool read only. The server answers only about the folder it was started in. A `path` or `file` outside it, given with `..`, as an absolute path or through a symlink, comes back as a tool error.

## Measured against Graphify

Graphify builds a knowledge graph of a repository with tree-sitter and answers the same kind of questions from it. It was installed with `uv tool install "graphifyy[mcp]"` and run in code only mode (`GRAPHIFY_BACKEND=none`, `graphify update`), one tool at a time inside a 6 GB memory limit, on 2026-12-07.

Rust standard library, 47 MB, on a copy so Graphify could write its `graphify-out` folder.

| | Graphify | scant |
|---|---|---|
| Setup before the first question | 95 s to build the graph | none |
| Memory to build | 1,651 MB | none |
| Disk | 396 MB (graph.json 181 MB), 8 times the source | none |
| Where is `spawn` defined | 2.2 s, 414 MB | 0.21 s, 67 MB |
| Who calls `spawn` | 2.1 s, no answer, asks to pick one of 18 definitions | 0.12 s, 59 MB, every call grouped by caller |
| What `checked_add` calls | 2.1 s, no answer, asks to pick a definition | 0.45 s, 98 MB |
| Outline of `alloc/src/vec/mod.rs` | 3.0 s, 4,065,854 bytes of output, starting with other files | 0.03 s, 12 MB, 3,520 bytes |

Times are one run each, wall clock, peak memory from the operating system. Graphify answers every question from its graph file, which it loads each time.

Cargo registry, 2.8 GB, 150,363 files. Graphify was stopped by the 6 GB memory limit after 7.8 minutes, having written 4.3 GB to `graphify-out`, so it has no numbers here. scant, with the automatic cache built, found the definitions of `block_on` in 1.4 s, its callers in 1.0 s, and the callers of `from_utf8_lossy` in 0.5 s, all under 100 MB of memory.

What Graphify has that scant does not. It can name clusters of the graph and explain documents, papers and media with a language model, it keeps a memory of earlier questions, and it disambiguates methods by class. scant has no language model and no saved graph.

## Limits

* Names are matched by text, as above. `map` in `x.map()` and a function named `map` look the same.
* On a very big tree, a name called from thousands of places makes `--impact` and `--graph` slow. `block_on` in the 2.8 GB registry took 6 s for `--impact` and 22 s for `--graph`. Each level parses at most 2,000 files, and the output says when it cut. Pass a narrower path for full answers.
* `--deps` reads import lines with a pattern per language. Imports built at run time are not seen.
* `--map` counts definitions by keyword, which is quick but approximate.
* The structure commands make the binary about 20 MB larger, almost all of it grammar tables.

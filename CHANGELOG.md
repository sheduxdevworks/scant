# Changelog

## Unreleased

* Tests. 150 random queries (literals, case, word bounds, classes, alternations, the Kelvin sign and long s letters) must give the same files through the cache and the index as through a plain scan. Method and path calls are checked in all 12 languages.

* `scant --install-hook` makes Claude Code use scant for every search. It adds a PreToolUse hook that turns away file searches with grep, rg, ag, ack or git grep, and the built-in Grep tool, and tells the agent the scant command to run instead. grep on another command's output still runs. `--uninstall-hook` removes it, and the installers take `SCANT_HOOK=1`. See docs/agents.md.

* The agent integrations (skill, MCP server, hook) moved to src/agent/.

* `--deps` and `--map` match imports to folders and files of the tree by their words. Go module paths, Java packages, PHP namespaces, Rust `crate::`, `super::` and `mod x;` now resolve, and `mod tests` blocks no longer point at a tests folder. On the 2.8 GB cargo registry `--deps` went from 589 s to 3.2 s and `--map` to 4.0 s, since adding an edge was a linear search and files are now read on all cores.

* `--callees` places a callee at the definition nearest the caller instead of the first one in path order.

* MCP. The server agrees on the protocol version (2024-11-05, 2025-03-26 or 2025-06-18), marks every tool read only, and answers an unknown tool or bad arguments with JSON-RPC error -32602 and a request without a method with -32600.

* The MCP server refuses `path` and `file` arguments outside the folder it serves. Cache folders are created owner only (0700) on Unix, and older ones are tightened on the next build.

## 0.2.0

* Code structure with no setup. `--def`, `--callers`, `--callees`, `--outline`, `--impact`, `--graph`, `--deps` and `--map` parse only the files a search finds, with tree-sitter, for Rust, Python, JavaScript, TypeScript, TSX, Go, Java, C, C++, C#, Ruby and PHP. Graphs print as text, Mermaid, dot, JSON or a single offline HTML page. `scant --mcp` serves all of it, and search, to agents over the Model Context Protocol. See docs/structure.md.

* Source layout. The search entry point and its output moved to src/search/, the index and daemon to src/index/.

* Big trees get faster with no setup. After the first search in a tree with more than 20,000 files, a short background process at low priority writes one trigram filter per file to the user cache folder (`~/.cache/scant`, `%LOCALAPPDATA%\scant` on Windows), never into the repository. Later searches skip the directory walk and read only files that can match. On the 2.8 GB cargo registry a query with no match went from 303 ms to 58 ms and a rare literal from 70 ms to 38 ms, with no index and no daemon. The first search still ties with ripgrep. Edited, new and deleted files are always seen. `--no-cache` and `SCANT_NO_CACHE=1` turn it off. See docs/cache.md.

* Case insensitive searches no longer let the index skip a file that matches through the Kelvin sign or the long s, which Unicode folds to k and s.

* Repository layout. CODE_OF_CONDUCT.md, CONTRIBUTING.md and SECURITY.md moved to .github/, DESIGN.md moved to docs/design.md, and bench/, site/ and scripts/ each have a short README.

* Searches without the index now stop once the output is full, like the daemon path. On the 2.8 GB tree broad queries went from about 300 to 400 ms to 4 to 22 ms with no index. Queries with few or no matches still read every file and tie with ripgrep. `-c`, `-l` and `--all` still scan everything.

* The daemon no longer fails when the file watcher is unavailable or at its limit. It polls the disk every 14 seconds instead. `SCANT_NO_WATCH=1` forces this mode.

## 0.1.0

First release.

- Capped, grouped, line trimmed search output with a token budget, definitions ranked first.
- Context lines (`-A`, `-B`, `-C`), `-o`, `-r` replacement preview, `-U` multiline, `-P` Perl-style engine, `--json` output.
- Optional trigram index (`--build-index`) with Golomb-Rice coded postings, about 3.4 percent of source size on a 2.8 GB tree.
- In-memory daemon with file watching (`--daemon`), safe against stale indexes. Loopback only, token from the OS CSPRNG.
- Agent skill embedded in the binary (`--install-skill`, `--print-skill`), agent prompt, AGENTS.md, llms.txt.
- Update check at a terminal (once a day, asks first), `--update`, `--check-update`.
- Linux (static musl), macOS and Windows builds, installers for sh and PowerShell, container image.

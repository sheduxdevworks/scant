# AGENTS.md

Instructions for AI coding agents working in this repository.

## Using scant here
Search with `scant "pattern" .` instead of grep or rg. Run `scant --help` for flags. `scant --print-skill` shows the usage guide.

## Build and check
```sh
cargo build --release --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
bash scripts/smoke.sh target/release/scant
```
All of these must pass before a change is done. CI runs them on Linux, macOS and Windows.

## Layout
* `src/search/mod.rs` scan, rows, tally and ranking, picks daemon, index, cache or walk
* `src/search/render.rs` text and JSON output
* `src/matcher.rs` the two regex engines (regex and fancy-regex)
* `src/plan.rs` turns a regex into required literals for the index and the cache
* `src/walk.rs`, `src/noise.rs` walk rules and skipped files
* `src/index/mod.rs` trigram index, Rice coded postings, stale path detection
* `src/index/daemon.rs` in-memory daemon, loopback TCP with token, file watcher
* `src/cache/` automatic per file trigram filters in the user cache folder
* `src/graph/` tree-sitter definitions and calls, structure commands, graph output
* `src/agent/` the embedded skill, the MCP server and the Claude Code hook that turns grep and rg searches into scant commands

## Scope

scant is feature complete at 0.2.0. The feature set is search with capped output, the index and daemon, the automatic cache, the code structure commands, the MCP server and the Claude Code hook. Do not add flags, commands, languages or integrations. Work that is welcome is bug fixes, code quality (simpler code, deslop-please clean, tests) and making it faster or lighter.

## Rules that must not break
1. The index path never causes a false negative. New, changed, unreadable and very recent files are always scanned directly.
2. `-c`, `-l` and `--all` results equal `--no-index` results.
3. The daemon only listens on 127.0.0.1 and checks the token.
4. Install scripts verify the SHA256 before installing.
5. No `unsafe` code in this crate. MSRV is in Cargo.toml and checked in CI.
6. Prose in docs avoids long dashes, semicolons and colons.

## Releases
Bump the version in Cargo.toml and CHANGELOG.md, then push a tag `vX.Y.Z`. See docs/releasing.md.

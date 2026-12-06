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
* `src/search.rs` scan, rows, tally and ranking
* `src/matcher.rs` the two regex engines (regex and fancy-regex)
* `src/index.rs` trigram index, Rice coded postings, stale path detection
* `src/daemon.rs` in-memory daemon, loopback TCP with token, file watcher
* `src/plan.rs` turns a regex into required literals for the index
* `src/render.rs` text and JSON output
* `src/skill.rs` the embedded agent skill (`skill/scant/SKILL.md`)

## Rules that must not break
1. The index path never causes a false negative. New, changed, unreadable and very recent files are always scanned directly.
2. `-c`, `-l` and `--all` results equal `--no-index` results.
3. The daemon only listens on 127.0.0.1 and checks the token.
4. Install scripts verify the SHA256 before installing.
5. No `unsafe` code. MSRV is in Cargo.toml and checked in CI.
6. Prose in docs avoids long dashes, semicolons and colons.

## Releases
Bump the version in Cargo.toml and CHANGELOG.md, then push a tag `vX.Y.Z`. See docs/releasing.md.

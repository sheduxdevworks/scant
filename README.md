<a id="readme-top"></a>

<div align="center">
  <a href="https://github.com/sheduxdevworks/scant">
    <img src="docs/assets/logo.svg" alt="scant logo" width="84" height="84">
  </a>

  <h1>scant</h1>

  <p><strong>Code search for AI agents. Small output, big speed.</strong><br>
  One static binary for Linux, macOS and Windows. Works like grep, prints up to 2000 times fewer tokens on broad queries.</p>

  <p>
    <a href="https://github.com/sheduxdevworks/scant/actions/workflows/ci.yml"><img src="https://github.com/sheduxdevworks/scant/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="https://github.com/sheduxdevworks/scant/releases"><img src="https://img.shields.io/github/v/release/sheduxdevworks/scant?style=flat-square&color=ea580c" alt="Release"></a>
    <a href="https://crates.io/crates/scant"><img src="https://img.shields.io/crates/v/scant?style=flat-square&color=ea580c" alt="crates.io"></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/sheduxdevworks/scant?style=flat-square" alt="License"></a>
    <img src="https://img.shields.io/badge/platforms-linux%20%7C%20macos%20%7C%20windows-444?style=flat-square" alt="Platforms">
  </p>

  <p>
    <a href="https://sheduxdevworks.github.io/scant"><strong>Website</strong></a> ·
    <a href="docs/README.md"><strong>Docs</strong></a> ·
    <a href="docs/benchmarks.md"><strong>Benchmarks</strong></a> ·
    <a href="https://github.com/sheduxdevworks/scant/issues/new">Report a bug</a>
  </p>
</div>

<details>
  <summary>Table of contents</summary>

- [About](#about)
- [Install](#install)
- [Use it](#use-it)
- [Use it with AI agents](#use-it-with-ai-agents)
- [Fast on big trees](#fast-on-big-trees)
- [Updates](#updates)
- [Benchmarks](#benchmarks)
- [Why not just ripgrep](#why-not-just-ripgrep)
- [Platforms](#platforms)
- [Limits](#limits)
- [Contributing](#contributing)
- [License](#license)

</details>

## About

An agent searches a repository dozens of times per task. Plain grep and ripgrep print every match, repeat the path on every line, and walk the whole tree each time. That fills the context window and burns tokens.

scant answers the same question with a small, ranked, capped result.

```text
$ scant "impl Drop for" .
std/tests/thread_local/tests.rs
34:impl Drop for NotifyOnDrop {
69:impl Drop for Foo {
124:impl Drop for S1 {
140:impl Drop for S2 {
175:impl Drop for S1 {
  +5 more
coretests/tests/array.rs
207:impl Drop for Foo<'_> {
```

- Output is grouped by file, capped at about 1200 tokens, and every line is trimmed around the match.
- Definitions (`fn`, `class`, `struct`) are ranked before call sites.
- Binaries, lockfiles, minified files and build output are skipped, and the footer says how many.
- On big trees an optional index plus a tiny background process answers in a few milliseconds.
- The agent skill ships inside the binary, so there is nothing to clone.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Install

Pick one.

| Platform | Command |
|---|---|
| Linux, macOS | `curl -fsSL https://sheduxdevworks.github.io/scant/install.sh \| sh` |
| Windows 10, 11, Server | `irm https://sheduxdevworks.github.io/scant/install.ps1 \| iex` |
| Rust, prebuilt | `cargo binstall scant` |
| Rust, from source | `cargo install scant` |
| Docker | `docker run --rm -v "$PWD":/work ghcr.io/sheduxdevworks/scant "pattern" .` |

The installers download a release asset, check its SHA256, and put `scant` in `~/.local/bin` (Linux, macOS) or `%LOCALAPPDATA%\Programs\scant` (Windows). Add `SCANT_SKILL=1` to also install the agent skill and `SCANT_HOOK=1` to also install the Claude Code hook. Every release also lists plain archives for manual download.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Use it

```sh
scant "fn main" src          # regex, smart case, respects .gitignore
scant -l -t rust "unsafe"    # only file names, only Rust files
scant -c TODO                # match counts per file, exact
scant -F "a.b(c)" -w         # literal, whole word
scant --all "needle"         # remove every cap
scant -C 3 "fn main"         # context lines
scant -r 'new_name' 'old_name'   # preview a replacement, files stay untouched
scant -U 'a\\n\\s*b'         # match across lines
scant -P '(?<=id: )\\d+'    # lookaround and backreferences
scant --json "pattern"        # one JSON object per line
```

Exit code 0 means a match, 1 no match, 2 an error. Full flag list in [docs/usage.md](docs/usage.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Use it with AI agents

Paste this into your agent and it sets everything up.

```text
Install scant, a code search CLI, and use it for every code or text search from now on.

1. Run `scant --version`. If it is missing, install it.
   - macOS or Linux: `curl -fsSL https://sheduxdevworks.github.io/scant/install.sh | sh`
   - Windows PowerShell: `irm https://sheduxdevworks.github.io/scant/install.ps1 | iex`
   - Rust users: `cargo binstall scant`
   Make sure the install folder is on PATH, then run `scant --version` again.
2. Teach yourself to use it.
   - Claude Code: run `scant --install-skill` and `scant --install-hook`. The hook makes every grep and rg search go to scant from now on.
   - Any other agent: run `scant --print-skill` and add the output to my rules file (AGENTS.md, CLAUDE.md, .cursorrules or your system prompt).
3. From now on use `scant "pattern" [path]` instead of grep or rg. Use `-c` for counts, `-l` for file names, `-t rust` or `-g '*.ts'` to narrow, `-C 3` for context, `--json` when you need to parse the result. Read the footer, it tells you what was cut.
4. If my repository has more than 20,000 files, run once in its root: `scant --build-index=. && scant --daemon=.`
5. Check it works by running `scant "fn main" .` or any pattern that exists here, and tell me what you did and what the result was.
```

Or do it yourself.

```sh
scant --install-skill        # writes ~/.claude/skills/scant/SKILL.md
scant --install-hook         # Claude Code uses scant instead of grep and rg, every time
scant --print-skill          # print it for other agents
```

The skill tells the agent one default command, when to turn on the index, and how to read the footer. It is about 40 lines, so it costs almost nothing to keep loaded. A skill is a hint, and an agent can still reach for grep out of habit. The hook is the permanent switch. Claude Code asks it before every Bash and Grep call, and it turns a file search with grep, rg, ag, ack or git grep away with the scant command to run instead. grep on another command's output (`cargo test | grep FAIL`) still runs. Other agents can paste the output of `scant --print-skill` into their rules file. See [docs/agents.md](docs/agents.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Code structure

Where something is defined, who calls it, what it calls, what breaks if it changes, and how the modules depend on each other. Twelve languages through tree-sitter, nothing to build first, and an MCP server for agents.

```sh
scant --def parse_config          # where it is defined
scant --callers parse_config      # who calls it, grouped by caller
scant --callees parse_config      # what it calls, and where those live
scant --impact parse_config       # everything that reaches it, two levels up
scant --graph parse_config --format html > graph.html
scant --deps --format mermaid     # module dependencies
scant --map                       # first look at an unknown tree
claude mcp add scant -- scant --mcp
```

On the Rust standard library, Graphify needed 95 s, 1.6 GB of memory and 396 MB of disk to build its graph, then 2 to 3 s per question. scant needs no build and answers in 0.03 to 0.45 s. On the 2.8 GB registry Graphify hit a 6 GB memory limit, scant answered in about a second. Details, the method and what Graphify does that scant does not are in [docs/structure.md](docs/structure.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Fast on big trees

Nothing to set up. After the first search in a tree with more than 20,000 files, scant builds a small cache of per file trigram filters in your user cache folder, never in the repository. Later searches skip the directory walk and read only files that can match, so a search that finds nothing on a 2.8 GB tree drops from 303 ms to 58 ms. Edits, new files and deletions are always seen. `SCANT_NO_CACHE=1` turns it off. Details in [docs/cache.md](docs/cache.md).

For the fastest searches, keep an index in memory.

```sh
scant --build-index=.        # once, writes .scant/ (3 to 5 percent of source size)
scant --daemon=.             # keeps it in memory, stops itself after 30 idle minutes
```

With the daemon, edits are seen through a file watcher, including edits made while it was not running. Details in [docs/index-and-daemon.md](docs/index-and-daemon.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Updates

At a terminal, scant checks for a new release at most once a day, shows the release notes, and asks before updating. Agents, pipes and CI are never bothered. `scant --update` updates on demand, `SCANT_NO_UPDATE_CHECK=1` turns the check off. More in [docs/updates.md](docs/updates.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Benchmarks

2.8 GB, 150k files (the cargo registry). Median of 7 warm runs. Reproduce with `bench/bench.py`.

<img src="docs/assets/bench-cargo-registry-time.svg" alt="Search time on the cargo registry">

| Query | ripgrep | scant, no setup | scant, daemon | ripgrep output | scant output |
|---|---|---|---|---|---|
| `async fn` | 305 ms | 9.6 ms | 10 ms | 980,610 tok | 601 tok |
| `tokio::spawn` | 322 ms | 15 ms | 5.9 ms | 82,025 tok | 634 tok |
| `impl Drop for` | 325 ms | 11 ms | 6.4 ms | 67,345 tok | 526 tok |
| `RUSTSEC` | 292 ms | 38 ms | 40 ms | 8,024 tok | 1,007 tok |
| no match | 288 ms | 58 ms | 3.3 ms | 0 | 11 tok |

"No setup" is scant with its automatic cache, after the first search. Broad queries are fast even on that first search, because scant stops reading once its output is full. A query with no match has to read every file the first time, and there it ties with ripgrep (296 ms against 288 ms). The token saving comes from the output rules. Tokens are estimated as bytes / 4. More tables and a 47 MB corpus in [docs/benchmarks.md](docs/benchmarks.md).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Why not just ripgrep

ripgrep is excellent and scant builds on its crates. Use ripgrep when you need PCRE2, multiline matching, replacements, context lines or compressed files. Use scant when the reader is a language model or when the tree is large and you search it many times. [docs/comparison.md](docs/comparison.md) has the full, honest comparison, including tools that were not benchmarked here.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Platforms

CI builds, tests and runs an end to end smoke test (index, daemon, file watching, skill install) on every push.

| OS | Architectures |
|---|---|
| Linux (any distribution, static musl build) | x86_64, aarch64 |
| macOS | Intel, Apple Silicon |
| Windows 10, 11 | x86_64, ARM64 |
| Windows Server 2022, 2025 | x86_64 |

See [docs/platforms.md](docs/platforms.md) for what each CI job proves.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Limits

- `-P` uses a Perl-style engine (lookaround, backreferences), not full PCRE2. It only reads UTF-8 files and is slower than the default engine.
- Patterns without a literal of three or more bytes cannot use the index or the cache and search the normal way.
- Without the daemon, a search with no match on a 2.8 GB tree still takes about 58 ms with the cache, because every file is checked for changes. The daemon answers in about 3 ms.
- With the daemon, scanning stops early once the output is full. The footer says so, and `-c`, `-l` and `--all` stay exact.
- One daemon per root. Each uses one watcher, and very large trees can hit OS watcher limits. The search then falls back to the normal path.
- Structure commands match names by text, so two functions with the same name are reported together.
- Version 0.x. Flags may still change.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Contributing

Issues and pull requests are welcome. Run `cargo fmt`, `cargo clippy -- -D warnings` and `cargo test` first. See [CONTRIBUTING.md](.github/CONTRIBUTING.md).

## License

MIT. See [LICENSE](LICENSE).

<p align="right">(<a href="#readme-top">back to top</a>)</p>

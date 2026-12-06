# scant

scant is a code search command built for AI coding agents. It looks like grep and uses ripgrep's regex and directory walking crates, but it answers with a small, ranked, capped result instead of every match.

## The problem

An agent searches a repository dozens of times per task. Every search result lands in its context window.

* ripgrep and grep print every match and repeat the path on every line. One broad query on a big repository can return more than a million tokens.
* Each search walks the whole tree again, which costs hundreds of milliseconds on a large tree.
* Lockfiles, minified bundles and build output fill the result with lines nobody wants.

## What scant does

* Groups hits under one header per file, caps the total at about 1200 tokens, and trims long lines to a window around the match.
* Ranks definitions (`fn`, `class`, `struct`) ahead of call sites, so a cut drops the least useful lines.
* Skips binaries, lockfiles, minified files and build output, and reports how many it skipped.
* On big trees an optional index and a small background process cut a search to a few milliseconds.
* Ships its agent skill inside the binary. Nothing to clone, no Cargo needed.

## Start here

1. [Install](install.md) with one command.
2. Run `scant "pattern" .` in a repository.
3. Run `scant --install-skill` so your agent uses it by default, and `scant --install-hook` so Claude Code never falls back to grep.
4. On a big tree, nothing to do. The [automatic cache](cache.md) makes later searches faster on its own. For the fastest searches, follow [Index and daemon](index-and-daemon.md).

Numbers are in [Benchmarks](benchmarks.md). If you want to know when ripgrep or something else is the better choice, read [Compared with other tools](comparison.md).

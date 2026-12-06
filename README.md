# scant

Fast Rust search CLI built for AI coding agents. Same engine family as ripgrep (`ignore` + `regex`), but the default output is small.

## Why
Plain grep and rg print every match, repeat the path on every line, and dump minified bundles and lockfiles. That burns tokens. scant:

- groups hits under one file header, no repeated paths
- caps matches (40 total, 5 per file) and tells you what was cut
- stops at an output budget (about 1200 tokens, `-b`) and ranks definitions and dense files first, so a cut drops the least useful hits
- trims long lines to a window around the match
- skips binaries, minified files, lockfiles, build output, files over 1 MB, and reports how many
- no colors, no decoration

## Big trees
`scant --build-index=ROOT` writes a trigram index to `ROOT/.scant/` covering every folder below ROOT. `scant --daemon=ROOT` keeps it in memory and watches the tree with inotify. Searches then skip the directory walk and read only candidate files.

Measured on a 2.8 GB tree with 145k files. Index 93 MB (3.3 percent of source). Searches take 3 to 10 ms with the daemon and 240 to 360 ms without. A 59 MB tree gets a 1 to 2 MB index.

Correctness rules. Files changed or created since the build, including edits made while no daemon ran, are always scanned directly. If the watcher loses events the daemon says so and the search falls back to the normal path. The daemon exits after 30 idle minutes. `--no-index` ignores both.

Early stop. On the daemon path scanning stops once the output caps are comfortably filled and the footer says `partial`. `-c`, `-l` and `--all` stay exact.

Why the index is this size and what was ruled out is in DESIGN.md.

## Install
```
cargo install --path .
```

## Use
```
scant "fn main" src
scant -l -t rust "unsafe"
scant -c TODO
scant --all "needle"
```

Agent skill: `skill/scant/SKILL.md`.

## License
MIT

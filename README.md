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

## Index and daemon (optional)
`scant --build-index=ROOT` writes a trigram index to `ROOT/.scant/` that covers every folder below ROOT. Format: ASCII case folded trigrams, file level postings, Golomb-Rice coded gaps, front coded paths. Measured on a 2.8 GB tree with 145k files: index 93 MB (3.3 percent of source), build 7 s. A 59 MB tree gives about 2 MB.

`scant --daemon=ROOT` keeps the index in memory (about 140 MB for that 2.8 GB tree) and watches the tree with inotify. Searches then skip the directory walk and read only the candidate files. Same tree, same queries: 30 to 105 ms with the daemon against 240 to 360 ms without. Results matched `--no-index` on every query tried.

Correctness rules: files changed or created since the build are always searched directly, and the daemon answers "no help" (plain search) whenever its watcher loses events. The daemon exits after 30 idle minutes. `scant --daemon-stop=ROOT` stops it. `--no-index` ignores both.

Limit: queries whose literals are all very common trigrams, or with no literal at all, cannot be narrowed and fall back to a normal search.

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

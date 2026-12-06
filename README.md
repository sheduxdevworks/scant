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

## Index (optional)
`scant --build-index=ROOT` writes a trigram index to `ROOT/.scant/` that covers every folder below ROOT. Searches under ROOT then skip files the index rules out. Changed or new files are always searched directly, so a stale index never hides a match. `--no-index` ignores it. Index size is roughly 3 to 6 percent of the source (ASCII case folded trigrams, file level postings, very common trigrams dropped, delta varint lists).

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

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

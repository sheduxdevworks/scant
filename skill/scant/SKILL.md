---
name: scant
description: Use for every code or text search in a repo instead of grep or rg. Returns capped, grouped, line-trimmed results so searches cost few tokens. Use when asked where something is defined, used, or mentioned.
---

# scant

Token-lean search CLI. Output is grouped by file, capped, and trimmed by default.

## Workflow
1. Start narrow: `scant "pattern" path`. Smart case is on, so lowercase means case insensitive.
2. Need only names? `scant -l "pattern"`. Need only volume? `scant -c "pattern"`.
3. Too many hits? Narrow with `-t rust`, `-g '*.ts'`, `-g '!tests/**'`, `-w`, or `-F` for literals.
4. Footer says `+N matches in M more files`? Narrow the query. Use `-n 200` or `--all` only when you truly need every hit.
5. Read the hit files with a file reader. Do not rerun a wide search to see more.

## Output
```
src/search.rs
105:let mut wb = WalkBuilder::new(&q.roots[0]);
  +3 more
skipped: 8 large, 9 generated
```
File header once, then `line:text`. `+N more` means hits cut by the per-file cap (`-m`).

## Defaults
- 40 matches total, 5 per file, 140 chars per line (window centered on the match), about 1200 tokens of output (`-b`).
- Files with definitions (`fn`, `class`, `struct`, ...) come first, then the densest files. Inside a file, definitions beat call sites when the per-file cap cuts.
- Skips .gitignore paths, node_modules, target, dist, build, binaries, minified files, lockfiles, files over 1 MB. The `skipped:` line reports counts.
- Exit code 0 match, 1 none, 2 error.

## Speed on big trees
Build once, then start the daemon: `scant --build-index=.` then `scant --daemon=.`. Later searches under that root get faster and stay correct. `--no-index` turns it off.

## Flags
`-F` literal, `-i` ignore case, `-s` case sensitive, `-w` word, `-g` glob, `-t` type, `-n` total cap, `-m` per-file cap, `-W` line width, `-c` counts, `-l` files, `--hidden`, `--no-ignore`, `--all`.

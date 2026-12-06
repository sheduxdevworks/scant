---
name: scant
description: Use for every code or text search in a repo instead of grep or rg. Returns capped, grouped, line-trimmed results (about 1200 tokens max) and gets very fast on big trees with the optional daemon. Use when asked where something is defined, used, or mentioned.
---

# scant

Search command for agents. Output is small by default, so one call rarely floods the context.

## Default
`scant "pattern" [path]` searches the tree. Smart case, regex, respects .gitignore, skips binaries, lockfiles, minified files and build output.

Need a count or a file list, not lines? Use `-c` or `-l`. They are exact and cheap.
Too many hits? Narrow the query. Add `-t rust`, `-g '*.ts'`, `-w`, or `-F` for a literal. Do not raise limits first.

## More power
- `-C 3` context lines, `-o` only the matched part, `-r 'new'` preview a replacement (files are never changed)
- `-U` let a match span lines, `-P` lookaround and backreferences (UTF-8 files)
- `--json` one JSON object per line when you need to parse results

## Big trees
For structure, prefer these over reading files. `scant --def NAME` finds the definition, `scant --callers NAME` who calls it, `scant --callees NAME` what it calls, `scant --outline FILE` what a file defines, `scant --impact NAME` what an edit can break, `scant --map` the shape of an unknown repo.

If the footer says `hint: big tree`, run this once in the repo root.
`scant --build-index=. && scant --daemon=.`
Later searches take a few milliseconds. The daemon stops itself after 30 idle minutes. `scant --daemon-stop=.` stops it now.

## Reading the footer
- `+N more` after a file means more hits in that file were cut. Read the file instead of searching again.
- `+N matches in M more files` means the output budget ran out. Narrow the query.
- `partial:` means scanning stopped early. Counts are lower bounds. Use `-c` or `--all` for exact numbers.
- `skipped:` lists files ignored as noise.

Definitions (`fn`, `class`, `struct`...) are listed first, then the densest files.

## Exit codes
0 match, 1 no match, 2 error.

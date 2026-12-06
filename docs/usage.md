# Usage

```text
scant [OPTIONS] PATTERN [PATH]...
```

The pattern is a regex. Case is smart by default. A lowercase pattern ignores case, a pattern with an uppercase letter does not. Paths default to the current folder.

## Search options

| Flag | Meaning |
|---|---|
| `-F`, `--fixed` | Treat the pattern as a literal string |
| `-i`, `--ignore-case` | Always ignore case |
| `-s`, `--case-sensitive` | Always match case |
| `-w`, `--word` | Whole words only |
| `-g`, `--glob GLOB` | Include a glob. Prefix with `!` to exclude. Repeatable |
| `-t`, `--type TYPE` | Only a file type such as `rust`, `js`, `py` |
| `-P`, `--pcre` | Perl-style engine with lookaround and backreferences. UTF-8 files only |
| `-U`, `--multiline` | Let a match span lines. Without it a match never crosses a line |
| `--hidden` | Search hidden files |
| `--no-ignore` | Ignore `.gitignore` and the built in skip lists |

## Output options

| Flag | Meaning | Default |
|---|---|---|
| `-n`, `--max N` | Matches printed in total | 40 |
| `-m`, `--per-file N` | Matches printed per file | 5 |
| `-W`, `--width N` | Characters per printed line | 140 |
| `-b`, `--budget N` | Output budget in tokens (4 characters each) | 1200 |
| `-c`, `--count` | Only match counts per file. Exact | off |
| `-l`, `--files` | Only matching file names. Exact | off |
| `-A N`, `-B N`, `-C N` | Context lines after, before, around each match. Context rows print as `N-text` | 0 |
| `-o`, `--only-matching` | Only the matched part of each line | off |
| `-r`, `--replace TEXT` | Show each match replaced by TEXT, `$1` for groups. Files are never changed | off |
| `--json` | One JSON object per line | off |
| `--all` | Remove every cap, line cut and file skip. Exact | off |

## Reading the output

```text
src/search.rs
105:let mut wb = WalkBuilder::new(&q.roots[0]);
  +3 more
skipped: 8 large, 9 generated
```

* A file header, then `line:text` rows.
* `+N more` means that file had N more hits than the per file cap.
* `+N matches in M more files` means the total cap or token budget ran out.
* `partial:` means scanning stopped early because the output was already full. Counts are lower bounds.
* `skipped:` counts files ignored as noise, grouped by reason.
* `hint:` appears on trees over 20,000 files that have no index.

## Defaults that skip files

Hidden files, `.gitignore` matches, `node_modules`, `target`, `dist`, `build`, `.next`, `__pycache__`, `.venv`, files over 1 MB, binaries, minified files, `*.lock`, `*.min.js`, `*.min.css`, `*.map`, `package-lock.json`, `pnpm-lock.yaml`, `go.sum`. Use `--no-ignore` or `--all` to search them.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | At least one match |
| 1 | No match |
| 2 | Error |

## Other commands

| Flag | Meaning |
|---|---|
| `--build-index[=ROOT]` | Build the index for ROOT, default current folder |
| `--daemon[=ROOT]` | Start the background process, builds the index if missing |
| `--daemon-stop[=ROOT]` | Stop it |
| `--no-index` | Ignore any index, daemon and cache for this search |
| `--no-cache` | Do not read or write the automatic cache for this search. `SCANT_NO_CACHE=1` turns it off for good. See [Automatic cache](cache.md) |
| `--install-skill[=DIR]` | Write the agent skill to DIR/scant/SKILL.md, default `~/.claude/skills` |
| `--install-hook[=FILE]` | Add the Claude Code hook that sends grep and rg searches to scant, default `~/.claude/settings.json` |
| `--uninstall-hook[=FILE]` | Remove that hook |
| `--print-skill` | Print the agent skill |
| `--check-update` | Check for a newer release now and print its notes |
| `--update` | Update to the latest release. Re-runs the official installer, which verifies the checksum |

## Code structure

| Flag | Meaning |
|---|---|
| `--def NAME` | Where NAME is defined |
| `--callers NAME` | Who calls NAME, grouped by caller |
| `--callees NAME` | What NAME calls, and where each callee is defined |
| `--outline FILE` | Definitions in FILE, nested |
| `--impact NAME` | Everything that calls NAME, up to `--depth` levels |
| `--graph NAME` | Call graph around NAME |
| `--deps` | Import dependencies between modules |
| `--map` | Modules, size, languages and who uses whom |
| `--depth N` | Levels for `--impact` and `--graph`, folder depth for `--deps` and `--map`, default 2 |
| `--format F` | `text`, `mermaid`, `dot`, `json` or `html` for `--graph`, `--impact` and `--deps` |
| `--mcp` | Run as an MCP server on stdin and stdout |

See [Code structure and MCP](structure.md).

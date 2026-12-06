# Changelog

## Unreleased

- Context lines (`-A`, `-B`, `-C`), `-o`, `-r` replacement preview, `-U` multiline, `-P` Perl-style engine, `--json` output.
- Agent prompt, AGENTS.md, llms.txt.
- Update check at a terminal (once a day, asks first), `--update`, `--check-update`.

## 0.1.0

First release.

- Capped, grouped, line trimmed search output with a token budget.
- Definition first ranking.
- Optional trigram index (`--build-index`) with Golomb-Rice coded postings.
- In-memory daemon with file watching (`--daemon`), safe against stale indexes.
- Agent skill embedded in the binary (`--install-skill`, `--print-skill`).
- Linux, macOS and Windows builds.

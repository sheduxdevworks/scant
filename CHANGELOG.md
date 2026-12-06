# Changelog

## Unreleased

* Searches without the index now stop once the output is full, like the daemon path. On the 2.8 GB tree broad queries went from about 300 to 400 ms to 4 to 22 ms with no index. Queries with few or no matches still read every file and tie with ripgrep. `-c`, `-l` and `--all` still scan everything.

* The daemon no longer fails when the file watcher is unavailable or at its limit. It polls the disk every 14 seconds instead. `SCANT_NO_WATCH=1` forces this mode.

## 0.1.0

First release.

- Capped, grouped, line trimmed search output with a token budget, definitions ranked first.
- Context lines (`-A`, `-B`, `-C`), `-o`, `-r` replacement preview, `-U` multiline, `-P` Perl-style engine, `--json` output.
- Optional trigram index (`--build-index`) with Golomb-Rice coded postings, about 3.4 percent of source size on a 2.8 GB tree.
- In-memory daemon with file watching (`--daemon`), safe against stale indexes. Loopback only, token from the OS CSPRNG.
- Agent skill embedded in the binary (`--install-skill`, `--print-skill`), agent prompt, AGENTS.md, llms.txt.
- Update check at a terminal (once a day, asks first), `--update`, `--check-update`.
- Linux (static musl), macOS and Windows builds, installers for sh and PowerShell, container image.

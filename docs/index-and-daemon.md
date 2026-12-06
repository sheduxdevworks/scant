# Index and daemon

Without an index scant walks the tree on every search, exactly like ripgrep. On a small repository that is already instant. On a tree with tens of thousands of files it costs hundreds of milliseconds, so scant can build an index and keep it in memory.

## Quick start

```sh
cd my-big-repo
scant --build-index=.     # once
scant --daemon=.          # per work session
```

`--daemon` builds the index first if it is missing. After that every `scant` run under that folder talks to the daemon automatically. If the daemon is not running, scant uses the index file alone, and if there is no index it searches the normal way. You never need to pass a flag to use them.

## What gets written

A `.scant` folder in the root with `index.bin` and a `.gitignore` that ignores itself. Nothing else outside the project is touched. The daemon also writes `.scant/daemon` with a local port and a random token, readable only by you on Linux and macOS.

## Size

The index stores trigrams per file, no file content. Measured sizes.

| Tree | Source | Index |
|---|---|---|
| This workspace | 59 MB | 1.1 MB |
| Rust standard library | 47 MB | about 2.2 MB |
| Cargo registry, 145k files | 2.8 GB | 93 MB (3.3 percent) |

The daemon keeps the index in memory, about 140 MB for the largest tree above. Why it cannot get much smaller without losing speed is in [How it works](how-it-works.md).

## Correctness

The index is a filter. It may only say "this file cannot match", never "this file matches".

* Files changed or created since the build are always searched directly.
* Files modified in the two seconds before the build are always searched directly.
* Files that could not be read at build time are always searched directly.
* When the daemon starts, it compares the whole tree with the index, so edits made while no daemon ran are seen.
* A file watcher marks changes while the daemon runs. If the watcher loses events, the daemon says so and the search falls back to the normal path. It rebuilds the index in the background.

## Commands

| Command | Effect |
|---|---|
| `scant --build-index[=ROOT]` | Build or rebuild the index |
| `scant --daemon[=ROOT]` | Start the daemon |
| `scant --daemon-stop[=ROOT]` | Stop the daemon |
| `scant --no-index PATTERN` | Ignore both for one search |

The daemon stops itself after 30 idle minutes. It listens on 127.0.0.1 only, and every request must carry the token from `.scant/daemon`.

## Limits

* One daemon per root, each with one file watcher. Linux has a per user watch limit (see `/proc/sys/fs/inotify/max_user_watches`). If it is exhausted, the daemon does not start and searches use the normal path.
* Patterns with no literal of three or more bytes, and patterns made only of very common trigrams, cannot be narrowed by the index.
* The index covers the default search rules (hidden files and ignored files are not indexed). `--hidden`, `--no-ignore` and `--all` search the normal way.

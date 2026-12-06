# Automatic cache

Big trees get faster after their first search, with no index to build and no daemon to start.

## What happens

1. The first search in a folder with more than 20,000 files searches the normal way. When it is done, scant starts a short process at low priority that reads the tree once more and writes one small filter per file. The process exits when it is done. It is not a daemon and it listens on nothing.
2. Later searches in that folder skip the directory walk. They look up each file's size and modification time and read only the files whose filter allows a match.
3. A file is read anyway when it changed, is new, could not be read before, or was modified within two seconds of being recorded. Folders whose modification time changed are listed again, so new and deleted files are seen.
4. If an ignore file changed, or more than 256 folders changed (after a large `git checkout`, say), the search walks the tree, still skipping unchanged files, and the cache is rebuilt in the background.

A search that stops early because its output is full does not need the cache. When the filters say many files may match, scant walks instead, because the walk finds the first hits sooner. Patterns without a literal of three or more bytes walk as well.

## Measured

The cargo registry, 150,363 files, 2.8 GB. Median of 7 warm runs with `bench/bench.py`, all files in the page cache, on a desktop that was also running other programs.

| Query | ripgrep | scant, first run | scant, cache | scant, daemon |
|---|---|---|---|---|
| no match | 279 ms | 279 ms | 64 ms | 3.1 ms |
| rare literal `RUSTSEC` | 291 ms | 92 ms | 38 ms | 33 ms |
| `fn \w+_header\(` | 351 ms | 17 ms | 8.9 ms | 11 ms |
| `async fn` | 283 ms | 7.6 ms | 6.6 ms | 9.7 ms |

The first run ties with ripgrep on a query with no match, because both have to read every byte. The background process then took 1.1 s, peaked at 135 MB of memory and wrote a 63 MB cache (2 percent of the source). A warm search used about 25 MB of memory.

Of the 64 ms for a query with no match, about 5 ms is opening the cache. Nearly all of the rest is one `stat` call per file and per folder, 177,000 calls in all, which is how scant proves that nothing changed. Going lower without a file watcher would mean trusting files it has not checked, and that could miss an edit. The [daemon](index-and-daemon.md) has a watcher and answers in 3 to 33 ms.

## Where it is stored

| System | Folder |
|---|---|
| Linux, macOS | `$XDG_CACHE_HOME/scant`, or `~/.cache/scant` |
| Windows | `%LOCALAPPDATA%\scant` |

There is one subfolder per searched root, named by a hash of its absolute path, with `sig.bin` and sometimes a small `delta.bin`. Nothing is written inside your repository. All caches together are capped at 1 GB, and the least recently used root is removed first.

## Privacy

The cache holds relative file paths in plain text, file sizes, modification times and the filters. It holds no file contents. It is never sent anywhere, and scant makes no network requests for it. Delete the folder above at any time. The next search on a big tree starts a new one.

## Settings

| Setting | Effect |
|---|---|
| `--no-cache` | Do not read or write the cache for this search |
| `SCANT_NO_CACHE=1` | Turn the cache off for every search |
| `--no-index` | Ignore the index, the daemon and the cache for this search |
| `SCANT_CACHE_DIR=DIR` | Keep caches in DIR |
| `SCANT_CACHE_MIN_FILES=N` | Build a cache for trees with more than N files, default 20000 |
| `SCANT_CACHE_TRACE=1` | Print what the cache did to stderr |

## Limits

* An edit that keeps both the size and the modification time of a file is not seen. Editors, git and build tools always change the modification time.
* Each search root has its own cache. `scant foo src/` in a big repository builds a separate cache for `src/` when it has more than 20,000 files on its own.
* The cache follows the default search rules. `--hidden`, `--no-ignore`, `--all` and searches over several paths walk the tree.
* An index built with `--build-index` or a running daemon takes precedence over the cache.

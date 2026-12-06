# FAQ

## In short

* **Faster than ripgrep?** Yes with the index and daemon, equal without.
* **Needs a daemon?** No. It is optional and makes searches a few milliseconds.
* **Can it miss a match?** No. Changed, new and unreadable files are always searched.
* **Sends data anywhere?** No. Loopback only.
* **How big is the index?** About 3 percent of the source.
* **Free?** Yes, MIT.

## Are there not already tools for this

Yes, many. ripgrep, ugrep, qgrep, codesearch, zoekt and newer Rust tools such as tgrep and fast-grep are fast, and some even target agents. They are measured side by side in [Benchmark against other tools](comparison-bench.md). scant exists for a different reason. Every one of them still prints the full match list, so a broad query on a big repo puts a million tokens into the context of an agent. scant is fast, and it also caps, ranks and trims what it prints so the context window stays small.

## Did you build it for fun or because nothing solved the problem

Because nothing solved the context blowup. Search speed was already good. The cost was output size, which makes an agent slower, more expensive and worse at the task. That gap is the reason for the output budget, the definition first ranking and the footer that tells the agent what to do next.

## Will it blow up my agent's context window

No. That is the main reason scant exists. Output has a hard budget of about 1200 tokens by default, matches are ranked with definitions first, long lines are trimmed, and a footer says how to narrow the query. On a broad query ripgrep printed about 1.3 million tokens and scant printed 638 (measured, see [Benchmarks](benchmarks.md)). Speed comes second. If you never use the daemon you still get the output limits.

## What goes wrong with grep and ripgrep in agents

Problems people report, and what scant does about each. These come from public write-ups and issue trackers, not from tests here.

* **grep scans junk.** Plain recursive grep ignores .gitignore and walks node_modules, build output and binaries, so one search can cost thousands of tokens. scant respects ignore files, skips binaries and hidden folders by default. `--hidden`, `--no-ignore` and `--all` turn that off.
* **ripgrep still floods.** It respects ignore files, but it prints every match. A broad query or `-C 5` can put thousands of lines into the context. scant caps output and trims long lines.
* **Matches are unranked.** Test files, deprecated code and the real definition appear in file order. scant lists definitions first.
* **No lookaround in the default engine.** ripgrep needs the opt-in PCRE2 engine for lookaround and backreferences. scant has `-P` for that.
* **Multiline needs care.** `\n` in a pattern is an error in ripgrep without `-U`, and multiline mode reads whole files. scant has `-U` and prints a hint when a pattern contains `\n` without it.
* **Big trees get slow.** An agent that only has grep starts to struggle on very large repositories, because every search rescans everything. scant keeps an index and a daemon so repeated searches stay in milliseconds.
* **Indexes go stale.** Embedding and similar indexes drift from the files after edits. scant's index and cache cannot hide a match. Changed, new and unreadable files are always searched directly.
* **Memory and mmap.** ripgrep has reports of high memory with huge ignore files and of aborts when a memory mapped file is truncated during a search. scant has not been tested for those cases, so do not assume it is immune.

## Is it just grep with a limit

No. The limit is the visible part. Under it there is a trigram index with a small on disk format, a watcher daemon that keeps the index fresh, a regex planner that turns patterns into literal lookups, and a rule that an index can never hide a match.

## Why not use qgrep, which is also fast

qgrep is a good tool and the closest rival in the benchmarks. It needs no daemon. Its index stores compressed file contents, so it is about five times larger than scant's, and like the others it prints every match. Pick it if you want no resident process and do not mind the index size and the output size.

## Is it really faster than ripgrep

For broad queries, yes, from the first search. scant stops reading once its output is full, so `async fn` on a 2.8 GB tree took 9.6 ms against 305 ms for ripgrep (median of 7 warm runs, ripgrep output sent to /dev/null). A query that matches few or no files has to read every byte the first time, and there scant ties with ripgrep (296 ms against 288 ms). From the second search on, the [automatic cache](cache.md) skips files that cannot match, and the same query takes 58 ms with no setup, or 3 ms with the daemon. Counts and file lists (`-c`, `-l`) and `--all` read every file that may match.

## Can the index miss a match

It is built not to. The index may only rule files out when it knows the file is unchanged since the build. Anything new, changed, very recent or unreadable is searched directly. If you find a counterexample, please open an issue.

## Why does the output stop at 40 matches

Because a context window is a shared, limited space. Narrow the query with `-t`, `-g`, `-w` or `-F`, or use `-c` and `-l` for counts and file names. `--all` removes every cap when you really want it.

## What does partial mean

With the daemon, scanning stops once the output is comfortably full, so the result may leave out later files. Counts are lower bounds. `-c`, `-l` and `--all` never stop early.

## Does it check for updates on its own

Only when a person runs it at a terminal, at most once a day, and it asks before changing anything. Agents, pipes and CI never trigger it. Turn it off with `SCANT_NO_UPDATE_CHECK=1`. See [Updates](updates.md).

## Does it send anything over the network

No. The daemon listens on 127.0.0.1 only and requires a random token that sits in a file only you can read. The installers download from GitHub releases and verify a checksum.

## Where is the index stored

In a `.scant` folder in the root you indexed. Delete it any time.

## How is it different from Graphify

Both find definitions and calls with tree-sitter. Graphify builds a graph of the whole repository first and answers from it. scant builds nothing and parses only the files a search finds, so there is no graph to rebuild after edits. On the Rust standard library Graphify took 95 s and 1.6 GB of memory to build, and 2 to 3 s per question after that. scant answered the same questions in 0.03 to 0.45 s. Graphify can also explain documents and media with a language model, which scant does not do. See [Code structure](structure.md).

## What is the cache in my user cache folder

The [automatic cache](cache.md). On trees with more than 20,000 files scant keeps a small trigram filter per file in `~/.cache/scant` (`%LOCALAPPDATA%\scant` on Windows), so later searches skip files that cannot match. It holds relative paths, sizes, modification times and filters, never file contents, and it never leaves your machine. Delete the folder any time, or turn it off with `SCANT_NO_CACHE=1`.

## Does scant run anything in the background without the daemon

Once per big tree, after the first search, it starts a short process at low priority that reads the tree and writes the cache, then exits. It is not a daemon and it listens on nothing. `SCANT_NO_CACHE=1` or `--no-cache` stops it from starting.

## What if the file watcher limit is reached

The daemon still starts. It falls back to checking the disk against the index every 14 seconds, so results stay correct and edits are picked up a little later. To raise the limit on Linux, see `cat /proc/sys/fs/inotify/max_user_watches`. Set `SCANT_NO_WATCH=1` to force this polling mode.

Usually the OS file watcher limit. On Linux check `cat /proc/sys/fs/inotify/max_user_watches`. Searches still work without the daemon.

## Does it work in a monorepo

Yes. Index the monorepo root. One index covers every folder below it.

## Windows Server

Yes. Both installers work without administrator rights, and CI tests Windows Server 2022 and 2025.

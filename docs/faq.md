# FAQ

## Is it really faster than ripgrep

Not without the index. They use the same engine and tie, which the benchmarks show. With the index and the daemon, scant skips almost every file, so a search takes a few milliseconds instead of hundreds. On a small tree there is no gain in time, only in output size.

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

## It says the daemon did not come up

Usually the OS file watcher limit. On Linux check `cat /proc/sys/fs/inotify/max_user_watches`. Searches still work without the daemon.

## Does it work in a monorepo

Yes. Index the monorepo root. One index covers every folder below it.

## Windows Server

Yes. Both installers work without administrator rights, and CI tests Windows Server 2022 and 2025.

# How it works

The long version, with sources and every measurement, is in [design notes](design.md). This page is the short one.

## Search

scant uses the same crates as ripgrep for regex matching (`regex`) and parallel directory walking (`ignore`). A parallel worker reads each file, finds the matches in one pass, and keeps only what the output caps allow. Definitions are tracked separately from other hits, so the per file cap never hides a definition behind call sites.

## Output budget

Results are sorted so files with definitions come first, then the densest files. Printing stops at the match cap or the token budget, whichever comes first. A footer tells you what was cut.

## Index

A trigram index maps every three byte sequence to the files that contain it, with letters folded to lowercase. A query is turned into a formula of required literals, for example `tokio::spawn` needs the trigrams of that string, and `foo|bar` needs either word. The index returns the files that contain all required trigrams, and only those files are read.

To stay small it stores no positions and no content. Lists of file numbers are Golomb-Rice coded gaps, and paths are front coded. Trigrams that appear in more than a quarter of all files are dropped because they filter nothing.

## Automatic cache

Without an index, a big tree still gets faster after its first search. A short background process stores one filter per file in the user cache folder. Each filter is a Bloom filter with one hash over the file's lowercased trigrams, sized from 256 to 65,536 bits so it is about half full whatever the file length. Filters of the same size are stored bit sliced, one row per bit position across all files, so a query reads one row per trigram instead of every filter. A search then checks each file's size and modification time and reads only the files whose filter allows the query. Details and limits are in [Automatic cache](cache.md).

## Daemon

The daemon holds the index in memory, so a search is one local round trip plus reading the candidate files. A file watcher marks changed files, and those are always handed to the client for a direct scan. When many files change, or the watcher loses events, the daemon rebuilds the index in the background.

## What was tried and dropped

* Dropping more common trigrams. It made most test queries impossible to narrow.
* Grouping files in the postings. Four times smaller, but six to ten times more candidate files.
* Deduplicating identical files. A big win on a package registry and almost nothing elsewhere.
* Sparse n-grams. They make the index larger, not smaller.

See the [design notes](design.md) for the numbers.

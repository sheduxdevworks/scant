# scant design notes

Why the index looks the way it does, what was measured, and what was ruled out.

## Goal
An agent searches a repo many times per task. Plain grep and ripgrep print everything and walk every file each time. scant keeps output small by default and, on big trees, avoids touching files that cannot match.

## Research summary
- Cursor (Mar 2026, "fast regex search") describes trigram and sparse n-gram indexes so agents avoid 15 second ripgrep runs on monorepos. Sparse n-grams index more grams per file and hash them. A third party project (ngi) measured 12M unique sparse n-grams against 181K trigrams for CPython and called it impractically large. So sparse n-grams buy selectivity, not size.
- Russ Cox (2012) describes the trigram index behind Google Code Search. Query planning turns a regex into an AND/OR formula of literals. scant follows this.
- GitHub Blackbird uses an n-gram inverted index sharded by blob. Zoekt keeps shards about 3 times the corpus because it stores content. scant stores no content, only file level postings.
- BitFunnel (Bing) replaces inverted lists with bit sliced signatures. Its motivation is operating cost. Older work finds signature files larger than inverted files.
- Per file bloom filters (ripgrep issue 1518, lean-ctx) are small to query but weak when a query's grams are individually common.
- fff and Cursor keep the index resident in a long running process, which is where sub 10 ms comes from. scant does the same with its daemon.
- microsoft/tgrep, hypergrep, fast-grep-rust, moeix and fastripgrep are trigram index tools. Their published speed numbers are self reported.

## What scant does
- ASCII case folded trigrams, file level postings (no positions), front coded paths.
- Postings are Golomb-Rice coded gaps, one k per list.
- Trigrams present in more than a quarter of the files are dropped from the index. Queries made only of such grams fall back to a normal search.
- Index lives in ROOT/.scant and covers every folder below ROOT.
- The daemon holds the index in memory, watches the tree with inotify (access events off), and lists changed or new files as always-scan. At start it compares the tree with the index so edits made while no daemon ran are seen too.

## Measurements
Corpus A is the cargo registry, 145,651 files, 2.8 GB. Corpus B is the Rust standard library source, 3,495 files, 47 MB. Corpus C is this workspace, 1,522 files, 59 MB.

| Measure | A | B | C |
|---|---|---|---|
| (gram, file) pairs | 158.7M | 4.07M | 1.15M |
| Rice bits per pair | 5.37 | 5.21 | 7.34 |
| Index size, full lists | 106 MB | 2.6 MB | 1.05 MB |
| Index size, shipped | 93.5 MB (3.3 percent) | about 2.2 MB | 1.1 MB |
| Identical files | 29 percent, 20 percent of bytes | 2 percent | 7 percent |

Posting bytes by list length on corpus A.

| Files per gram | Grams | Pairs | Bytes |
|---|---|---|---|
| 1 | 62,640 | 0.06M | 0.3 MB |
| 2 to 10 | 218,174 | 0.8M | 2.2 MB |
| 11 to 100 | 97,829 | 3.4M | 5.8 MB |
| 101 to 1,000 | 37,887 | 13.7M | 17.3 MB |
| 1,001 to 10,000 | 15,137 | 43.9M | 38.5 MB |
| over 10,000 | 3,498 | 96.8M | 42.5 MB |

Group level postings (files grouped by path order) on corpus A.

| Variant | Index bytes | Candidate files, typical query |
|---|---|---|
| file level | 106 MB | 1,000 to 12,000 |
| groups of 4 | 55 MB | not measured |
| groups of 16 | 26.7 MB | 11,000 to 95,000 |
| groups of 64 | 12.2 MB | not measured |
| rare grams file level, common grams in groups of 16 | 40 to 68 MB | same as groups of 16 for most queries |

Latency on corpus A with the daemon, measured as the mean of 50 runs inside one shell. tokio::spawn 5 ms, zzqqxxnothing 3 ms, impl Drop for 7 ms, async fn 9.5 ms. Without the index the same searches take 240 to 360 ms. Counts matched `--no-index` on every query tried.

## What was ruled out
- Dropping common trigrams harder. With a cut at 1/20 of the files the planner could not narrow most test queries. Cuts at 1/50 and below narrowed none. Every gram of a natural phrase is common in a 145k file corpus.
- Group level postings as the default. They give a 4x smaller index but 6 to 10 times more candidate files, which removes the speed benefit on queries made of common grams.
- Deduplicating identical files. The 29 percent share is a registry effect (many versions of one crate). Other corpora show 2 to 7 percent.
- Sparse n-grams. They enlarge the index, see the ngi number above.
- Signature files (BitFunnel style). No size win in the literature found.

## Where the floor is
With exact filtering and no content stored, an index costs about 5 bits per (gram, file) pair, which is 3 to 5 percent of source size on the corpora measured. A 59 MB tree needs about 1 to 2 MB. A 100k file tree of roughly 1 GB source needs about 35 to 45 MB. Getting to single digit MB for 100k files means accepting much coarser candidate sets, and the measurements above show that costs the speedup.

## Guarantees and limits
- Zero false negatives in the index path. Files changed since the build, files created since the build, files unreadable at build time, and files modified in the 2 seconds before the build are always scanned directly.
- Patterns the planner cannot reduce to literals of three or more bytes fall back to a normal search.
- The early stop (about twice the output cap) makes counts lower bounds and ranking best effort. The footer says so. `-c`, `-l` and `--all` are always exact.
- One inotify instance per daemon. The limit on the dev machine is 1024 instances and 524288 watches.

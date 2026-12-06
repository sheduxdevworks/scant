# Benchmark against other code search tools

Measured with bench/compare.py, one tool at a time, each inside a 6 GB memory limit. The tools were installed from their public repositories with cargo, at the versions shown in their own --version output on 2026-12-06.

What was and was not measured, so the table is read fairly.

* tgrep (Microsoft) was run as plain `tgrep PATTERN` after `tgrep index`. Its `serve` mode keeps an index resident and is designed to be faster, it was not started here.
* fast-grep (fgr) was run after `fgr index`. Its `daemon` mode was not started.
* ix has an index mode that needs a shard built by its `ixd` service. It was run without a shard, so it is a plain scan here.
* fastripgrep (frg) and hypergrep were killed by the 6 GB memory limit on the 2.8 GB tree, so they have no numbers there. They may finish with more memory. The limit exists because an earlier run of all tools at once exhausted this 32 GB machine.
* scant (daemon) was run with its daemon already started, which is how scant is meant to be used. The comparison is therefore daemon against no daemon for the others. The index size and build time columns are the fair comparison of cost.
* Output tokens are what each tool prints with its default settings. scant caps its output on purpose and the others print every match.

Added in a second round, with the same method.

* ugrep 7.8.5, The Silver Searcher 2.2.0, ack 3.8.2, platinum searcher, sift and codesearch were built or installed from source or with go. git grep ran with `--no-index` because the corpora are not git repositories. GNU grep is 3.12.
* qgrep 1.3 and codesearch keep an index that is loaded per process, so they need no daemon. Their numbers and scant with its daemon are the closest comparison. qgrep also stores the file contents compressed, which is why its index is large.
* zoekt was indexed with zoekt-index and queried with its command line. On the 2.8 GB tree it produced no result within the memory and time limits.
* platinum searcher returned no matches for the regex query. It uses a different regex syntax, so that cell is not a fair measurement and should be ignored.
* Output token counts differ slightly between tools because of path format and which files each tool skips by default.

Third round, after the automatic cache was added, with the same method.

* scant (no index), scant (cache), scant (daemon), ripgrep, ugrep 7.8.5, qgrep 1.3, git grep and GNU grep were measured again. ugrep and qgrep were rebuilt from source at the same versions. The other tools keep their numbers from the earlier rounds.
* scant (cache) was prepared with `scant --refresh-cache=.`, the command the background builder runs. Its build time is that command on its own. On the 47 MB tree, which has fewer than 20,000 files, scant does not build a cache by itself, so that column shows what a cache built by hand does there.
* scant (cache) has no daemon running, so it is the fair comparison with qgrep and codesearch, which load their index per process.

## cargo-registry

159,524 files, 3,195 MB. Median of 3 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| scant (daemon) | 11.1 s | 99 MB | 3.1 percent |
| scant (cache) | 1.2 s | 57 MB | 1.8 percent |
| scant (no index) | no index | | |
| ripgrep | no index | | |
| ugrep | no index | | |
| The Silver Searcher (ag) | no index | | |
| platinum searcher (pt) | no index | | |
| sift | no index | | |
| git grep (no index) | no index | | |
| GNU grep | no index | | |
| ack | no index | | |
| qgrep | 4.5 s | 483 MB | 15.1 percent |
| codesearch (csearch) | 14.9 s | 234 MB | 7.3 percent |
| tgrep (Microsoft) | 23.1 s | 1,441 MB | 45.1 percent |
| fast-grep (fgr) | 137.2 s | 6,419 MB | 200.9 percent |
| zoekt | no result, killed at the 6 GB memory limit or the 240 s step limit while indexing | | |
| fastripgrep (frg) | killed at the 6 GB memory limit while indexing | | |
| hypergrep | killed at the 6 GB memory limit on the first search | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | scant (daemon) | scant (cache) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 12.6 | 9.2 | 9.2 | 274.6 | 447.7 | 1,039.8 | 561.4 | 651.9 | 973.0 | 3,928.9 | 9,210.1 | 45.2 | 321.3 | 268.8 | 361.0 | n/a | n/a | n/a | 2,959.5 |
| literal, rare | 49.4 | 40.2 | 78.3 | 284.9 | 452.8 | 956.0 | 515.3 | 499.9 | 943.8 | 3,220.9 | 7,762.1 | 28.5 | 212.5 | 89.9 | 277.7 | n/a | n/a | n/a | 2,694.7 |
| literal, phrase | 6.8 | 15.7 | 8.8 | 283.7 | 452.0 | 982.9 | 589.2 | 531.1 | 962.6 | 3,579.2 | 8,304.6 | 34.0 | 75.5 | 128.1 | 308.9 | n/a | n/a | n/a | 2,798.0 |
| literal, three words | 7.7 | 10.7 | 6.8 | 284.5 | 491.9 | 986.2 | 555.3 | 540.7 | 963.7 | 3,697.5 | 8,735.3 | 50.1 | 165.4 | 175.3 | 334.8 | n/a | n/a | n/a | 2,730.5 |
| literal, no match | 4.3 | 59.3 | 306.9 | 279.6 | 472.6 | 1,014.8 | 523.6 | 468.2 | 964.9 | 3,326.3 | 8,389.4 | 22.6 | 3.8 | 84.4 | 254.2 | n/a | n/a | n/a | 2,699.5 |
| regex | 12.8 | 12.6 | 21.8 | 306.1 | 496.6 | 1,338.7 | 509.5 | 865.0 | 4,325.3 | 3,429.9 | 8,631.2 | 69.1 | 388.3 | 332.2 | 321.8 | n/a | n/a | n/a | 3,265.7 |

### Output in estimated tokens (bytes / 4)

| Query | scant (daemon) | scant (cache) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 572 | 590 | 760 | 980,610 | 960,579 | 960,355 | 980,610 | 960,581 | 960,579 | 980,610 | 960,372 | 1,651,124 | 1,657,026 | 942,464 | 980,564 | n/a | n/a | n/a | 990,610 |
| literal, rare | 998 | 1,007 | 995 | 8,024 | 7,923 | 7,923 | 8,024 | 8,100 | 8,100 | 8,202 | 8,100 | 10,891 | 9,424 | 7,846 | 8,024 | n/a | n/a | n/a | 6,276 |
| literal, phrase | 625 | 634 | 558 | 82,025 | 80,213 | 80,236 | 82,025 | 80,214 | 80,213 | 82,025 | 80,130 | 145,525 | 145,525 | 78,498 | 82,025 | n/a | n/a | n/a | 82,929 |
| literal, three words | 521 | 526 | 496 | 67,345 | 65,510 | 65,482 | 67,316 | 65,511 | 65,539 | 67,374 | 65,503 | 128,739 | 128,738 | 63,763 | 67,308 | n/a | n/a | n/a | 68,255 |
| literal, no match | 2 | 11 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | n/a | n/a | 0 |
| regex | 774 | 749 | 733 | 53,532 | 52,577 | 52,494 | 0 | 52,578 | 52,577 | 53,532 | 52,493 | 88,304 | 88,048 | 51,525 | 53,531 | n/a | n/a | n/a | 54,050 |

## rust-std

3,609 files, 72 MB. Median of 5 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| scant (daemon) | 0.5 s | 2 MB | 3.5 percent |
| scant (cache) | 0.0 s | 1 MB | 1.9 percent |
| scant (no index) | no index | | |
| ripgrep | no index | | |
| ugrep | no index | | |
| The Silver Searcher (ag) | no index | | |
| platinum searcher (pt) | no index | | |
| sift | no index | | |
| git grep (no index) | no index | | |
| GNU grep | no index | | |
| ack | no index | | |
| qgrep | 0.2 s | 12 MB | 16.8 percent |
| codesearch (csearch) | 0.4 s | 8 MB | 10.4 percent |
| tgrep (Microsoft) | 0.5 s | 36 MB | 49.5 percent |
| fast-grep (fgr) | 2.8 s | 177 MB | 246.3 percent |
| zoekt | 2.1 s | 142 MB | 197.5 percent |
| fastripgrep (frg) | 16.0 s | 119 MB | 165.8 percent |
| hypergrep | no index | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | scant (daemon) | scant (cache) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 4.7 | 6.4 | 14.0 | 10.3 | 19.3 | 31.6 | 15.6 | 19.5 | 32.3 | 82.5 | 223.4 | 4.5 | 8.1 | 7.1 | 7.7 | 97.6 | 13.5 | 111.2 | 85.4 |
| literal, rare | 5.5 | 8.1 | 14.1 | 9.4 | 22.2 | 30.5 | 15.3 | 17.6 | 35.1 | 57.9 | 213.9 | 3.3 | 2.6 | 4.2 | 6.7 | 25.6 | 15.5 | 106.6 | 84.7 |
| literal, phrase | 2.7 | 5.1 | 15.1 | 10.2 | 21.4 | 32.9 | 15.7 | 20.0 | 32.3 | 72.0 | 226.6 | 3.3 | 1.5 | 3.9 | 6.6 | 25.7 | 11.5 | 105.7 | 90.6 |
| literal, three words | 2.9 | 4.1 | 6.7 | 10.4 | 19.7 | 30.9 | 16.3 | 18.3 | 31.3 | 74.8 | 238.1 | 5.8 | 12.1 | 9.9 | 8.8 | 57.1 | 13.5 | 120.1 | 89.9 |
| literal, no match | 1.7 | 3.8 | 13.2 | 9.6 | 19.1 | 30.7 | 15.6 | 16.1 | 32.2 | 65.2 | 220.2 | 2.3 | 1.4 | 4.0 | 8.2 | 25.0 | 11.4 | 107.9 | 83.5 |
| regex | 5.1 | 7.9 | 14.9 | 14.1 | 69.6 | 36.4 | 15.2 | 32.3 | 104.6 | 70.0 | 219.4 | 5.1 | 10.8 | 8.3 | 8.4 | 87.6 | 15.0 | 121.2 | 96.1 |

### Output in estimated tokens (bytes / 4)

| Query | scant (daemon) | scant (cache) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 779 | 787 | 787 | 2,218 | 2,173 | 2,173 | 2,218 | 2,173 | 2,173 | 2,218 | 2,173 | 3,838 | 3,388 | 2,128 | 2,218 | 348,619 | 3,388 | 4,355 | 2,240 |
| literal, rare | 29 | 37 | 37 | 29 | 29 | 29 | 29 | 29 | 29 | 29 | 29 | 47 | 42 | 28 | 29 | 29 | 42 | 53 | 30 |
| literal, phrase | 2 | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| literal, three words | 443 | 448 | 449 | 3,419 | 3,316 | 3,316 | 3,419 | 3,316 | 3,316 | 3,419 | 3,316 | 7,145 | 6,110 | 3,222 | 3,419 | 388,325 | 6,110 | 8,335 | 3,471 |
| literal, no match | 2 | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| regex | 772 | 780 | 780 | 1,913 | 1,877 | 1,877 | 0 | 1,877 | 1,877 | 1,913 | 1,877 | 3,191 | 2,836 | 1,839 | 1,913 | 63,864 | 2,836 | 3,599 | 1,930 |

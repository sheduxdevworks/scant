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

## cargo-registry

154,789 files, 2,870 MB. Median of 3 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| scant (daemon) | 9.8 s | 99 MB | 3.4 percent |
| scant (no index) | no index | | |
| ripgrep | no index | | |
| ugrep | no index | | |
| The Silver Searcher (ag) | no index | | |
| platinum searcher (pt) | no index | | |
| sift | no index | | |
| git grep (no index) | no index | | |
| ack | no index | | |
| qgrep | 4.5 s | 483 MB | 16.8 percent |
| codesearch (csearch) | 14.9 s | 234 MB | 8.2 percent |
| tgrep (Microsoft) | 23.1 s | 1,441 MB | 50.2 percent |
| fast-grep (fgr) | 137.2 s | 6,419 MB | 223.6 percent |
| zoekt | no result, killed at the 6 GB memory limit or the 240 s step limit while indexing | | |
| fastripgrep (frg) | killed at the 6 GB memory limit while indexing | | |
| hypergrep | killed at the 6 GB memory limit on the first search | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | scant (daemon) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 9.2 | 272.4 | 256.4 | 435.0 | 1,039.8 | 561.4 | 651.9 | 943.7 | 9,210.1 | 42.3 | 321.3 | 268.8 | 361.0 | n/a | n/a | n/a | 2,959.5 |
| literal, rare | 32.9 | 232.3 | 257.0 | 456.1 | 956.0 | 515.3 | 499.9 | 946.7 | 7,762.1 | 25.6 | 212.5 | 89.9 | 277.7 | n/a | n/a | n/a | 2,694.7 |
| literal, phrase | 5.4 | 260.1 | 248.0 | 473.2 | 982.9 | 589.2 | 531.1 | 917.6 | 8,304.6 | 30.7 | 75.5 | 128.1 | 308.9 | n/a | n/a | n/a | 2,798.0 |
| literal, three words | 6.1 | 248.0 | 256.0 | 477.0 | 986.2 | 555.3 | 540.7 | 928.0 | 8,735.3 | 50.7 | 165.4 | 175.3 | 334.8 | n/a | n/a | n/a | 2,730.5 |
| literal, no match | 3.5 | 261.1 | 241.5 | 461.9 | 1,014.8 | 523.6 | 468.2 | 947.9 | 8,389.4 | 21.0 | 3.8 | 84.4 | 254.2 | n/a | n/a | n/a | 2,699.5 |
| regex | 10.6 | 294.1 | 268.7 | 561.6 | 1,338.7 | 509.5 | 865.0 | 4,244.7 | 8,631.2 | 65.8 | 388.3 | 332.2 | 321.8 | n/a | n/a | n/a | 3,265.7 |

### Output in estimated tokens (bytes / 4)

| Query | scant (daemon) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 572 | 537 | 980,610 | 960,579 | 960,355 | 980,610 | 960,581 | 960,579 | 960,372 | 1,651,124 | 1,657,026 | 942,464 | 980,564 | n/a | n/a | n/a | 990,610 |
| literal, rare | 998 | 910 | 8,024 | 7,923 | 7,923 | 8,024 | 8,100 | 8,100 | 8,100 | 10,891 | 9,424 | 7,846 | 8,024 | n/a | n/a | n/a | 6,276 |
| literal, phrase | 572 | 439 | 82,025 | 80,213 | 80,236 | 82,025 | 80,214 | 80,213 | 80,130 | 145,525 | 145,525 | 78,498 | 82,025 | n/a | n/a | n/a | 82,929 |
| literal, three words | 521 | 440 | 67,316 | 65,482 | 65,482 | 67,316 | 65,511 | 65,511 | 65,503 | 128,676 | 128,738 | 63,763 | 67,308 | n/a | n/a | n/a | 68,255 |
| literal, no match | 2 | 11 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | n/a | n/a | 0 |
| regex | 774 | 650 | 53,532 | 52,577 | 52,494 | 0 | 52,578 | 52,577 | 52,493 | 88,304 | 88,048 | 51,525 | 53,531 | n/a | n/a | n/a | 54,050 |

## rust-std

3,610 files, 72 MB. Median of 5 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| scant (daemon) | 0.5 s | 2 MB | 3.5 percent |
| scant (no index) | no index | | |
| ripgrep | no index | | |
| ugrep | no index | | |
| The Silver Searcher (ag) | no index | | |
| platinum searcher (pt) | no index | | |
| sift | no index | | |
| git grep (no index) | no index | | |
| GNU grep | no index | | |
| ack | no index | | |
| qgrep | 0.1 s | 12 MB | 16.8 percent |
| codesearch (csearch) | 0.4 s | 8 MB | 10.4 percent |
| tgrep (Microsoft) | 0.5 s | 36 MB | 49.5 percent |
| fast-grep (fgr) | 2.8 s | 177 MB | 246.3 percent |
| zoekt | 2.1 s | 142 MB | 197.5 percent |
| fastripgrep (frg) | 16.0 s | 119 MB | 165.8 percent |
| hypergrep | no index | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | scant (daemon) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 4.1 | 12.0 | 9.7 | 14.9 | 31.6 | 15.6 | 19.5 | 28.6 | 80.9 | 223.4 | 4.6 | 8.1 | 7.1 | 7.7 | 97.6 | 13.5 | 111.2 | 85.4 |
| literal, rare | 6.2 | 15.0 | 9.9 | 15.9 | 30.5 | 15.3 | 17.6 | 27.7 | 55.4 | 213.9 | 3.4 | 2.6 | 4.2 | 6.7 | 25.6 | 15.5 | 106.6 | 84.7 |
| literal, phrase | 2.1 | 12.3 | 9.7 | 14.7 | 32.9 | 15.7 | 20.0 | 27.8 | 69.3 | 226.6 | 3.5 | 1.5 | 3.9 | 6.6 | 25.7 | 11.5 | 105.7 | 90.6 |
| literal, three words | 3.2 | 10.6 | 10.0 | 16.7 | 30.9 | 16.3 | 18.3 | 29.9 | 71.0 | 238.1 | 6.2 | 12.1 | 9.9 | 8.8 | 57.1 | 13.5 | 120.1 | 89.9 |
| literal, no match | 1.8 | 12.2 | 9.5 | 17.0 | 30.7 | 15.6 | 16.1 | 29.0 | 62.1 | 220.2 | 2.6 | 1.4 | 4.0 | 8.2 | 25.0 | 11.4 | 107.9 | 83.5 |
| regex | 5.0 | 13.3 | 13.7 | 63.7 | 36.4 | 15.2 | 32.3 | 97.0 | 68.0 | 219.4 | 5.5 | 10.8 | 8.3 | 8.4 | 87.6 | 15.0 | 121.2 | 96.1 |

### Output in estimated tokens (bytes / 4)

| Query | scant (daemon) | scant (no index) | ripgrep | ugrep | The Silver Searcher (ag) | platinum searcher (pt) | sift | git grep (no index) | GNU grep | ack | qgrep | codesearch (csearch) | tgrep (Microsoft) | fast-grep (fgr) | zoekt | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| literal, common | 779 | 787 | 2,218 | 2,173 | 2,173 | 2,218 | 2,173 | 2,173 | 2,218 | 2,173 | 3,388 | 3,388 | 2,128 | 2,218 | 348,619 | 3,388 | 4,355 | 2,240 |
| literal, rare | 29 | 37 | 29 | 29 | 29 | 29 | 29 | 29 | 29 | 29 | 42 | 42 | 28 | 29 | 29 | 42 | 53 | 30 |
| literal, phrase | 2 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| literal, three words | 447 | 404 | 3,419 | 3,316 | 3,316 | 3,419 | 3,316 | 3,316 | 3,419 | 3,316 | 6,110 | 6,110 | 3,222 | 3,419 | 388,325 | 6,110 | 8,335 | 3,471 |
| literal, no match | 2 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| regex | 772 | 780 | 1,913 | 1,877 | 1,877 | 0 | 1,877 | 1,877 | 1,913 | 1,877 | 2,836 | 2,836 | 1,839 | 1,913 | 63,864 | 2,836 | 3,599 | 1,930 |

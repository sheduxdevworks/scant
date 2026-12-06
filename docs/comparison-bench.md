# Benchmark against other code search tools

Measured with bench/compare.py, one tool at a time, each inside a 6 GB memory limit. The tools were installed from their public repositories with cargo, at the versions shown in their own --version output on 2026-12-06.

What was and was not measured, so the table is read fairly.

* tgrep (Microsoft) was run as plain `tgrep PATTERN` after `tgrep index`. Its `serve` mode keeps an index resident and is designed to be faster, it was not started here.
* fast-grep (fgr) was run after `fgr index`. Its `daemon` mode was not started.
* ix has an index mode that needs a shard built by its `ixd` service. It was run without a shard, so it is a plain scan here.
* fastripgrep (frg) and hypergrep were killed by the 6 GB memory limit on the 2.8 GB tree, so they have no numbers there. They may finish with more memory. The limit exists because an earlier run of all tools at once exhausted this 32 GB machine.
* scant (daemon) was run with its daemon already started, which is how scant is meant to be used. The comparison is therefore daemon against no daemon for the others. The index size and build time columns are the fair comparison of cost.
* Output tokens are what each tool prints with its default settings. scant caps its output on purpose and the others print every match.

## cargo-registry

154,789 files, 2,870 MB. Median of 3 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| ripgrep | no index | | |
| scant (no index) | no index | | |
| scant (daemon) | 9.8 s | 99 MB | 3.4 percent |
| tgrep (Microsoft) | 23.1 s | 1,441 MB | 50.2 percent |
| fast-grep (fgr) | 137.2 s | 6,419 MB | 223.6 percent |
| fastripgrep (frg) | killed at the 6 GB memory limit while indexing | | |
| hypergrep | killed at the 6 GB memory limit on the first search | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | ripgrep | scant (no index) | scant (daemon) | tgrep (Microsoft) | fast-grep (fgr) | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|
| literal, common | 256.4 | 272.4 | 9.2 | 268.8 | 361.0 | n/a | n/a | 2,959.5 |
| literal, rare | 257.0 | 232.3 | 32.9 | 89.9 | 277.7 | n/a | n/a | 2,694.7 |
| literal, phrase | 248.0 | 260.1 | 5.4 | 128.1 | 308.9 | n/a | n/a | 2,798.0 |
| literal, three words | 256.0 | 248.0 | 6.1 | 175.3 | 334.8 | n/a | n/a | 2,730.5 |
| literal, no match | 241.5 | 261.1 | 3.5 | 84.4 | 254.2 | n/a | n/a | 2,699.5 |
| regex | 268.7 | 294.1 | 10.6 | 332.2 | 321.8 | n/a | n/a | 3,265.7 |

### Output in estimated tokens (bytes / 4)

| Query | ripgrep | scant (no index) | scant (daemon) | tgrep (Microsoft) | fast-grep (fgr) | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|
| literal, common | 980,610 | 537 | 572 | 942,464 | 980,564 | n/a | n/a | 990,610 |
| literal, rare | 8,024 | 910 | 998 | 7,846 | 8,024 | n/a | n/a | 6,276 |
| literal, phrase | 82,025 | 439 | 572 | 78,498 | 82,025 | n/a | n/a | 82,929 |
| literal, three words | 67,316 | 440 | 521 | 63,763 | 67,308 | n/a | n/a | 68,255 |
| literal, no match | 0 | 11 | 2 | 0 | 0 | n/a | n/a | 0 |
| regex | 53,532 | 650 | 774 | 51,525 | 53,531 | n/a | n/a | 54,050 |

## rust-std

3,610 files, 72 MB. Median of 5 warm runs.

### Index cost

| Tool | Build time | Index size | Index as share of source |
|---|---|---|---|
| ripgrep | no index | | |
| scant (no index) | no index | | |
| scant (daemon) | 0.5 s | 2 MB | 3.5 percent |
| tgrep (Microsoft) | 0.5 s | 36 MB | 49.5 percent |
| fast-grep (fgr) | 2.8 s | 177 MB | 246.3 percent |
| fastripgrep (frg) | 16.0 s | 119 MB | 165.8 percent |
| hypergrep | no index | | |
| ix (no shard) | no index | | |

### Search time in milliseconds

| Query | ripgrep | scant (no index) | scant (daemon) | tgrep (Microsoft) | fast-grep (fgr) | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|
| literal, common | 9.7 | 12.0 | 4.1 | 7.1 | 7.7 | 13.5 | 111.2 | 85.4 |
| literal, rare | 9.9 | 15.0 | 6.2 | 4.2 | 6.7 | 15.5 | 106.6 | 84.7 |
| literal, phrase | 9.7 | 12.3 | 2.1 | 3.9 | 6.6 | 11.5 | 105.7 | 90.6 |
| literal, three words | 10.0 | 10.6 | 3.2 | 9.9 | 8.8 | 13.5 | 120.1 | 89.9 |
| literal, no match | 9.5 | 12.2 | 1.8 | 4.0 | 8.2 | 11.4 | 107.9 | 83.5 |
| regex | 13.7 | 13.3 | 5.0 | 8.3 | 8.4 | 15.0 | 121.2 | 96.1 |

### Output in estimated tokens (bytes / 4)

| Query | ripgrep | scant (no index) | scant (daemon) | tgrep (Microsoft) | fast-grep (fgr) | fastripgrep (frg) | hypergrep | ix (no shard) |
|---|---|---|---|---|---|---|---|---|
| literal, common | 2,218 | 787 | 779 | 2,128 | 2,218 | 3,388 | 4,355 | 2,240 |
| literal, rare | 29 | 37 | 29 | 28 | 29 | 42 | 53 | 30 |
| literal, phrase | 0 | 10 | 2 | 0 | 0 | 0 | 0 | 0 |
| literal, three words | 3,419 | 404 | 447 | 3,222 | 3,419 | 6,110 | 8,335 | 3,471 |
| literal, no match | 0 | 10 | 2 | 0 | 0 | 0 | 0 | 0 |
| regex | 1,913 | 780 | 772 | 1,839 | 1,913 | 2,836 | 3,599 | 1,930 |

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

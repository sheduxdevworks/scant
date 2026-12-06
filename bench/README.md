# bench

Scripts that produce every number in the docs. Run them one tool at a time on a quiet machine.

| File | What it does |
| --- | --- |
| `bench.py` | Times ripgrep, GNU grep and scant (no index, cache first run, cache, daemon) on one corpus. Writes `results/<corpus>.json`. |
| `report.py` | Turns `results/*.json` into `docs/benchmarks.md` and the SVG charts. |
| `compare.py` | Runs scant against other code search tools on one corpus. Writes `results-compare/<corpus>.json`. |
| `report_compare.py` | Turns `results-compare/*.json` into `docs/comparison-bench.md`. |
| `compare-notes.md` | How each tool was installed and run, and what was not measured. |

Big trees can use a lot of memory with some tools. Run each one inside a memory limit, as below.

```sh
systemd-run --user --scope -p MemoryMax=6G python3 bench/bench.py ~/.cargo/registry/src/index.crates.io-*
python3 bench/report.py
```

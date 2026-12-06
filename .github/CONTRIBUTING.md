# Contributing

1. Fork and branch.
2. `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
3. `bash scripts/smoke.sh target/release/scant` after a release build. It runs the index, daemon and freshness checks end to end.
4. If you change search speed or output, rerun `python3 bench/bench.py CORPUS` and `python3 bench/report.py`, and say what changed.
5. Open a pull request with the reason for the change.

Design notes and the numbers behind them are in [docs/design.md](../docs/design.md). Please keep one rule. The index path must never produce a false negative.

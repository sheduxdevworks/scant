# scripts

* `smoke.sh` is the end to end check that CI runs on every platform after a release build. It covers the index, the daemon, freshness after edits, the automatic cache and the agent skill.

```sh
cargo build --release
bash scripts/smoke.sh target/release/scant
```

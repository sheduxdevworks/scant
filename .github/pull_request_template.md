## What and why

## How it was checked

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] `bash scripts/smoke.sh target/release/scant`
- [ ] Index changes keep zero false negatives
- [ ] Docs and CHANGELOG updated if behaviour changed

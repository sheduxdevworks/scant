# Releasing

Maintainers only.

1. Update `version` in `Cargo.toml` and add a section to `CHANGELOG.md`.
2. `cargo build --release --locked` once so `Cargo.lock` is current. Commit.
3. Tag and push.

```sh
git tag v0.1.1
git push origin v0.1.1
```

The release workflow then does everything.

* Checks that the tag equals the version in `Cargo.toml`.
* Builds six targets (Linux musl x86_64 and aarch64, macOS Intel and Apple Silicon, Windows x86_64 and ARM64).
* Packages archives, writes `SHA256SUMS`, creates the GitHub release with generated notes, and attaches `install.sh` and `install.ps1`.
* Publishes to crates.io when the `CARGO_REGISTRY_TOKEN` secret exists.
* Builds a multi-arch container and pushes it to `ghcr.io/sheduxdevworks/scant`.

## One time setup

* crates.io. Create an API token with publish rights and save it as the repository secret `CARGO_REGISTRY_TOKEN`.
* Pages. Settings, Pages, source GitHub Actions. The `pages.yml` workflow publishes `site/`.
* Packages. The container is public once you set its visibility in the package settings after the first push.

## Checks before tagging

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --release
cargo package --list
bash scripts/smoke.sh target/release/scant
```

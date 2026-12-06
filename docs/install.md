# Install

## Linux and macOS

```sh
curl -fsSL https://sheduxdevworks.github.io/scant/install.sh | sh
```

The script picks the right build for your CPU, downloads it from the latest GitHub release, verifies the SHA256 checksum, and installs `scant` into `~/.local/bin`. On Linux it always installs the static musl build, so it runs on any distribution including Alpine.

Variables you can set before the command.

| Variable | Meaning | Default |
|---|---|---|
| `SCANT_VERSION` | Version without the leading v | latest |
| `SCANT_INSTALL_DIR` | Target folder | `~/.local/bin` |
| `SCANT_SKILL=1` | Also install the agent skill | off |
| `SCANT_HOOK=1` | Also install the Claude Code hook, see docs/agents.md | off |

## Windows 10, Windows 11, Windows Server

Run in PowerShell.

```powershell
irm https://sheduxdevworks.github.io/scant/install.ps1 | iex
```

The script works in Windows PowerShell 5.1 (the default on Server 2016 to 2022) and in PowerShell 7. It forces TLS 1.2, verifies the checksum, installs `scant.exe` into `%LOCALAPPDATA%\Programs\scant`, and adds that folder to your user PATH. It needs no administrator rights.

## With Rust

```sh
cargo binstall scant     # prebuilt binary, no compile
cargo install scant      # build from source, needs Rust 1.91 or newer
```

## Docker

```sh
docker run --rm -v "$PWD":/work ghcr.io/sheduxdevworks/scant "pattern" .
```

The image is a static binary on `scratch`. It is meant for CI and one-off use. The index daemon is not useful inside a short lived container.

## Manual download

Every release has plain archives for each platform, plus `SHA256SUMS`.

| Platform | Asset |
|---|---|
| Linux x86_64 | `scant-x86_64-unknown-linux-musl.tar.gz` |
| Linux aarch64 | `scant-aarch64-unknown-linux-musl.tar.gz` |
| macOS Intel | `scant-x86_64-apple-darwin.tar.gz` |
| macOS Apple Silicon | `scant-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `scant-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `scant-aarch64-pc-windows-msvc.zip` |

## Check it works

```sh
scant --version
scant "fn main" .
```

## Uninstall

Delete the binary. If you used an index, delete the `.scant` folder in each indexed root. If you installed the skill, delete `~/.claude/skills/scant`.

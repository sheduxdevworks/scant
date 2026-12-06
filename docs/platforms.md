# Platforms

CI runs on every push. Each job builds in release mode, runs the unit tests, and then runs `scripts/smoke.sh`. The smoke test creates a small tree, searches it, builds an index, starts the daemon, checks that a new file and an edit are found, stops the daemon, checks that an edit made while no daemon ran is found after a restart, and installs the agent skill.

| CI job | What it stands for |
|---|---|
| ubuntu-latest | Linux x86_64 |
| ubuntu-24.04-arm | Linux aarch64 |
| macos-latest | macOS on Apple Silicon |
| macos-15-intel | macOS on Intel |
| windows-2022 | Windows Server 2022 and Windows 10 and 11 desktop APIs |
| windows-2025 | Windows Server 2025 |
| windows-11-arm | Windows 11 on ARM64 |

Release builds use static musl on Linux, so one binary runs on Debian, Ubuntu, Fedora, Arch, Alpine and others, with no glibc requirement.

After each release a job runs the real installers. `install.sh` on Linux and macOS, and `install.ps1` in Windows PowerShell 5.1 on Windows Server 2022 and 2025.

## What differs per OS

| | Linux | macOS | Windows |
|---|---|---|---|
| File watching | inotify | FSEvents | ReadDirectoryChangesW |
| Daemon start | new process group | new process group | detached, no console window |
| Daemon transport | loopback TCP with token | loopback TCP with token | loopback TCP with token |
| Token file permission | owner only | owner only | user profile ACL of the project folder |

On Windows the token file inherits the folder permissions, because there is no single owner only mode bit. Keep indexed projects under your user profile if other users share the machine.

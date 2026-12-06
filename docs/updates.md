# Updates

scant tells people when a new version exists and never installs anything without a yes.

## How it behaves

* **Only at a terminal.** If output is piped, or a CI variable is set, or an AI agent runs scant, there is no network call and no extra output.
* **Once a day.** The check runs at most once every 24 hours, beside the search, and never delays it. At a terminal it can add up to two seconds on that one run if GitHub is slow.
* **Release notes first.** When a newer version is known, the next run at a terminal shows the first lines of the release notes and asks.

```text
scant 0.2.0 is available, you have 0.1.0.
  Faster index builds
  New --json fields
Update now? [y]es, [n]ot now, [s]kip this version:
```

* `y` updates. `n` asks again tomorrow. `s` stays quiet about that version.
* Nothing runs in the background after the command ends. No service, no startup entry.

## Commands

| Command | Effect |
|---|---|
| `scant --check-update` | Check now, print the notes, never prompt. Works in scripts |
| `scant --update` | Update now |
| `SCANT_NO_UPDATE_CHECK=1` | Turn the check off for good, set it in your shell profile |

## What an update does

It re-runs the official installer for your platform, so the download is checked against the release SHA256 before it replaces the binary. On Windows the running file is renamed to `scant.exe.old` first and removed on the next run, or put back if the install fails. A copy installed with `cargo install` is not touched, scant tells you to run `cargo install scant` instead.

## What it needs

`curl` on the PATH. It ships with macOS, nearly every Linux distribution, Windows 10 and later, and Windows Server 2019 and later. Without curl the check is skipped silently.

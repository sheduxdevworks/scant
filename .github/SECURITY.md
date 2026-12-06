# Security policy

## Reporting a vulnerability

Please do not open a public issue. Use GitHub private vulnerability reporting on this repository (Security tab, Report a vulnerability). Include the version, the platform and steps to reproduce.

You will get a first answer within 7 days.

## Scope that matters most

* The index must never hide a file that matches. A false negative is treated as a bug with high priority.
* The daemon listens on 127.0.0.1 only and requires a random token stored in `.scant/daemon`. Anything that lets another local user or a remote host query it is a vulnerability.
* The installers verify a SHA256 checksum before installing. Anything that bypasses it is a vulnerability.
* The MCP server only reads below the folder it was started in. A `path` or `file` argument that reaches outside it, through `..`, an absolute path or a symlink, is refused. Anything that gets around this is a vulnerability.
* The search cache in the user cache folder is readable by its owner only on Unix (0700), because it holds file names and trigram filters of private trees.
* The Claude Code hook only reads the tool call it is given and prints a decision. It never runs the command.

## Supported versions

Only the latest release.

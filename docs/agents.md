# Use with AI agents

## Claude Code

```sh
scant --install-skill
```

This writes `~/.claude/skills/scant/SKILL.md`. Claude Code then reads the skill description, and uses scant for code and text searches instead of grep or rg. For one project only, run `scant --install-skill=.claude/skills` inside it.

## Any other agent

```sh
scant --print-skill
```

Paste the output into the rules file your agent reads (AGENTS.md, .cursorrules, a system prompt). If you want the shortest possible rule, this is enough.

```text
For code search use scant, not grep or rg. Default: scant "pattern" [path].
-c for counts, -l for file names, -t rust or -g '*.ts' to narrow.
Read the footer. "+N more" means read the file. "partial" means counts are lower bounds.
On a big tree run once: scant --build-index=. && scant --daemon=.
```

## Why the skill is small

A skill sits in the context window for the whole session. The scant skill is about 40 lines on purpose. It names one default command, when to build the index, and how to read the footer. Everything else is in `scant --help`.

## Tips for agent authors

* Prefer `-c` and `-l` for questions like "is X used anywhere". They are exact, fast and tiny.
* Narrow first with `-t`, `-g` and `-w`. Raising `-n` or `-b` brings the token cost back.
* Treat `partial:` as a signal to narrow the query, not to retry the same search with `--all`.
* The daemon needs no configuration. Start it once per repository and forget it. It stops after 30 idle minutes.

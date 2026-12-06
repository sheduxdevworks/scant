# Use with AI agents

## Paste this prompt into your agent

Works in Claude Code, Codex, Cursor, Gemini CLI, Aider and any agent that can run shell commands.

```text
Install scant, a code search CLI, and use it for every code or text search from now on.

1. Run `scant --version`. If it is missing, install it.
   - macOS or Linux: `curl -fsSL https://sheduxdevworks.github.io/scant/install.sh | sh`
   - Windows PowerShell: `irm https://sheduxdevworks.github.io/scant/install.ps1 | iex`
   - Rust users: `cargo binstall scant`
   Make sure the install folder is on PATH, then run `scant --version` again.
2. Teach yourself to use it.
   - Claude Code: run `scant --install-skill` and `scant --install-hook`. The hook makes every grep and rg search go to scant from now on.
   - Any other agent: run `scant --print-skill` and add the output to my rules file (AGENTS.md, CLAUDE.md, .cursorrules or your system prompt).
3. From now on use `scant "pattern" [path]` instead of grep or rg. Use `-c` for counts, `-l` for file names, `-t rust` or `-g '*.ts'` to narrow, `-C 3` for context, `--json` when you need to parse the result. Read the footer, it tells you what was cut.
4. Nothing else is needed. On a repository with more than 20,000 files scant builds a small cache after the first search. For the fastest searches there, run once in its root `scant --build-index=. && scant --daemon=.`
5. Check it works by running `scant "fn main" .` or any pattern that exists here, and tell me what you did and what the result was.
```

## Claude Code

```sh
scant --install-skill
```

This writes `~/.claude/skills/scant/SKILL.md`. Claude Code then reads the skill description and uses scant for code and text searches instead of grep or rg. For one project only, run `scant --install-skill=.claude/skills` inside it.

### The hook, so it is every time

A skill is a hint. Out of habit an agent still runs `grep -rn` now and then, and each of those prints the whole match list into the context. The hook makes the switch permanent.

```sh
scant --install-hook                              # ~/.claude/settings.json, all projects
scant --install-hook=.claude/settings.json        # this project only
scant --uninstall-hook                            # undo
```

It adds one `PreToolUse` entry for the Bash and Grep tools that runs `scant --hook`. Other settings and other hooks stay as they are, the old file is kept as `settings.json.scant-bak`, and running it twice does not add a second entry. Restart Claude Code or open `/hooks` once so it loads the change.

Before each call the hook reads the command and decides.

* A file search is turned away. That covers grep, egrep, fgrep, rg, ag, ack, ugrep and git grep, also behind `cd x &&`, `sudo`, `xargs`, `find -exec`, `bash -c` and `$( )`, and the built-in Grep tool. The agent sees the reason with the scant command that does the same search, such as `grep -rn "fn main" src` becoming `scant 'fn main' src`. Flags carry over (`-i`, `-w`, `-F`, `-l`, `-c`, `-o`, `-A`, `-B`, `-C`, `-m`, `--include`, `-g`, `-t`) and basic grep regex is rewritten for scant.
* grep on another command's output runs as before, such as `cargo test | grep FAIL` or `ls | rg foo`. So does grep on standard input, `--help`, `--version`, `rg --files` and `git grep` on an older revision.
* Anything the hook cannot read is let through, so a broken hook never stops the agent.

Tested in a fresh `claude -p` session, with the normal tools and with Code Mode, where shell calls from the REPL also go through the Bash hook. Both times the grep call was turned away and the agent got the scant command.

One check takes about 1.5 ms on Linux, starting the process included. To turn it off for a while without uninstalling it, start Claude Code with `SCANT_HOOK=off` in its environment. Setting it inside a command does nothing, because the hook runs before the command.

The reason also says that scant skips hidden and gitignored files and that `--hidden --no-ignore` searches them, since `grep -r` does. On Windows the hook is installed the same way but has not been tried in a real session yet.

Other agents have no hook API that scant can rely on yet, so for them the skill or the rules file is the way.

## Oh My Pi (omp)

omp is a coding agent with its own in-process grep tool. Its README says it reads `AGENTS.md`, `CLAUDE.md` and skills from `.claude/` or `.agents/` in the project. So one of these should work.

```sh
scant --install-skill=.claude/skills    # project skill, read from .claude/
scant --print-skill >> AGENTS.md        # or add the guide to AGENTS.md
```

The agent then runs scant through its shell tool. Not tested here yet, this is based on omp's README only. omp's built-in grep is not a command line tool, so it is not part of the benchmarks.

## Any other agent

```sh
scant --print-skill
```

Paste the output into the rules file your agent reads (AGENTS.md, .cursorrules, a system prompt). The shortest useful rule is this.

```text
For code search use scant, not grep or rg. Default: scant "pattern" [path].
-c for counts, -l for file names, -t rust or -g '*.ts' to narrow, -C 3 for context.
Read the footer. "+N more" means read the file. "partial" means counts are lower bounds.
On a big tree run once: scant --build-index=. && scant --daemon=.
```

## Machine readable output

`scant --json PATTERN` prints one JSON object per line. File objects first, then one summary object.

```json
{"type":"file","path":"src/a.rs","count":3,"definitions":1,"hits":[{"line":4,"rows":[{"line":4,"kind":"match","text":"let x = foo(1);"}]}]}
{"type":"summary","files":1,"matches":3,"partial":false,"skipped":{"binary":0,"minified":0,"large":0,"generated":0}}
```

Rows with `"kind":"context"` appear when you pass `-A`, `-B` or `-C`. The same caps as the text output apply (`-n`, `-m`, `-W`).

## Files for agents that read the web

* `llms.txt` is a short index of the docs. https://sheduxdevworks.github.io/scant/llms.txt
* `llms-full.txt` is the whole documentation in one file. https://sheduxdevworks.github.io/scant/llms-full.txt

## Why the skill is small

A skill sits in the context window for the whole session. The scant skill is about 40 lines on purpose. It names one default command, when to build the index, and how to read the footer. Everything else is in `scant --help`.

## Tips for agent authors

* Prefer `-c` and `-l` for questions like "is X used anywhere". They are exact, fast and tiny.
* Narrow first with `-t`, `-g` and `-w`. Raising `-n` or `-b` brings the token cost back.
* Treat `partial:` as a signal to narrow the query, not to retry the same search with `--all`.
* Use `-C` with a small number after you know which file matters.
* The daemon needs no configuration. Start it once per repository and forget it. It stops after 30 idle minutes.

use crate::search::render::Output;
use crate::search::{Limits, Query, Show};
use crate::walk::WalkSpec;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "scant", version, about = "Token-lean code search")]
pub struct Args {
    /// Regex (or literal with -F). Smart case unless -i or -s is given.
    #[arg(required_unless_present_any = ["build_index", "daemon", "daemon_stop", "serve", "install_skill", "print_skill", "update", "check_update", "refresh_cache", "hook", "install_hook", "uninstall_hook", "def", "callers", "callees", "outline", "impact", "graph", "deps", "map", "mcp"])]
    pub pattern: Option<String>,
    /// Files or directories to search.
    #[arg(default_value = ".")]
    pub paths: Vec<PathBuf>,
    /// Treat the pattern as a literal string.
    #[arg(short = 'F', long)]
    pub fixed: bool,
    /// Case insensitive.
    #[arg(short = 'i', long)]
    pub ignore_case: bool,
    /// Case sensitive.
    #[arg(short = 's', long)]
    pub case_sensitive: bool,
    /// Match whole words only.
    #[arg(short = 'w', long)]
    pub word: bool,
    /// Perl-style engine with lookaround and backreferences. UTF-8 files only.
    #[arg(short = 'P', long)]
    pub pcre: bool,
    /// Let matches span lines.
    #[arg(short = 'U', long)]
    pub multiline: bool,
    /// Show each match replaced by TEXT ($1 for groups). Files are never changed.
    #[arg(short = 'r', long, value_name = "TEXT")]
    pub replace: Option<String>,
    /// Show only the matched parts.
    #[arg(short = 'o', long)]
    pub only_matching: bool,
    /// Lines of context after each match.
    #[arg(short = 'A', long, value_name = "N", default_value_t = 0)]
    pub after: usize,
    /// Lines of context before each match.
    #[arg(short = 'B', long, value_name = "N", default_value_t = 0)]
    pub before: usize,
    /// Lines of context before and after each match.
    #[arg(short = 'C', long, value_name = "N", default_value_t = 0)]
    pub context: usize,
    /// One JSON object per line. Easy for programs and agents to parse.
    #[arg(long)]
    pub json: bool,
    /// Glob filter, repeatable. Prefix with ! to exclude.
    #[arg(short = 'g', long = "glob")]
    pub globs: Vec<String>,
    /// File type filter, repeatable (rust, js, py, ...).
    #[arg(short = 't', long = "type")]
    pub types: Vec<String>,
    /// Max matches printed in total.
    #[arg(short = 'n', long, default_value_t = 40)]
    pub max: usize,
    /// Output budget in approximate tokens (4 chars each).
    #[arg(short = 'b', long, default_value_t = 1200)]
    pub budget: usize,
    /// Max matches printed per file.
    #[arg(short = 'm', long, default_value_t = 5)]
    pub per_file: usize,
    /// Max characters per printed line.
    #[arg(short = 'W', long, default_value_t = 140)]
    pub width: usize,
    /// Print only match counts per file.
    #[arg(short = 'c', long)]
    pub count: bool,
    /// Print only matching file paths.
    #[arg(short = 'l', long)]
    pub files: bool,
    /// Search hidden files.
    #[arg(long)]
    pub hidden: bool,
    /// Ignore .gitignore rules and built-in skip lists.
    #[arg(long)]
    pub no_ignore: bool,
    /// Build a trigram index of ROOT (default .). Later searches below it skip files the index rules out.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = ".", value_name = "ROOT")]
    pub build_index: Option<PathBuf>,
    /// Start a background daemon that keeps the index in memory (builds the index if missing). Exits after 30 idle minutes.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = ".", value_name = "ROOT")]
    pub daemon: Option<PathBuf>,
    /// Stop the daemon of ROOT.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = ".", value_name = "ROOT")]
    pub daemon_stop: Option<PathBuf>,
    #[arg(long, hide = true)]
    pub serve: Option<PathBuf>,
    /// Build the search cache of ROOT now. Searches start this in the background on their own.
    #[arg(long, require_equals = true, value_name = "ROOT", hide = true)]
    pub refresh_cache: Option<PathBuf>,
    /// Install the agent skill to DIR/scant/SKILL.md (default ~/.claude/skills).
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "", value_name = "DIR")]
    pub install_skill: Option<String>,
    /// Make Claude Code use scant instead of grep and rg, for good: adds a hook to FILE (default ~/.claude/settings.json).
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "", value_name = "FILE")]
    pub install_hook: Option<String>,
    /// Remove the hook that --install-hook added.
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "", value_name = "FILE")]
    pub uninstall_hook: Option<String>,
    /// Run as the hook: read a tool call on stdin, deny file searches with grep or rg.
    #[arg(long, hide = true)]
    pub hook: bool,
    /// Update scant to the latest release (re-runs the official installer, checksum verified).
    #[arg(long)]
    pub update: bool,
    /// Check for a newer release now and print its notes.
    #[arg(long)]
    pub check_update: bool,
    /// Print the agent skill and exit.
    #[arg(long)]
    pub print_skill: bool,
    /// Do not use an existing index.
    #[arg(long)]
    pub no_index: bool,
    /// Do not read or write the automatic search cache (also SCANT_NO_CACHE=1). The cache is local only.
    #[arg(long)]
    pub no_cache: bool,
    /// Remove every cap: no match limit, no line cut, no file skipping.
    #[arg(long)]
    pub all: bool,
    /// Where NAME is defined (tree-sitter, 12 languages).
    #[arg(long, value_name = "NAME", help_heading = "Code structure")]
    pub def: Option<String>,
    /// Who calls NAME, grouped by calling function.
    #[arg(long, value_name = "NAME", help_heading = "Code structure")]
    pub callers: Option<String>,
    /// What NAME calls, and where each callee is defined.
    #[arg(long, value_name = "NAME", help_heading = "Code structure")]
    pub callees: Option<String>,
    /// Definitions in FILE, nested.
    #[arg(long, value_name = "FILE", help_heading = "Code structure")]
    pub outline: Option<PathBuf>,
    /// Everything that calls NAME, directly or through others, up to --depth.
    #[arg(long, value_name = "NAME", help_heading = "Code structure")]
    pub impact: Option<String>,
    /// Call graph around NAME, callers and callees, up to --depth.
    #[arg(long, value_name = "NAME", help_heading = "Code structure")]
    pub graph: Option<String>,
    /// Import dependencies between modules (folders, cut to --depth).
    #[arg(long, help_heading = "Code structure")]
    pub deps: bool,
    /// Overview of an unknown tree: modules, size, languages and who uses whom.
    #[arg(long, help_heading = "Code structure")]
    pub map: bool,
    /// Levels for --impact and --graph, folder depth for --deps and --map.
    #[arg(long, default_value_t = 2, help_heading = "Code structure")]
    pub depth: usize,
    /// Output for --graph, --impact and --deps: text, mermaid, dot, json or html.
    #[arg(long, default_value = "text", help_heading = "Code structure")]
    pub format: String,
    /// Run as an MCP server on stdin and stdout, for agents.
    #[arg(long)]
    pub mcp: bool,
}

impl Args {
    /// The code structure command, if one was given. A pattern given with one
    /// is really a path, because structure commands take no pattern.
    pub fn structure(&self) -> Option<crate::graph::Command> {
        use crate::graph::Command;
        let cmd = if let Some(n) = &self.def {
            Command::Def(n.clone())
        } else if let Some(n) = &self.callers {
            Command::Callers(n.clone())
        } else if let Some(n) = &self.callees {
            Command::Callees(n.clone())
        } else if let Some(f) = &self.outline {
            Command::Outline(f.clone())
        } else if let Some(n) = &self.impact {
            Command::Impact(n.clone())
        } else if let Some(n) = &self.graph {
            Command::Graph(n.clone())
        } else if self.deps {
            Command::Deps
        } else if self.map {
            Command::Map
        } else {
            return None;
        };
        Some(cmd)
    }

    pub fn structure_ctx(&self) -> Result<crate::graph::Ctx, String> {
        let mut base = self.query();
        if let Some(p) = &self.pattern {
            let mut roots = vec![PathBuf::from(p)];
            roots.extend(self.paths.iter().filter(|r| r.as_os_str() != ".").cloned());
            base.walk.roots = roots;
        }
        Ok(crate::graph::Ctx {
            base,
            depth: self.depth,
            format: crate::graph::Format::parse(&self.format)?,
            budget_chars: self.limits().budget_chars,
        })
    }

    pub fn query(&self) -> Query {
        let pattern = self.pattern.clone().unwrap_or_default();
        let mut regex = if self.fixed {
            regex::escape(&pattern)
        } else {
            pattern.clone()
        };
        if self.word {
            regex = format!(r"\b(?:{regex})\b");
        }
        let smart = !self.case_sensitive && !pattern.chars().any(char::is_uppercase);
        let limits = self.limits();
        Query {
            regex,
            case_insensitive: self.ignore_case || smart,
            walk: WalkSpec {
                roots: self.paths.clone(),
                globs: self.globs.clone(),
                types: self.types.clone(),
                hidden: self.hidden,
                use_ignore: !self.no_ignore && !self.all,
                skip_noise: limits.skip_noise,
            },
            show: Show {
                perl: self.pcre,
                multiline: self.multiline,
                only_matching: self.only_matching,
                replace: self.replace.clone(),
                before: self.before.max(self.context),
                after: self.after.max(self.context),
            },
            use_index: !self.no_index,
            cache: !self.no_index && !self.no_cache && !crate::cache::disabled_by_env(),
            exact: self.all || self.count || self.files,
            limits,
        }
    }

    pub fn output(&self) -> Output {
        let l = self.limits();
        if self.files {
            Output::Files
        } else if self.count {
            Output::Count
        } else if self.json {
            Output::Json { max: l.max }
        } else {
            Output::Hits {
                max: l.max,
                budget_chars: l.budget_chars,
            }
        }
    }

    fn limits(&self) -> Limits {
        if self.all {
            return Limits {
                max: usize::MAX,
                per_file: usize::MAX,
                width: usize::MAX,
                budget_chars: usize::MAX,
                max_bytes: u64::MAX,
                skip_noise: false,
            };
        }
        Limits {
            max: self.max,
            per_file: self.per_file,
            width: self.width,
            budget_chars: self.budget.saturating_mul(4),
            max_bytes: 1 << 20,
            skip_noise: !self.no_ignore,
        }
    }
}

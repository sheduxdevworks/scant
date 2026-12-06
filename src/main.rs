mod agent;
mod cache;
mod cli;
mod graph;
mod index;
mod matcher;
mod noise;
mod plan;
mod search;
mod spawn;
mod stat;
mod update;
mod walk;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = cli::Args::parse();
    if args.update {
        return exit_with(update::run_update());
    }
    if args.check_update {
        return exit_with(update::check_now());
    }
    if args.print_skill {
        print!("{}", agent::skill::SKILL);
        return ExitCode::SUCCESS;
    }
    if let Some(dir) = &args.install_skill {
        return exit_with(agent::skill::install(dir));
    }
    if args.hook {
        agent::hook::run();
        return ExitCode::SUCCESS;
    }
    if let Some(file) = &args.install_hook {
        return exit_with(agent::hook::install(file));
    }
    if let Some(file) = &args.uninstall_hook {
        return exit_with(agent::hook::uninstall(file));
    }
    if let Some(root) = &args.build_index {
        return build_index(root);
    }
    if let Some(root) = &args.refresh_cache {
        return exit_with(cache::rebuild(root));
    }
    if let Some(root) = &args.serve {
        return exit_with(index::daemon::serve(root).map(|()| String::new()));
    }
    if let Some(root) = &args.daemon {
        return exit_with(index::daemon::start(root));
    }
    if let Some(root) = &args.daemon_stop {
        return exit_with(index::daemon::stop(root));
    }
    if args.mcp {
        return exit_with(agent::mcp::serve().map(|()| String::new()));
    }
    if let Some(cmd) = args.structure() {
        return match args.structure_ctx().and_then(|ctx| graph::run(&cmd, &ctx)) {
            Ok(text) => {
                let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), text.as_bytes());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("scant: {e}");
                ExitCode::from(2)
            }
        };
    }
    let update_check = update::on_start();
    let result = search::run(&args.query());
    if let Some(handle) = update_check {
        let _ = handle.join();
    }
    match result {
        Ok(report) => {
            // A reader that stops early (head, grep -q) is not an error.
            let out = search::render::render(&report, &args.output());
            let _ = std::io::Write::write_all(&mut std::io::stdout().lock(), out.as_bytes());
            if report.total_matches() == 0
                && !args.multiline
                && args.pattern.as_deref().is_some_and(|p| p.contains("\\n"))
            {
                eprintln!(
                    "scant: the pattern contains \\n, matches do not span lines unless you pass -U"
                );
            }
            if report.total_matches() > 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("scant: {e}");
            ExitCode::from(2)
        }
    }
}

fn build_index(root: &std::path::Path) -> ExitCode {
    match index::build(root) {
        Ok(s) => {
            println!(
                "indexed {}/{} files, {} grams ({} dropped as too common), index {} KB, source {} KB",
                s.indexed, s.files, s.grams, s.stops, s.index_bytes / 1024, s.source_bytes / 1024
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("scant: {e}");
            ExitCode::from(2)
        }
    }
}

fn exit_with(result: Result<String, String>) -> ExitCode {
    match result {
        Ok(msg) => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("scant: {e}");
            ExitCode::from(2)
        }
    }
}

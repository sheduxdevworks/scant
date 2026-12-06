mod cli;
mod render;
mod search;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = cli::Args::parse();
    match search::run(&args.query()) {
        Ok(report) => {
            print!("{}", render::render(&report, &args.output()));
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

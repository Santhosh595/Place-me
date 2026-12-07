//! The `place-me` binary: `start`, `sync`, `verify`, `backup`, `restore`,
//! `doctor`, `seed-demo` (PRD §6).
//!
//! Every subcommand works against the same resolved configuration and the same
//! database path, so `place-me doctor` diagnoses exactly what `place-me start`
//! will run with.

use std::process::ExitCode;

use place_me_cli::{run, Cli};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match Cli::parse(&args) {
        Ok(cli) => cli,
        Err(message) => {
            eprintln!("{message}");
            eprintln!();
            eprintln!("{}", Cli::usage());
            return ExitCode::from(2);
        }
    };

    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

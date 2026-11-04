//! The `career-os` binary: `start`, `sync`, `verify`, `backup`, `restore`,
//! `doctor`, `seed-demo` (PRD §6).
//!
//! Every subcommand works against the same resolved configuration and the same
//! database path, so `career-os doctor` diagnoses exactly what `career-os start`
//! will run with.

use std::path::PathBuf;
use std::process::ExitCode;

use career_os_cli::{run, Cli};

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

/// Resolves the workspace root, for `seed-demo`'s fixture paths.
#[allow(dead_code)]
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("cli lives in crates/cli")
        .to_path_buf()
}

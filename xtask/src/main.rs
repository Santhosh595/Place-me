//! Task runner for Place Me.
//!
//! One binary for the things that are awkward as shell aliases: a single `verify`
//! that runs everything CI runs, and a `perf` that measures the build so a
//! regression can be compared against a number rather than an impression.

mod perf;

use std::path::PathBuf;

fn main() {
    let root = project_root();
    let args: Vec<String> = std::env::args().skip(1).collect();

    let result = match args.first().map(String::as_str) {
        Some("perf") => perf::run(&root),
        Some("verify") => verify::run(&root),
        Some("size") => {
            println!(
                "target/: {:.0} MiB",
                perf::dir_size_mib(&root.join("target"))
            );
            Ok(())
        }
        Some(other) => {
            eprintln!("unknown task `{other}`");
            eprintln!();
            eprintln!("tasks:");
            eprintln!("  verify   fmt + clippy + test, the same set CI runs");
            eprintln!("  perf     measure build wall clock, CPU time and peak RSS");
            eprintln!("  size     report the target/ directory size");
            std::process::exit(2);
        }
        None => {
            eprintln!("usage: cargo run -p xtask -- <verify|perf|size>");
            std::process::exit(2);
        }
    };

    if let Err(e) = result {
        eprintln!("xtask failed: {e}");
        std::process::exit(1);
    }
}

/// The workspace root, derived from this crate's manifest directory.
///
/// Walking up rather than using the current directory, so `cargo run -p xtask`
/// works from anywhere inside the tree.
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}

/// The single command CI runs.
mod verify {
    use super::perf::measure;
    use std::path::Path;

    pub fn run(root: &Path) -> std::io::Result<()> {
        // Ordering matters: `fmt` and `clippy` fail fast and cost seconds, while
        // `test` costs minutes. Running the cheap checks first means a formatting
        // slip is reported in three seconds rather than after a full test run.
        let checks: &[(&str, &str, &[&str])] = &[
            ("cargo fmt --check", "cargo", &["fmt", "--all", "--check"]),
            (
                "cargo clippy -D warnings",
                "cargo",
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
            ),
            ("cargo test", "cargo", &["test", "--workspace"]),
        ];

        let mut failed = Vec::new();
        for (label, program, args) in checks {
            eprintln!("==> {label}");
            let m = measure(label, program, args, root);
            if !m.ok {
                failed.push(*label);
                // The output was captured, so replay it: a silent failure is worse
                // than a slow one. Without this the CI log shows only the label
                // and hides the actual clippy/test diagnostics.
                eprintln!("{}", m.command);
                eprint!("{}", m.output);
            }
        }

        if !failed.is_empty() {
            eprintln!();
            eprintln!("{} check(s) failed:", failed.len());
            for f in failed {
                eprintln!("  - {f}");
            }
            std::process::exit(1);
        }

        println!("all checks passed");
        Ok(())
    }
}

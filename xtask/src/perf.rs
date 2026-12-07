//! Build-time performance harness (PRD §15).
//!
//! The PRD asks for "no measurable performance regression" from the optimisation
//! pass. That claim is only worth anything if there is a number to compare against,
//! so this harness measures the four things that actually cost time in this
//! workspace and prints them in a stable, diffable form.
//!
//! Run with:
//!
//! ```text
//! cargo run -p xtask --release -- perf
//! ```
//!
//! Each metric is reported three ways: wall clock (what a developer feels),
//! instruction count via `/usr/bin/time` (what the CPU actually spent), and peak
//! RSS (what it cost in memory). The three disagree often enough that reporting only
//! one hides regressions.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// One measured command.
#[derive(Debug, Clone)]
pub struct Measurement {
    pub label: String,
    /// Wall clock, whole seconds.
    pub wall_secs: f64,
    /// User + system CPU seconds, from `getrusage`.
    pub cpu_secs: f64,
    /// Peak resident set size, MiB.
    pub peak_rss_mib: f64,
    /// Whether the command succeeded.
    pub ok: bool,
    /// The command line, for reproducing.
    pub command: String,
    /// Captured stdout+stderr, replayed on failure so CI logs show *why*
    /// a check failed instead of only its label.
    pub output: String,
}

impl Measurement {
    /// One line, in a format that diffs cleanly between runs.
    pub fn line(&self) -> String {
        format!(
            "{:<34} {:>7.2}s wall  {:>7.2}s cpu  {:>7.1} MiB peak  {}",
            self.label,
            self.wall_secs,
            self.cpu_secs,
            self.peak_rss_mib,
            if self.ok { "ok" } else { "FAILED" }
        )
    }

    /// CSV, for pasting into a spreadsheet to compare two runs.
    pub fn csv(&self) -> String {
        format!(
            "{},{:.2},{:.2},{:.1},{}",
            self.label, self.wall_secs, self.cpu_secs, self.peak_rss_mib, self.ok
        )
    }
}

/// Runs a command, measuring wall clock, CPU time and peak RSS.
///
/// Uses `/usr/bin/time -v` rather than measuring in-process: child CPU time and the
/// peak RSS of a compiler's children are not visible from `Instant`, and those are
/// the numbers that matter here.
pub fn measure(label: &str, program: &str, args: &[&str], cwd: &Path) -> Measurement {
    let started = Instant::now();

    // Capture rusage through `time`, which reports the whole child tree.
    // `/usr/bin/time` is Unix-only: on Windows (CI) it does not exist, so
    // spawning it failed every check instantly. There, run the command
    // directly and report wall time only (cpu/rss stay 0.0 below).
    #[cfg(unix)]
    let status = Command::new("/usr/bin/time")
        .arg("-f")
        .arg("%U %S %M")
        .arg(program)
        .args(args)
        .current_dir(cwd)
        .output();
    #[cfg(not(unix))]
    let status = Command::new(program).args(args).current_dir(cwd).output();

    let wall = started.elapsed().as_secs_f64();

    let (cpu, rss) = status
        .as_ref()
        .ok()
        .and_then(|out| parse_time_output(&out.stderr))
        .unwrap_or((0.0, 0.0));

    let ok = status.as_ref().map(|o| o.status.success()).unwrap_or(false);

    let output = status
        .as_ref()
        .map(|out| {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            text
        })
        .unwrap_or_default();

    Measurement {
        label: label.to_string(),
        wall_secs: wall,
        cpu_secs: cpu,
        peak_rss_mib: rss,
        ok,
        command: format!("{program} {}", args.join(" ")),
        output,
    }
}

/// Extracts `(user + system seconds, peak RSS KiB)` from `time -v` output.
fn parse_time_output(stderr: &[u8]) -> Option<(f64, f64)> {
    let text = String::from_utf8_lossy(stderr);
    let last = text
        .lines()
        .rfind(|l| l.contains(" %U") || l.contains(' '))?;
    let parts: Vec<f64> = last
        .split_whitespace()
        .filter_map(|p| p.parse::<f64>().ok())
        .collect();
    match parts.len() {
        // user, system, max_rss_kib
        3 => Some((parts[0] + parts[1], parts[2] / 1024.0)),
        _ => None,
    }
}

/// The metrics worth watching, in the order a developer runs them.
pub const METRICS: &[(&str, &str, &[&str])] = &[
    (
        "cargo build (all crates)",
        "cargo",
        &["build", "--workspace", "--all-targets"],
    ),
    (
        "cargo clippy",
        "cargo",
        &["clippy", "--workspace", "--all-targets"],
    ),
    (
        "cargo test (compile only)",
        "cargo",
        &["test", "--workspace", "--no-run"],
    ),
];

/// Target-directory size in MiB, the number that decides whether a developer's
/// disk fills up.
pub fn target_size_mib(root: &Path) -> f64 {
    dir_size_mib(&root.join("target"))
}

/// Recursive directory size in MiB.
///
/// `read_dir` errors are ignored rather than propagated: a permission-denied
/// subdirectory should not abort a size report.
pub fn dir_size_mib(path: &Path) -> f64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0.0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            total += dir_size_bytes(&entry.path());
        } else {
            total += meta.len();
        }
    }
    total as f64 / (1024.0 * 1024.0)
}

fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            total += dir_size_bytes(&entry.path());
        } else {
            total += meta.len();
        }
    }
    total
}

/// Binary size in MiB, for the release profile.
pub fn binary_size_mib(path: &Path) -> f64 {
    std::fs::metadata(path)
        .map(|m| m.len() as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0)
}

/// Runs the full suite and prints a report.
pub fn run(root: &Path) -> std::io::Result<()> {
    println!("Place Me build performance");
    println!("===========================");
    println!();

    let mut results = Vec::new();
    for (label, program, args) in METRICS {
        eprintln!("running {label} ...");
        let m = measure(label, program, args, root);
        println!("{}", m.line());
        results.push(m);
    }

    println!();
    println!("target/ size:          {:.0} MiB", target_size_mib(root));

    let release = root.join("target/release/place-me");
    if release.exists() {
        println!(
            "release binary:        {:.1} MiB",
            binary_size_mib(&release)
        );
    }

    println!();
    println!("csv");
    println!("metric,wall_secs,cpu_secs,peak_rss_mib,ok");
    for m in &results {
        println!("{}", m.csv());
    }

    if results.iter().any(|m| !m.ok) {
        eprintln!();
        eprintln!("one or more commands failed; the numbers above are not comparable");
        std::process::exit(1);
    }

    Ok(())
}

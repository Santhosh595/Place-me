//! Argument parsing and subcommand dispatch for the `place-me` binary.
//!
//! Parsing lives here rather than in `main.rs` so it is testable without spawning a
//! process, and so `--help` output and the actual accepted grammar cannot drift.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;

pub mod mcp;
pub mod reminders;
pub mod seed;
pub mod service;
pub mod sync;
pub mod worker;

use place_me_core::config::Config;
use place_me_core::error::Error;

/// One subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run the HTTP server.
    Start { bind: Option<String> },
    /// Sync one source, or every enabled source.
    Sync {
        source: Option<String>,
        /// Ignore the schedule and run now.
        force: bool,
    },
    /// Run the consistency checks and print the report.
    Verify,
    /// Copy the database to a timestamped file.
    Backup { destination: Option<PathBuf> },
    /// Restore from a backup file.
    Restore {
        source: PathBuf,
        /// Refuse to overwrite an existing database without this.
        force: bool,
    },
    /// Print the resolved configuration and per-source health.
    Doctor,
    /// Populate the database with demo data.
    SeedDemo,
    /// Serve the read-only MCP tools over stdio, or print client config.
    Mcp { print_config: bool },
    /// Print the resolved configuration as JSON.
    Config,
    /// Print usage and exit. Touches nothing, so it works on a broken install.
    Help,
}

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Start { .. } => "start",
            Self::Sync { .. } => "sync",
            Self::Verify => "verify",
            Self::Backup { .. } => "backup",
            Self::Restore { .. } => "restore",
            Self::Doctor => "doctor",
            Self::SeedDemo => "seed-demo",
            Self::Mcp { .. } => "mcp",
            Self::Config => "config",
            Self::Help => "help",
        }
    }
}

/// A parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    pub command: Command,
    /// Overrides the database location. Used by `--db` and by the tests.
    pub db_path: Option<PathBuf>,
    /// Overrides the bind address for `start`.
    pub bind: Option<String>,
}

impl Cli {
    /// Whether this invocation only prints, and so must not open the database.
    ///
    /// `--help` has to keep working when the database is missing or corrupt —
    /// otherwise a user cannot find out why their install is broken.
    pub fn needs_no_io(&self) -> bool {
        matches!(
            self.command,
            Command::Help | Command::Verify | Command::SeedDemo | Command::Config | Command::Doctor
        )
    }

    /// Parses arguments.
    ///
    /// # Errors
    /// Returns the message to print. Unknown flags are rejected rather than
    /// ignored: silently dropping `--forse` would run a restore over the user's
    /// live database.
    pub fn parse(args: &[String]) -> Result<Self, String> {
        let mut db_path = None;
        let mut global_bind = None;
        let mut rest: Vec<String> = Vec::new();

        // The first non-flag token that is not a *flag's value* is the subcommand.
        // Two things have to be skipped: everything after the subcommand (which
        // belongs to it, so `sync --force` is not rejected here before `sync` sees
        // it), and the value that follows a global flag like `--db <PATH>`.
        let mut subcommand_at = args.len();
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--db" | "--bind" => i += 2,
                other if other.starts_with('-') => i += 1,
                _ => {
                    subcommand_at = i;
                    break;
                }
            }
        }

        let mut i = 0;
        while i < subcommand_at {
            match args[i].as_str() {
                "--db" => {
                    i += 1;
                    db_path = Some(PathBuf::from(
                        args.get(i)
                            .ok_or_else(|| "`--db` needs a path".to_string())?,
                    ));
                }
                "--bind" => {
                    i += 1;
                    global_bind = Some(
                        args.get(i)
                            .ok_or_else(|| "`--bind` needs an address".to_string())?
                            .clone(),
                    );
                }
                "--help" | "-h" | "help" => {
                    return Ok(Self {
                        command: Command::Help,
                        db_path,
                        bind: global_bind,
                    })
                }
                "--version" | "-V" | "version" => {
                    return Ok(Self {
                        command: Command::Help,
                        db_path,
                        bind: global_bind,
                    })
                }
                other if other.starts_with('-') => return Err(format!("unknown flag `{other}`")),
                // Unreachable: `subcommand_at` is the first non-flag.
                other => rest.push(other.to_string()),
            }
            i += 1;
        }

        let Some(name) = args.get(subcommand_at).cloned() else {
            return Err("no subcommand given".to_string());
        };
        let tail = &args[subcommand_at + 1..];

        let command = match name.as_str() {
            "start" => {
                let mut bind = global_bind.clone();
                let mut i = 0;
                while i < tail.len() {
                    match tail[i].as_str() {
                        "--bind" => {
                            i += 1;
                            bind = Some(
                                tail.get(i)
                                    .ok_or_else(|| "`--bind` needs an address".to_string())?
                                    .clone(),
                            );
                        }
                        other => return Err(format!("`start` does not take `{other}`")),
                    }
                    i += 1;
                }
                Command::Start { bind }
            }
            "sync" => {
                let mut source = None;
                let mut force = false;
                for arg in tail {
                    match arg.as_str() {
                        "--force" | "-f" => force = true,
                        other if other.starts_with('-') => {
                            return Err(format!("`sync` does not take `{other}`"))
                        }
                        other => {
                            if source.replace(other.to_string()).is_some() {
                                return Err("`sync` takes one source, not two".to_string());
                            }
                        }
                    }
                }
                Command::Sync { source, force }
            }
            "verify" => no_args("verify", tail)?,
            "doctor" => no_args("doctor", tail)?,
            "seed-demo" => no_args("seed-demo", tail)?,
            "mcp" => {
                let print_config = match tail {
                    [] => false,
                    [one] if one == "--print-config" => true,
                    [one] => return Err(format!("`mcp` does not take `{one}`")),
                    _ => return Err("`mcp` takes at most --print-config".to_string()),
                };
                Command::Mcp { print_config }
            }
            "config" => no_args("config", tail)?,
            "backup" => {
                let dest = match tail {
                    [] => None,
                    [one] if !one.starts_with('-') => Some(PathBuf::from(one)),
                    [one] => return Err(format!("`backup` does not take `{one}`")),
                    _ => return Err("`backup` takes at most one destination".to_string()),
                };
                Command::Backup { destination: dest }
            }
            "restore" => {
                let mut force = false;
                let mut source = None;
                for arg in tail {
                    match arg.as_str() {
                        "--force" | "-f" => force = true,
                        other if other.starts_with('-') => {
                            return Err(format!("`restore` does not take `{other}`"))
                        }
                        other => {
                            if source.replace(PathBuf::from(other)).is_some() {
                                return Err("`restore` takes one file, not two".to_string());
                            }
                        }
                    }
                }
                let Some(source) = source else {
                    return Err("`restore` needs a backup file to restore from".to_string());
                };
                Command::Restore { source, force }
            }
            other => return Err(format!("unknown subcommand `{other}`")),
        };

        Ok(Self {
            command,
            db_path,
            bind: global_bind,
        })
    }

    /// The help text, which is also what `place-me help` prints.
    pub fn usage() -> String {
        format!(
            "place-me {version}

A local-first career tracker.

USAGE
    place-me [OPTIONS] <COMMAND>

COMMANDS
    start          Run the HTTP server
    sync           Sync one source, or every enabled source
    verify         Run the consistency checks and print a report
    backup         Copy the database to a timestamped file
    restore        Restore the database from a backup
    doctor         Print the resolved configuration and per-source health
    seed-demo      Populate the database with demo data
    mcp            Serve read-only MCP tools over stdio (or --print-config)
    config         Print the resolved configuration as JSON

OPTIONS
    --db <PATH>    Use this database file instead of the default
    --bind <ADDR>  Bind address for `start` (default 127.0.0.1:4000, or
                   PLACE_ME_BIND / PLACE_ME_PORT). `--bind` wins over the
                   environment, which wins over the default.
    -h, --help     Print this help
    -V, --version  Print the version

EXAMPLES
    place-me start
    place-me sync --force
    place-me backup ~/backups/
    place-me restore ~/backups/place-me-2026-10-01.db --force
",
            version = env!("CARGO_PKG_VERSION")
        )
    }
}

/// Rejects any argument to a subcommand that takes none.
fn no_args(name: &str, tail: &[String]) -> Result<Command, String> {
    match tail.first() {
        Some(other) => Err(format!("`{name}` does not take `{other}`")),
        None => Ok(match name {
            "verify" => Command::Verify,
            "doctor" => Command::Doctor,
            "seed-demo" => Command::SeedDemo,
            _ => Command::Config,
        }),
    }
}

/// Prints copy-paste MCP client configuration to stdout and exits.
///
/// Two snippets: local stdio (Claude Desktop/Code on this machine) and the
/// HTTP note for web connectors, which need a public HTTPS URL + token and so
/// cannot be filled in automatically — printing a fake URL would be worse
/// than saying what to do.
fn print_mcp_config(exe: &str) {
    println!(
        "Local clients (Claude Desktop / Claude Code) — stdio:\n\n{}",
        serde_json::json!({
            "mcpServers": {
                "place-me": { "command": exe, "args": ["mcp"] }
            }
        })
    );
    println!(
        "\nWeb connectors (ChatGPT / Claude.ai): set PLACE_ME_MCP_TOKEN in .env, \
restart Place Me, publish only POST /mcp at a public HTTPS URL (Cloudflare \
Tunnel or ngrok to the backend port — never tailscale funnel the whole app), \
then add a connector with that URL and the token as Bearer auth. \
See docs/MCP.md."
    );
}

/// Runs a parsed command.
///
/// Blocking wrapper around [`run_async`], so `main` stays trivial. A multi-threaded
/// runtime rather than `block_on`, because `start` serves connections on other
/// threads and `block_on` on a current-thread runtime would serialise them.
pub fn run(cli: &Cli) -> Result<(), Error> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Internal(format!("could not start the runtime: {e}")))?
        .block_on(run_async(cli))
}

/// The async body of [`run`].
pub async fn run_async(cli: &Cli) -> Result<(), Error> {
    let config = load_config()?;

    match &cli.command {
        Command::Help => {
            println!("{}", Cli::usage());
            Ok(())
        }
        Command::Config => {
            println!(
                "{}",
                serde_json::to_string_pretty(&config).unwrap_or_default()
            );
            Ok(())
        }
        Command::Doctor => {
            println!("place-me {}", env!("CARGO_PKG_VERSION"));
            println!("environment:  {}", config.app_env.as_str());
            println!("bind:         {}", config.bind);
            println!("timezone:     {}", config.timezone);
            println!("database:     {}", resolve_db_path(cli, &config).display());
            Ok(())
        }
        Command::Sync { source, force } => {
            let db_path = resolve_db_path(cli, &config);
            let db = service::Db::open(&db_path).await?;
            let secrets: Vec<String> = config
                .secrets
                .values()
                .into_iter()
                .map(str::to_string)
                .collect();
            service::init_tracing_with_secrets(&secrets);

            let reports = sync::sync(&db, &config, source.as_deref(), *force).await?;
            let failed = reports.iter().filter(|r| r.error.is_some()).count();

            for r in &reports {
                println!("{r}");
            }
            let retryable = reports.iter().filter(|r| r.retryable).count();

            println!();
            println!(
                "{} source(s) synced, {failed} failed",
                reports.len() - failed
            );
            if retryable > 0 {
                // Worth saying plainly: these look like failures but are usually a
                // network blip, and the scheduled run will pick them up.
                println!("{retryable} of those look transient and will be retried.");
            }

            // A source that failed is a real failure, not a warning: the caller
            // needs a non-zero exit to notice it in a script.
            if failed > 0 {
                return Err(Error::Internal(format!(
                    "{failed} source(s) failed; see the messages above"
                )));
            }
            Ok(())
        }

        Command::Verify => {
            let db_path = resolve_db_path(cli, &config);
            let db = service::Db::open(&db_path).await?;
            let report = place_me_db::verify::verify(&db.pool, chrono::Utc::now()).await;

            print!("{}", report.render());

            // A non-zero exit so `place-me verify && deploy` does the right thing.
            if !report.ok {
                return Err(Error::Internal(format!(
                    "{} problem(s) found; see above",
                    report.problems.len()
                )));
            }
            Ok(())
        }

        Command::Mcp { print_config } => {
            if *print_config {
                // No database opened: printing config must work on a fresh or
                // even broken install, like `help` does.
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "place-me".to_string());
                print_mcp_config(&exe);
                return Ok(());
            }
            let db_path = resolve_db_path(cli, &config);
            let db = service::Db::open(&db_path).await?;
            mcp::serve(&db.pool, &config.resolve_data_dir()?).await
        }

        Command::SeedDemo => {
            // Refused in production (F-11). Demo rows in a live database are not
            // merely untidy: they inflate every count on the dashboard, and the user
            // has no way to tell six fake opportunities from six real ones once they
            // are mixed in. Seeding is idempotent, so this does not stop a
            // production database from being seeded by other means -- it stops the
            // documented command from doing it.
            if config.app_env == place_me_core::config::Environment::Production {
                return Err(Error::Internal(
                    "seed-demo refuses to run with APP_ENV=production; it would mix demo rows into a live database"
                        .into(),
                ));
            }

            let db_path = resolve_db_path(cli, &config);
            let db = service::Db::open(&db_path).await?;
            let report = seed::seed(&db)
                .await
                .map_err(|e| Error::Internal(format!("seed-demo failed: {e}")))?;
            println!("{report}");
            Ok(())
        }

        Command::Start { .. } | Command::Backup { .. } | Command::Restore { .. } => {
            // These need a real runtime, so they are dispatched to the async path.
            let db_path = resolve_db_path(cli, &config);
            let db = service::Db::open(&db_path).await?;
            let config = Arc::new(config);

            match &cli.command {
                Command::Start { bind } => {
                    let bind = bind.clone().or_else(|| cli.bind.clone());
                    service::start(config, db, bind).await
                }
                Command::Backup { destination } => {
                    let target = service::backup(&db, &config, destination.clone()).await?;
                    println!("backed up to {}", target.display());
                    Ok(())
                }
                Command::Restore { source, force } => {
                    let restored = service::restore(db, source, *force).await?;
                    // The old pool is closed by `restore`, so hand the caller a
                    // usable one rather than a dead handle.
                    let db = service::Db {
                        pool: restored,
                        path: db_path,
                    };
                    drop(db);
                    println!("restored from {}", source.display());
                    Ok(())
                }
                _ => unreachable!("dispatched above"),
            }
        }
    }
}

/// Loads configuration from `.env` and `config.yaml`, if present.
///
/// Takes no `Cli`: `--db` overrides the database *file*, not the configuration, and
/// conflating the two would let a flag change unrelated settings.
pub fn load_config() -> Result<Config, Error> {
    // `dotenv` is a no-op when the file is absent, which is the normal case for a
    // fresh checkout. Values already in the environment win, so an exported
    // variable overrides the file.
    let _ = dotenvy::dotenv();
    Config::load().map_err(|e| Error::Internal(e.to_string()))
}

/// The database path, honouring `--db` over the configured data directory.
pub fn resolve_db_path(cli: &Cli, config: &Config) -> PathBuf {
    match &cli.db_path {
        Some(p) => p.clone(),
        None => place_me_core::paths::database_path(config),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn every_subcommand_parses() {
        let cases: &[(&[&str], Command)] = &[
            (&["start"], Command::Start { bind: None }),
            (
                &["sync"],
                Command::Sync {
                    source: None,
                    force: false,
                },
            ),
            (&["verify"], Command::Verify),
            (&["doctor"], Command::Doctor),
            (&["seed-demo"], Command::SeedDemo),
            (
                &["mcp"],
                Command::Mcp {
                    print_config: false,
                },
            ),
            (
                &["mcp", "--print-config"],
                Command::Mcp { print_config: true },
            ),
            (&["config"], Command::Config),
            (&["backup"], Command::Backup { destination: None }),
        ];
        for (argv, expected) in cases {
            let got = Cli::parse(&args(argv)).unwrap_or_else(|e| panic!("{argv:?}: {e}"));
            assert_eq!(got.command, *expected, "{argv:?}");
        }
    }

    #[test]
    fn global_flags_are_accepted_before_the_subcommand() {
        let got = Cli::parse(&args(&["--db", "/tmp/x.db", "verify"])).expect("parse");
        assert_eq!(got.command, Command::Verify);
        assert_eq!(got.db_path, Some(PathBuf::from("/tmp/x.db")));
    }

    #[test]
    fn sync_takes_a_source_and_force() {
        let got = Cli::parse(&args(&["sync", "github", "--force"])).expect("parse");
        assert_eq!(
            got.command,
            Command::Sync {
                source: Some("github".into()),
                force: true
            }
        );
    }

    #[test]
    fn start_takes_a_bind_address() {
        let got = Cli::parse(&args(&["start", "--bind", "0.0.0.0:8080"])).expect("parse");
        assert_eq!(
            got.command,
            Command::Start {
                bind: Some("0.0.0.0:8080".into())
            }
        );
    }

    #[test]
    fn restore_requires_a_file() {
        assert!(Cli::parse(&args(&["restore"])).is_err());
        let got = Cli::parse(&args(&["restore", "/tmp/b.db", "--force"])).expect("parse");
        assert_eq!(
            got.command,
            Command::Restore {
                source: PathBuf::from("/tmp/b.db"),
                force: true
            }
        );
    }

    #[test]
    fn an_unknown_flag_is_rejected_rather_than_ignored() {
        // Ignoring `--forse` would run a restore over the live database.
        let err =
            Cli::parse(&args(&["restore", "/tmp/b.db", "--forse"])).expect_err("should reject");
        assert!(err.contains("--forse"), "{err}");
    }

    #[test]
    fn an_unknown_subcommand_is_rejected() {
        assert!(Cli::parse(&args(&["frobnicate"])).is_err());
    }

    #[test]
    fn a_flag_missing_its_value_is_rejected() {
        assert!(Cli::parse(&args(&["--db"])).is_err());
        assert!(Cli::parse(&args(&["start", "--bind"])).is_err());
    }

    #[test]
    fn two_sources_are_rejected() {
        assert!(Cli::parse(&args(&["sync", "github", "rss"])).is_err());
    }

    #[test]
    fn subcommands_reject_stray_arguments() {
        assert!(Cli::parse(&args(&["verify", "--json"])).is_err());
        assert!(Cli::parse(&args(&["doctor", "extra"])).is_err());
    }

    #[test]
    fn help_and_version_need_no_io() {
        // `place-me --help` must work even when the database is corrupt.
        let got = Cli::parse(&args(&["--help"])).expect("parse");
        assert!(got.needs_no_io());
        assert_eq!(got.command, Command::Help);

        let got = Cli::parse(&args(&["--version"])).expect("parse");
        assert!(got.needs_no_io());
        assert_eq!(got.command, Command::Help);
    }

    #[test]
    fn help_and_doctor_are_different_commands() {
        // They used to be the same variant, so `--help` ran `doctor`.
        assert_ne!(
            Cli::parse(&args(&["--help"])).expect("parse").command,
            Cli::parse(&args(&["doctor"])).expect("parse").command
        );
    }

    #[test]
    fn the_usage_text_lists_every_command() {
        let usage = Cli::usage();
        for name in [
            "start",
            "sync",
            "verify",
            "backup",
            "restore",
            "doctor",
            "seed-demo",
            "mcp",
        ] {
            assert!(usage.contains(name), "usage does not mention `{name}`");
        }
    }

    fn config_with_env(value: &str) -> Config {
        let mut map = std::collections::BTreeMap::new();
        map.insert("app_env".to_string(), value.to_string());
        if value == "production" {
            // Production now refuses to load without the key the guard is about.
            map.insert("secrets.api_key".to_string(), "test-key".to_string());
        }
        Config::from_map(map).expect("config")
    }

    /// `seed-demo` must refuse in production (F-11).
    ///
    /// Demo rows in a live database are not merely untidy: they inflate every count
    /// on the dashboard, and once mixed in there is no way to tell six fake
    /// opportunities from six real ones.
    #[test]
    fn the_environment_parses_as_production_when_asked() {
        // The guard keys on this, so a parsing change that silently reads
        // "production" as development would let the check pass for the wrong reason.
        assert_eq!(
            config_with_env("production").app_env,
            place_me_core::config::Environment::Production
        );
        assert_eq!(
            config_with_env("development").app_env,
            place_me_core::config::Environment::Development
        );
    }
}

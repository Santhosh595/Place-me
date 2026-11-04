//! Where files live on disk.
//!
//! One module owns every path decision, so "where is the database?" has exactly one
//! answer. Getting this wrong is how a service silently writes to a different file
//! than the one the CLI backs up.
//!
//! Resolution order for the database (first match wins):
//!
//! 1. `--db <PATH>`, when given.
//! 2. `CAREER_OS_DATA_DIR`, when set.
//! 3. The per-OS data directory: `~/.local/share/career-os` on Linux,
//!    `~/Library/Application Support/career-os` on macOS, `%APPDATA%\career-os` on
//!    Windows.
//! 4. `./career-os.db`, when the platform directory cannot be determined — which
//!    happens in a container running as an arbitrary uid.

use std::path::{Path, PathBuf};

use crate::config::Config;

/// Environment variable that overrides the data directory.
pub const DATA_DIR_ENV: &str = "CAREER_OS_DATA_DIR";

/// Default file name inside the data directory.
pub const DB_FILE_NAME: &str = "career-os.db";

/// Directory for backups.
pub const BACKUP_DIR_NAME: &str = "backups";

/// Environment variable that overrides the log file the launcher writes.
///
/// The launcher (`scripts/start-career-os.sh`) owns the redirect, so there is no
/// Rust code that writes this file. The variable exists so a test, or an
/// installation that moved its state directory, can point the reader at the right
/// file instead of that path being hardcoded in two places that can drift.
pub const LOG_FILE_ENV: &str = "CAREER_OS_LOG_FILE";

/// The launcher's log file name inside the state directory.
pub const BACKEND_LOG_NAME: &str = "backend.log";

/// The data directory.
pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var(DATA_DIR_ENV) {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    directories::ProjectDirs::from("dev", "career-os", "career-os")
        .map(|d| d.data_dir().to_path_buf())
        // A container running as an arbitrary uid often has no resolvable home, and
        // failing to start is worse than writing beside the process.
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Full path to the database file.
pub fn database_path(config: &Config) -> PathBuf {
    match &config.data_dir {
        Some(dir) => dir.join(&config.db_file_name),
        None => data_dir().join(&config.db_file_name),
    }
}

/// The state directory, where the launcher writes its log.
///
/// A different root from `data_dir` on purpose, and it is the platform's rule
/// rather than ours: `~/.local/state/career-os` holds things that can be deleted
/// without losing work, `~/.local/share/career-os` holds the database. A log is
/// the first kind.
pub fn state_dir() -> PathBuf {
    directories::ProjectDirs::from("dev", "career-os", "career-os")
        .and_then(|d| d.state_dir().map(|p| p.to_path_buf()))
        // Falls back beside the database when there is no state directory, so the
        // reader looks somewhere rather than nowhere.
        .unwrap_or_else(|| data_dir().join("state"))
}

/// The backend log file the launcher redirects into.
///
/// `CAREER_OS_LOG_FILE` wins when set, because nothing in Rust writes this file:
/// `scripts/start-career-os.sh` owns the redirect. A reader that cannot find the
/// file returns an empty tail rather than failing, so a fresh install and a moved
/// state directory look the same -- no log to show.
pub fn backend_log_path() -> PathBuf {
    if let Ok(raw) = std::env::var(LOG_FILE_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    state_dir().join(BACKEND_LOG_NAME)
}

/// Directory backups are written to.
///
/// Beside the database rather than in the platform data directory, so a custom
/// `data_dir` (set in tests, or on a removable volume) keeps its backups with it.
pub fn backup_dir(config: &Config) -> PathBuf {
    match &config.data_dir {
        Some(dir) => dir.join(BACKUP_DIR_NAME),
        None => data_dir().join(BACKUP_DIR_NAME),
    }
}

/// Path for a timestamped backup.
///
/// The timestamp is second-resolution and UTC, so two backups in the same second
/// would collide. The seconds are therefore kept and the caller is expected to add
/// a counter if two backups really do land together.
pub fn backup_path(config: &Config, at: chrono::DateTime<chrono::Utc>) -> PathBuf {
    let stamp = at.format("%Y%m%d-%H%M%S");
    backup_dir(config).join(format!("career-os-{stamp}.db"))
}

/// Ensures a directory exists, returning it.
///
/// `create_dir_all` rather than `create_dir`, because the data directory may be
/// several levels deep on a fresh machine.
pub fn ensure_dir(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(path)?;
    Ok(path.to_path_buf())
}

/// Whether a path already holds a file.
pub fn exists(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with_dir(dir: Option<PathBuf>) -> Config {
        Config {
            data_dir: dir,
            db_file_name: DB_FILE_NAME.to_string(),
            ..Config::default()
        }
    }

    #[test]
    fn an_explicit_data_dir_wins() {
        let cfg = config_with_dir(Some(PathBuf::from("/srv/career")));
        assert_eq!(
            database_path(&cfg),
            PathBuf::from("/srv/career/career-os.db")
        );
    }

    #[test]
    fn the_env_var_overrides_the_platform_directory() {
        // Scoped to this test's process; the value is read per call, not cached.
        std::env::set_var(DATA_DIR_ENV, "/tmp/career-os-test");
        assert_eq!(data_dir(), PathBuf::from("/tmp/career-os-test"));

        let cfg = config_with_dir(None);
        assert_eq!(
            database_path(&cfg),
            PathBuf::from("/tmp/career-os-test/career-os.db")
        );

        std::env::remove_var(DATA_DIR_ENV);
    }

    #[test]
    fn a_blank_env_var_is_ignored() {
        // An empty value must not resolve to the filesystem root.
        std::env::set_var(DATA_DIR_ENV, "   ");
        assert_ne!(data_dir(), PathBuf::from(""));
        assert_ne!(data_dir(), PathBuf::from("/"));
        std::env::remove_var(DATA_DIR_ENV);
    }

    #[test]
    fn backup_paths_are_timestamped_and_utc() {
        let at: chrono::DateTime<chrono::Utc> = "2026-10-01T12:34:56Z".parse().expect("valid");
        let name = backup_path(&config_with_dir(None), at)
            .file_name()
            .expect("name")
            .to_string_lossy()
            .to_string();
        assert_eq!(name, "career-os-20261001-123456.db");
    }

    #[test]
    fn backups_go_in_their_own_directory() {
        let p = backup_path(&config_with_dir(None), chrono::Utc::now());
        assert!(p.parent().expect("parent").ends_with(BACKUP_DIR_NAME));
    }

    #[test]
    fn ensure_dir_creates_nested_paths() {
        let base = std::env::temp_dir().join("career-os-paths-test/a/b/c");
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("career-os-paths-test"));

        let made = ensure_dir(&base).expect("create");
        assert!(made.is_dir());
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join("career-os-paths-test"));
    }

    #[test]
    fn exists_reports_only_files() {
        let dir = std::env::temp_dir();
        assert!(!exists(&dir), "a directory is not a database file");
    }
}

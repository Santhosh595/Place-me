//! The service: everything `place-me` needs that is not argument parsing.
//!
//! Each function here corresponds to a subcommand. The functions call into the
//! library crates, which are individually tested; this module is the wiring, and
//! its own tests use a real on-disk database in a temporary directory.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use place_me_core::config::Config;
use place_me_core::error::Error;
use place_me_core::paths;
use place_me_db::pool;

/// A database handle plus the resolved path, so commands can report what they
/// touched.
pub struct Db {
    pub pool: sqlx::SqlitePool,
    pub path: PathBuf,
}

impl Db {
    /// Opens (creating and migrating if needed) the database at `path`.
    pub async fn open(path: &Path) -> Result<Self, Error> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    Error::Internal(format!("could not create {}: {e}", parent.display()))
                })?;
            }
        }

        let pool = pool::open(&path.display().to_string(), 4)
            .await
            .map_err(|e| Error::Internal(e.to_string()))?;

        Ok(Self {
            pool,
            path: path.to_path_buf(),
        })
    }

    /// Opens a throwaway database. Used by tests and by `verify --ephemeral`.
    pub async fn open_in_memory() -> Result<Self, Error> {
        let pool = pool::open_in_memory()
            .await
            .map_err(|e| Error::Internal(e.to_string()))?;
        Ok(Self {
            pool,
            path: PathBuf::from(":memory:"),
        })
    }
}

/// Installs the tracing subscriber, once, scrubbing configured secrets from
/// every line.
///
/// Called from every subcommand; the second call is a no-op rather than an error,
/// because `Config` may be inspected twice in one process during tests.
pub fn init_tracing() {
    init_tracing_with_secrets(&[]);
}

/// [`init_tracing`] with values to mask. The secret values come from loaded
/// config, so a key that arrived via env var is scrubbed exactly like one in
/// a config file. `hygiene::redact` existed with tests but had zero callers —
/// an upstream error string quoting a token URL sailed straight into the log.
pub fn init_tracing_with_secrets(secrets: &[String]) {
    use tracing_subscriber::{fmt, EnvFilter};

    // `PLACE_ME_LOG` overrides the default. An unparseable value falls back to
    // `info` rather than failing to start: bad logging config should not stop the
    // service from running.
    let filter = EnvFilter::try_from_env("PLACE_ME_LOG").unwrap_or_else(|_| EnvFilter::new("info"));

    /// A writer that masks configured secret values in each chunk before it
    /// reaches stdout. Line-buffered by the fmt layer's `MakeWriter`, so a
    /// secret split across chunks is not a practical concern here — and the
    /// `redact` floor (8 chars) skips trivial values.
    struct ScrubbingWriter {
        secrets: std::sync::Arc<Vec<String>>,
    }
    impl std::io::Write for ScrubbingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let text = String::from_utf8_lossy(buf);
            let refs: Vec<&str> = self.secrets.iter().map(String::as_str).collect();
            let (scrubbed, _) = place_me_api::hygiene::redact(&text, &refs);
            std::io::stdout().write_all(scrubbed.as_bytes())?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            std::io::stdout().flush()
        }
    }
    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for ScrubbingWriter {
        type Writer = ScrubbingWriter;
        fn make_writer(&'a self) -> Self::Writer {
            ScrubbingWriter {
                secrets: self.secrets.clone(),
            }
        }
    }

    let writer = ScrubbingWriter {
        secrets: std::sync::Arc::new(secrets.to_vec()),
    };

    // `try_init` fails if a subscriber is already installed, which is the desired
    // outcome: the first one wins and the log format stays consistent.
    let _ = fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(writer)
        .try_init();
}

/// Pick `place-me-YYYYMMDD-HHMMSS.db` inside `dir`, adding `-1`, `-2` on a
/// same-second collision rather than overwriting an earlier backup.
fn timestamped_backup_path(dir: &Path, now: chrono::DateTime<chrono::Utc>) -> PathBuf {
    let stamp = now.format("%Y%m%d-%H%M%S");
    for attempt in 0..1000u32 {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!("-{attempt}")
        };
        let candidate = dir.join(format!("place-me-{stamp}{suffix}.db"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("place-me-{stamp}-overflow.db"))
}

/// Copies the database to a timestamped backup and prints the path.
///
/// Uses SQLite's `VACUUM INTO`, not a file copy: a plain copy of a WAL database can
/// capture the main file without the WAL, producing a backup that is missing
/// recent commits and appears to work until it is needed.
pub async fn backup(
    db: &Db,
    config: &Config,
    destination: Option<PathBuf>,
) -> Result<PathBuf, Error> {
    let now = chrono::Utc::now();
    let target = match destination {
        // A directory means "timestamped backup inside here". This is what the
        // systemd unit and the update script pass, and what the docs showed as
        // `backup ~/backups/` long before the code accepted it.
        Some(d) if d.is_dir() => timestamped_backup_path(&d, now),
        Some(d) => d,
        None => paths::backup_path(config, now),
    };

    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            place_me_core::paths::ensure_dir(parent)
                .map_err(|e| Error::Internal(format!("could not create backup dir: {e}")))?;
        }
    }

    if target.exists() {
        return Err(Error::Internal(format!(
            "{} already exists; refusing to overwrite a backup",
            target.display()
        )));
    }

    // Run `VACUUM INTO` on the pool we already hold, rather than opening a second
    // connection to the same file: two connections to a WAL database can each see a
    // different snapshot, and the backup would then disagree with the live data.
    if db.path == Path::new(":memory:") {
        return Err(Error::Internal(
            "an in-memory database cannot be backed up to a file".into(),
        ));
    }

    let target_str = target.display().to_string();
    sqlx::query("VACUUM INTO ?")
        .bind(&target_str)
        .execute(&db.pool)
        .await
        .map_err(|e| Error::Internal(format!("backup failed: {e}")))?;

    // A backup is a full copy of the database, including provider keys. A 644
    // file here would undo the 600 the live database gets.
    pool::restrict_permissions(&target);

    Ok(target)
}

/// Restores the database from `source`.
///
/// Verifies the backup opens and carries the expected schema *before* replacing the
/// live file. Restoring first and validating second would leave the user with no
/// database at all if the backup turned out to be empty.
/// Restores, returning a fresh pool.
///
/// Takes and returns the pool by value because the caller cannot keep using the old
/// one: it is closed so the file can be replaced, and a live connection to the old
/// inode can re-flush the pre-restore WAL over the copy.
pub async fn restore(db: Db, source: &Path, force: bool) -> Result<sqlx::SqlitePool, Error> {
    if !source.is_file() {
        return Err(Error::Internal(format!(
            "{} is not a file",
            source.display()
        )));
    }

    if db.path.exists() && !force {
        // File size is the wrong test. `Db::open` has already migrated the file by
        // this point, and in WAL mode the `-wal` sidecar alone can push a database
        // with zero rows well past any byte threshold -- so restoring into a fresh
        // location always demanded `--force` for no reason.
        //
        // Ask the database whether it holds anything instead. A freshly migrated
        // file has the schema and no rows, which is exactly the case where
        // overwriting is safe and expected.
        let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM opportunities")
            .fetch_one(&db.pool)
            .await
            .unwrap_or(0);
        let has_user_data = rows > 0
            || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM skills")
                .fetch_one(&db.pool)
                .await
                .unwrap_or(0)
                > 0
            || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM applications")
                .fetch_one(&db.pool)
                .await
                .unwrap_or(0)
                > 0;

        if has_user_data {
            return Err(Error::Internal(format!(
                "{} already holds data; pass --force to overwrite it",
                db.path.display()
            )));
        }
    }

    // Prove the backup is a usable database before destroying anything.
    let candidate = pool::open(&source.display().to_string(), 1)
        .await
        .map_err(|e| {
            Error::Internal(format!("{} is not a valid database: {e}", source.display()))
        })?;

    let migrated = pool::migrations_current(&candidate)
        .await
        .map_err(|e| Error::Internal(format!("could not verify backup: {e}")))?;
    candidate.close().await;

    if !migrated {
        return Err(Error::Internal(format!(
            "{} has no schema; it is not a Place Me backup",
            source.display()
        )));
    }

    // Close the pool before touching the file. A live connection holds the old
    // inode and can re-flush the pre-restore WAL over the copy, which silently
    // undoes the restore.
    db.pool.close().await;

    // The WAL and shm sidecars describe the *old* database. Left in place they let
    // SQLite replay the previous contents over the freshly copied file, so the
    // restore appears to succeed and then reverts. Removed rather than truncated:
    // a stale -wal paired with a new main file is exactly the corruption avoided.
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", db.path.display()));
        if sidecar.exists() {
            std::fs::remove_file(&sidecar).map_err(|e| {
                Error::Internal(format!("could not remove {}: {e}", sidecar.display()))
            })?;
        }
    }

    std::fs::copy(source, &db.path)
        .map_err(|e| Error::Internal(format!("could not write {}: {e}", db.path.display())))?;

    // Reopen, because the caller cannot keep the pool it passed in.
    pool::open(&db.path.display().to_string(), 4)
        .await
        .map_err(|e| Error::Internal(format!("could not reopen the restored database: {e}")))
}

/// Runs the server until interrupted.
pub async fn start(config: Arc<Config>, db: Db, bind: Option<String>) -> Result<(), Error> {
    let secrets: Vec<String> = config
        .secrets
        .values()
        .into_iter()
        .map(str::to_string)
        .collect();
    init_tracing_with_secrets(&secrets);

    let addr: SocketAddr = match bind {
        Some(b) => b
            .parse()
            .map_err(|e| Error::Internal(format!("`{b}` is not a valid socket address: {e}")))?,
        None => config.bind,
    };

    // The worker is not optional. `POST /sources/{id}/sync` enqueues a job and
    // returns an id; without the runner nothing would ever execute it, so the
    // endpoint would report success for work that never happened.
    let worker = std::sync::Arc::new(crate::worker::Worker::new(
        Db {
            pool: db.pool.clone(),
            path: db.path.clone(),
        },
        std::sync::Arc::clone(&config),
    ));

    tracing::info!("background worker attached");

    place_me_api::server::run_with_worker(config, db.pool, addr, worker)
        .await
        .map_err(|e| Error::Internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("place-me-cli-test-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("place-me.db")
    }

    #[tokio::test]
    async fn opening_creates_the_file_and_its_parent_directory() {
        let path = temp_db_path("open");
        let db = Db::open(&path).await.expect("open");

        assert!(path.is_file(), "the database file should exist");
        assert!(path.parent().expect("parent").is_dir());
        db.pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn a_backup_is_a_readable_database_with_the_schema() {
        let path = temp_db_path("backup");
        let db = Db::open(&path).await.expect("open");

        let config = Config {
            data_dir: path.parent().map(|p| p.to_path_buf()),
            ..Config::default()
        };
        let target = backup(&db, &config, None).await.expect("backup");

        assert!(target.is_file(), "the backup should exist");
        assert!(
            pool::migrations_current(&db.pool).await.expect("check"),
            "the live database should carry the schema"
        );

        // The point of the test: the backup is independently openable.
        let restored = pool::open(&target.display().to_string(), 1)
            .await
            .expect("the backup must open as a database");
        assert!(pool::migrations_current(&restored).await.expect("check"));
        restored.close().await;

        db.pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn a_directory_destination_gets_a_timestamped_backup_inside_it() {
        let path = temp_db_path("backup-dir");
        let db = Db::open(&path).await.expect("open");
        let dir = path.parent().expect("parent").join("backups");
        std::fs::create_dir_all(&dir).expect("backup dir");

        let target = backup(&db, &Config::default(), Some(dir.clone()))
            .await
            .expect("backup into directory");
        assert_eq!(target.parent(), Some(dir.as_path()), "{}", target.display());
        let name = target.file_name().expect("name").to_string_lossy();
        assert!(name.starts_with("place-me-"), "{name}");
        assert!(name.ends_with(".db"), "{name}");
        assert!(target.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target)
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "backup mode {mode:o}");
        }

        // A second call in the same second must not overwrite the first.
        let second = backup(&db, &Config::default(), Some(dir))
            .await
            .expect("second backup");
        assert_ne!(second, target);

        db.pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn an_existing_backup_is_not_overwritten() {
        // Overwriting a backup silently destroys the only copy of the previous state.
        let path = temp_db_path("no-overwrite");
        let db = Db::open(&path).await.expect("open");
        let dest = path.parent().expect("parent").join("out.db");

        backup(&db, &Config::default(), Some(dest.clone()))
            .await
            .expect("first backup");

        let err = backup(&db, &Config::default(), Some(dest))
            .await
            .expect_err("must refuse");
        assert!(err.to_string().contains("refusing"), "{err}");

        db.pool.close().await;
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    /// Inserts a row, so the destination holds something worth protecting.
    async fn seed_one_skill(db: &Db) {
        sqlx::query(
            "INSERT INTO skills (id, name, status, source, created_at, updated_at)
             VALUES ('s1','Rust','learning','manual','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z')",
        )
        .execute(&db.pool)
        .await
        .expect("insert");
    }

    #[tokio::test]
    async fn restore_refuses_to_clobber_a_database_that_holds_data() {
        let path = temp_db_path("restore-guard");
        let db = Db::open(&path).await.expect("open");
        let source = path.parent().expect("parent").join("src.db");

        seed_one_skill(&db).await;
        backup(&db, &Config::default(), Some(source.clone()))
            .await
            .expect("backup");

        let err = restore(db, &source, false).await.expect_err("must refuse");
        assert!(err.to_string().contains("--force"), "{err}");

        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn restoring_into_a_fresh_location_does_not_need_force() {
        // `Db::open` migrates the destination before restore runs, so the file
        // always exists and is never zero bytes. Guarding on size made every fresh
        // restore demand --force, which is the common case.
        let live = temp_db_path("restore-live");
        let live_db = Db::open(&live).await.expect("open");
        seed_one_skill(&live_db).await;
        let source = live.parent().expect("parent").join("src.db");
        backup(&live_db, &Config::default(), Some(source.clone()))
            .await
            .expect("backup");

        let dest = temp_db_path("restore-fresh");
        let dest_db = Db::open(&dest).await.expect("open");

        let reopened = restore(dest_db, &source, false)
            .await
            .expect("a fresh destination must not require --force");

        let restored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skills")
            .fetch_one(&reopened)
            .await
            .unwrap_or(0);
        assert_eq!(restored, 1, "the restored database should hold the row");

        reopened.close().await;
        live_db.pool.close().await;
        let _ = std::fs::remove_dir_all(live.parent().expect("parent"));
        let _ = std::fs::remove_dir_all(dest.parent().expect("parent"));
    }

    #[tokio::test]
    async fn restoring_a_non_database_is_rejected_before_anything_is_written() {
        let path = temp_db_path("restore-bad");
        let db = Db::open(&path).await.expect("open");

        let junk = path.parent().expect("parent").join("junk.db");
        std::fs::write(&junk, b"this is not a sqlite file").expect("write");

        let path_before = db.path.clone();
        let err = restore(db, &junk, true).await.expect_err("must reject");
        assert!(err.to_string().contains("not a valid database"), "{err}");

        // The live database must survive a rejected restore.
        assert!(path_before.is_file());
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn restoring_a_missing_file_is_an_error_not_a_panic() {
        let path = temp_db_path("restore-missing");
        let db = Db::open(&path).await.expect("open");
        let missing = path.parent().expect("parent").join("nope.db");

        assert!(restore(db, &missing, true).await.is_err());
        let _ = std::fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[tokio::test]
    async fn an_in_memory_database_needs_no_directory() {
        let db = Db::open_in_memory().await.expect("open");
        db.pool.close().await;
    }

    #[tokio::test]
    async fn init_tracing_can_be_called_twice() {
        // Some subcommands resolve config twice; a second subscriber must not panic.
        init_tracing();
        init_tracing();
    }
}

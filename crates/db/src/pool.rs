//! SQLite connection setup: migrations, PRAGMAs, and the pre-migration backup.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{ConnectOptions, Sqlite, SqlitePool};

use crate::DbError;

/// Migrations are embedded in the binary (`sqlx::migrate!`), so a release
/// artifact carries its own schema and needs no files beside it (PRD §2).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// PRAGMAs applied to every connection.
///
/// Applied per-connection rather than once at startup because SQLite scopes most
/// of these to the connection, not the database: setting `journal_mode` on one
/// connection and then using a pool would silently leave the others in rollback
/// mode. `journal_mode` and `synchronous` are persistent, so setting them per
/// connection is cheap.
const PRAGMAS: &[(&str, &str)] = &[
    // WAL lets a reader run while a writer holds the write lock, which is the
    // difference between the dashboard being responsive during a sync and the
    // whole API blocking behind it (PRD §3).
    ("journal_mode", "WAL"),
    // NORMAL is the right trade for WAL: durable across process crashes, and only
    // at risk from an OS-level crash. FULL would fsync on every commit for
    // protection this workload does not need.
    ("synchronous", "NORMAL"),
    // Wait rather than immediately returning SQLITE_BUSY when another connection
    // holds the write lock. Without this, concurrent syncs fail instead of
    // queueing.
    ("busy_timeout", "5000"),
    // Negative = KiB. -8000 caps the page cache at 8 MB, which keeps idle RSS
    // inside the 40 MB budget (PRD §3) instead of growing with the database.
    ("cache_size", "-8000"),
    // No mmap: it would show up in RSS and the budget is measured in RSS.
    ("mmap_size", "0"),
    // Enforce declared foreign keys. Off by default in SQLite, which is how
    // `applications.opportunity_id` would silently dangle.
    ("foreign_keys", "ON"),
    // Reject a double-quoted string literal that looks like an identifier.
    // Legacy SQLite accepted it, which turns a typo in a WHERE clause into a
    // silent full-table scan instead of an error.
    ("double_quoted_strings", "OFF"),
];

/// Opens (creating if needed) the database at `url` and runs migrations.
///
/// `url` is a `sqlite://` URL or a bare filesystem path. Pool size is small by
/// design: SQLite serializes writers, so a large pool buys contention rather than
/// throughput (PRD §3 caps it at 4).
pub async fn open(url: &str, pool_size: u32) -> Result<SqlitePool, DbError> {
    let path = path_from_url(url)?;

    // The parent directory has to exist before SQLite will create the file.
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| DbError::Io(format!("could not create {}: {e}", parent.display())))?;
        }
    }

    // Automatic pre-migration backup (F-02). Taken before any migration runs and
    // only when there is a database worth protecting AND a migration is actually
    // pending, so a fresh install does not litter backups. Gating on content
    // alone backed up on every open, migration or not: at ~200MB a copy, a
    // watcher re-running a CLI subcommand every ~70s filled the disk with
    // 139 copies (27GB) before anyone noticed.
    if db_has_content(&path).await? && migrations_pending(&path).await? {
        backup(&path).await?;
    }

    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))
        .map_err(|e| DbError::Config(format!("invalid database url {url}: {e}")))?
        // sqlx's own statement cache is redundant here: every statement in this
        // service is short-lived and the database is local.
        .disable_statement_logging()
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(std::time::Duration::from_millis(5000))
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(pool_size.max(1))
        // An in-memory database is per-connection, so a pool of >1 would give each
        // connection its own empty database. One connection is required for
        // tests to see a shared `:memory:`.
        .max_connections(if is_memory(&path) {
            1
        } else {
            pool_size.max(1)
        })
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect_with(options)
        .await?;

    for (key, value) in PRAGMAS {
        // `PRAGMA` does not accept bound parameters, so the values are literals
        // from the table above. Not user input.
        sqlx::query(&format!("PRAGMA {key} = {value}"))
            .execute(&pool)
            .await
            .map_err(|e| DbError::Migrate(format!("PRAGMA {key}: {e}")))?;
    }

    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| DbError::Migrate(e.to_string()))?;

    // The settings row holds provider keys. A world-readable database hands
    // them to every other account on the machine, so close it to the owner
    // only, and to the WAL/SHM files SQLite created beside it.
    restrict_permissions(&path);

    // Seal any legacy plaintext provider keys under the data-dir master
    // key. In-memory databases have no data dir; the repo falls back to
    // an ephemeral key there, so nothing to migrate on disk.
    if !is_memory(&path) {
        if let Some(dir) = path.parent() {
            let key = crate::secret_box::load_or_create_key(dir)?;
            crate::repo_agent::encrypt_legacy_provider_keys(&pool, &key).await?;
        }
    }

    Ok(pool)
}

#[cfg(unix)]
/// Restrict a database and its WAL sidecars to the owning user.
///
/// Public because the CLI's `VACUUM INTO` backup writes a new file outside this
/// module and must apply the same rule; a 644 backup silently exposes the live
/// database's secrets.
pub fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for suffix in ["", "-wal", "-shm"] {
        let file = PathBuf::from(format!("{}{suffix}", path.display()));
        if let Ok(meta) = std::fs::metadata(&file) {
            let mut perms = meta.permissions();
            perms.set_mode(0o600);
            let _ = std::fs::set_permissions(&file, perms);
        }
    }
}

#[cfg(not(unix))]
pub fn restrict_permissions(_path: &Path) {}

/// Opens a private, in-memory database. Tests use this so they neither touch nor
/// need a real data directory.
pub async fn open_in_memory() -> Result<SqlitePool, DbError> {
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .map_err(|e| DbError::Config(format!("in-memory url: {e}")))?
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    for (key, value) in PRAGMAS {
        // `journal_mode = WAL` is meaningless (and rejected) for `:memory:`.
        if *key == "journal_mode" || *key == "mmap_size" {
            continue;
        }
        sqlx::query(&format!("PRAGMA {key} = {value}"))
            .execute(&pool)
            .await
            .map_err(|e| DbError::Migrate(format!("PRAGMA {key}: {e}")))?;
    }

    MIGRATOR
        .run(&pool)
        .await
        .map_err(|e| DbError::Migrate(e.to_string()))?;

    Ok(pool)
}

/// Opens a private database for a test, in a temp directory that is deleted
/// when the returned guard is dropped.
///
/// # Why not just `open_in_memory()`
///
/// In-memory is the right default and most tests use it. This exists for the
/// cases that need a *file*: multi-connection access, `VACUUM`, anything that
/// reads the path off disk.
///
/// # Why the path is generated, not passed in
///
/// A test that can name its own database file can name the dev one. That is how
/// the QA rows in this project's live database happened: a harness wrote to the
/// real path and nothing complained, because nothing was checking. The path here
/// is a fresh temp file under the OS temp dir with a random name, so there is no
/// argument to get wrong and no way to address a user's database.
///
/// The guard deletes the file on drop, so a failing test does not leave debris
/// for the next one to trip over.
pub struct TestDb {
    pub pool: SqlitePool,
    path: std::path::PathBuf,
    dir: Option<std::path::PathBuf>,
}

impl TestDb {
    pub async fn new() -> Result<TestDb, DbError> {
        // A unique directory per test, generated rather than passed in. Uses only
        // std: a new crate dependency for "make a temp file" is not worth the
        // supply-chain surface, and the collision risk here is nil because the
        // name carries the process id and a nanosecond timestamp.
        let dir = std::env::temp_dir().join(format!(
            "place-me-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| DbError::Io(format!("could not create {}: {e}", dir.display())))?;

        let path = dir.join("place-me-test.db");
        // Asserted before opening, not after: the point is to refuse to *address*
        // a real database, and a check that runs once the handle exists has
        // already lost the race.
        assert_not_a_live_database(path.to_str().expect("temp path is utf-8"))?;
        let pool = open(path.to_str().expect("temp path is utf-8"), 1).await?;
        Ok(TestDb {
            pool,
            path: path.clone(),
            dir: Some(dir),
        })
    }

    /// The database file path, for a test that asserts something on disk.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        // `TempDir` removes the directory and everything in it, including the
        // `-wal` and `-shm` siblings SQLite leaves behind. Taking it explicitly
        // means the cleanup is tied to this object rather than to a global.
        if let Some(dir) = self.dir.take() {
            // Remove the `-wal` and `-shm` siblings too. SQLite creates them next
            // to the database, so deleting only the `.db` leaves files behind and
            // the next run's "is this a fresh database" check would see a
            // half-existing directory.
            for suffix in ["-wal", "-shm", "-journal"] {
                let sibling = dir.join(format!("place-me-test.db{suffix}"));
                let _ = std::fs::remove_file(sibling);
            }
            let _ = std::fs::remove_file(dir.join("place-me-test.db"));
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

/// Fails loudly if a test is pointed at what looks like a real database.
///
/// This is the belt to `TestDb`'s braces. `open_in_memory` and `TestDb::new`
/// cannot reach a user's data, but a future test that hand-rolls a URL could, and
/// the failure mode is silent: the suite passes while quietly rewriting the live
/// database. `place-me-verify` calls this before doing anything destructive, so
/// the same guard covers the CLI path too.
///
/// Returns the URL unchanged when it is safe. The check is on the resolved path,
/// not the URL text, because `sqlite:place-me.db` and `sqlite:///abs/path` both
/// name the same file.
pub fn assert_not_a_live_database(url: &str) -> Result<(), DbError> {
    let path = path_from_url(url)?;
    if is_memory(&path) {
        return Ok(());
    }

    let resolved = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    let text = resolved.to_string_lossy();

    // The markers of a database a user could lose. Deliberately matched on
    // directory and file names rather than on exact paths, so a relocated install
    // is still caught.
    const RISKY: [&str; 4] = [
        ".local/share/place-me",
        "place-me.db",
        "place-me/place-me",
        "prod",
    ];

    if RISKY.iter().any(|m| text.contains(m)) {
        return Err(DbError::Config(format!(
            "refusing to open `{text}`: this looks like a real database. \
             Tests must use pool::open_in_memory() or TestDb::new()."
        )));
    }
    Ok(())
}

fn is_memory(path: &Path) -> bool {
    let s = path.to_string_lossy();
    s == ":memory:" || s.is_empty() || s.contains("mode=memory")
}

/// Extracts a filesystem path from either a `sqlite://` URL or a bare path.
fn path_from_url(url: &str) -> Result<PathBuf, DbError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DbError::Config("empty database url".into()));
    }
    if let Some(rest) = trimmed.strip_prefix("sqlite://") {
        // `sqlite:///abs/path` and `sqlite://./rel/path` both appear in the wild.
        let path = rest.trim_start_matches('/');
        let path = if rest.starts_with('/') {
            rest.to_string()
        } else {
            path.to_string()
        };
        return Ok(PathBuf::from(path));
    }
    if let Some(rest) = trimmed.strip_prefix("sqlite:") {
        return Ok(PathBuf::from(rest.trim_start_matches("//")));
    }
    if trimmed.starts_with("postgres://") || trimmed.starts_with("postgresql://") {
        return Err(DbError::Config(
            "this build has the `postgres` feature disabled; set features.postgres = true \
             and provide a postgres:// URL"
                .into(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

/// Whether an existing file already holds a schema worth backing up.
async fn db_has_content(path: &Path) -> Result<bool, DbError> {
    if is_memory(path) || !path.exists() {
        return Ok(false);
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    // A file under one page is an empty database, not one with data.
    Ok(size > 1024)
}

/// Timestamped copy of the database next to it, before a migration runs (F-02).
///
/// Uses SQLite's own backup rather than a file copy: with WAL active, a plain
/// file copy can capture a torn state because the `-wal` sidecar holds committed
/// pages that the main file does not yet have. `VACUUM INTO` produces a single
/// consistent file.
pub async fn backup(path: &Path) -> Result<PathBuf, DbError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "place-me.db".into());

    // Second-resolution stamps collide. `open` takes a pre-migration backup and a
    // user may run `place-me backup` in the same second -- which produced
    // "output file already exists" and made the second command fail. Adding a
    // counter keeps both, rather than overwriting the first.
    let mut backup_path = path.to_path_buf();
    for attempt in 0..1000u32 {
        let stamp = match attempt {
            0 => Utc::now().format("%Y%m%dT%H%M%SZ").to_string(),
            n => Utc::now().format("%Y%m%dT%H%M%SZ").to_string() + &format!("-{n}"),
        };
        backup_path = path.with_file_name(format!("{name}.{stamp}.bak"));
        if !backup_path.exists() {
            break;
        }
    }

    if let Some(parent) = backup_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)
                .map_err(|e| DbError::Io(format!("could not create {}: {e}", parent.display())))?;
        }
    }

    // `VACUUM INTO` needs a connected database. It refuses to overwrite, which is
    // what we want: a same-second collision should not silently clobber a backup.
    let url = format!("sqlite://{}", path.display());
    let options = SqliteConnectOptions::from_str(&url)
        .map_err(|e| DbError::Config(format!("invalid url for backup: {e}")))?
        .create_if_missing(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    let target = backup_path.display().to_string();
    sqlx::query("VACUUM INTO ?")
        .bind(&target)
        .execute(&pool)
        .await
        .map_err(|e| DbError::Io(format!("VACUUM INTO failed: {e}")))?;

    // A backup copy holds the same keys as the database; 644 here would quietly
    // undo the 600 the live file gets.
    restrict_permissions(&backup_path);

    // Bound the growth: keep only the newest few siblings. Without this, every
    // pre-migration backup accumulated forever — the 139-copy flood was as much
    // this missing prune as the ungated backup above it.
    prune_old_backups(&backup_path, KEEP_BACKUPS);

    Ok(backup_path)
}

/// Pre-migration backups kept beside the database; older ones are deleted
/// after each successful backup. Five mirrors the Drive retention in
/// `routes_backup::KEEP_BACKUPS`.
const KEEP_BACKUPS: usize = 5;

/// Whether any migration in `MIGRATOR` has not been applied to the database
/// at `path`.
///
/// Opens a throwaway read-only connection to count applied migrations. A
/// missing `_sqlx_migrations` table (a pre-sqlx database, or an empty file)
/// counts as zero applied, i.e. migrations pending — the conservative answer,
/// since `MIGRATOR.run` will create the table and apply everything anyway.
/// Unreadable files also report pending: a backup attempt then surfaces the
/// real error from `VACUUM INTO` instead of silently skipping protection.
async fn migrations_pending(path: &Path) -> Result<bool, DbError> {
    if is_memory(path) || !path.exists() {
        return Ok(false);
    }
    let url = format!("sqlite://{}", path.display());
    let options = SqliteConnectOptions::from_str(&url)
        .map_err(|e| DbError::Config(format!("invalid url for migration check: {e}")))?
        .create_if_missing(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let applied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
    )
    .fetch_one(&pool)
    .await
    .unwrap_or(0);
    let applied = if applied > 0 {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap_or(0)
    } else {
        0
    };
    pool.close().await;
    Ok((applied.max(0) as usize) < MIGRATOR.migrations.len())
}

/// Deletes all but the newest `keep` files matching `<stem>.<stamp>.bak`
/// beside `new_backup`.
///
/// Best-effort by design: a failed prune (permissions, a file vanishing
/// mid-scan) must never fail the backup that just succeeded — the next
/// backup retries. Only files with the exact sibling prefix are candidates,
/// so unrelated `.bak` files in the directory are never touched. Ordering is
/// by modification time, ties broken by the parsed stamp — not by filename:
/// same-second collision suffixes (`...Z-1.bak`) sort *before* the plain
/// stamp (`...Z.bak`) because `'-' < '.'`, so filename order would prune
/// the newest file first.
fn prune_old_backups(new_backup: &Path, keep: usize) {
    let Some(parent) = new_backup.parent() else {
        return;
    };
    let Some(file_name) = new_backup.file_name() else {
        return;
    };
    let file_name = file_name.to_string_lossy();
    let Some(stem) = file_name.split('.').next() else {
        return;
    };
    let prefix = format!("{stem}.");
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    let mut siblings: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|candidate| {
            candidate
                .file_name()
                .map(|name| {
                    let name = name.to_string_lossy();
                    name.starts_with(&prefix) && name.ends_with(".bak")
                })
                .unwrap_or(false)
        })
        .collect();
    if siblings.len() <= keep {
        return;
    }
    // Oldest first by modification time (the actual creation order), so the
    // prune window keeps the newest `keep` backups regardless of how the
    // same-second collision suffixes happen to sort by name. Mtime is the
    // primary key — the filename stamp is sampled earlier in `backup`, so a
    // backup created just after a second boundary carries a *later* stamp
    // than its mtime neighbour, and stamp-first ordering would prune it.
    // Only exact mtime ties (same filesystem tick) fall back to the parsed
    // stamp: plain stamp = sequence 0, `-N` = N.
    fn stamp_key(path: &Path) -> (String, u64) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bare = name.strip_suffix(".bak").unwrap_or(&name);
        match bare.rsplit_once('-') {
            Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => {
                (head.to_string(), tail.parse::<u64>().unwrap_or(0))
            }
            _ => (bare.to_string(), 0),
        }
    }
    fn modified(path: &Path) -> std::time::SystemTime {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    }
    siblings.sort_by(|a, b| {
        modified(a)
            .cmp(&modified(b))
            .then_with(|| stamp_key(a).cmp(&stamp_key(b)))
            .then_with(|| a.cmp(b))
    });
    for victim in siblings.iter().take(siblings.len() - keep) {
        let _ = std::fs::remove_file(victim);
    }
}

/// Whether every migration has been applied. Used by `GET /ready` (F-05) and by
/// `place-me doctor`.
pub async fn migrations_current(pool: &SqlitePool) -> Result<bool, DbError> {
    let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(pool)
        .await
        .map_err(|e| DbError::Migrate(e.to_string()))?;
    Ok(applied as usize == MIGRATOR.migrations.len())
}

/// Applies the pool-level PRAGMAs to `pool`.
///
/// Called after `open()` because sqlx hands out connections from the pool and the
/// PRAGMAs above only apply to the connection that ran them.
pub async fn apply_pragmas(pool: &SqlitePool) -> Result<(), DbError> {
    for (key, value) in PRAGMAS {
        if *key == "journal_mode" || *key == "mmap_size" {
            continue;
        }
        sqlx::query(&format!("PRAGMA {key} = {value}"))
            .execute(pool)
            .await
            .map_err(|e| DbError::Migrate(format!("PRAGMA {key}: {e}")))?;
    }
    Ok(())
}

/// Type alias so callers do not need to import sqlx.
pub type Pool = sqlx::Pool<Sqlite>;

#[cfg(test)]
mod backup_naming_tests {
    use super::*;

    /// Two backups in the same second must not collide.
    ///
    /// `open` takes a pre-migration backup and a user may run `place-me backup`
    /// in the same second. The names are timestamped to the second, so the second
    /// call used to fail with "output file already exists" and take the whole
    /// command down.
    #[tokio::test]
    async fn two_backups_in_the_same_second_get_distinct_names() {
        let dir = std::env::temp_dir().join("place-me-backup-naming");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let db = dir.join("place-me.db");

        let pool = open(&db.display().to_string(), 1).await.expect("open");
        sqlx::query("INSERT INTO skills (id, name, status, source, created_at, updated_at) VALUES ('s1','Rust','learning','manual','2026-10-01T00:00:00Z','2026-10-01T00:00:00Z')")
            .execute(&pool)
            .await
            .expect("insert");
        pool.close().await;

        let first = backup(&db).await.expect("first backup");
        let second = backup(&db).await.expect("second backup");

        assert_ne!(first, second, "two backups must not share a name");
        assert!(first.is_file() && second.is_file());
        assert!(second.display().to_string().contains('-'), "{second:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Regression: `open` must not back up on every call once migrations are
    /// applied. It used to gate on file content alone, so every `Db::open` —
    /// including a watcher re-running any CLI subcommand — wrote a fresh
    /// ~200MB copy. 139 of them ate 27GB before anyone noticed.
    #[tokio::test]
    async fn reopening_a_migrated_database_takes_no_new_backup() {
        let dir = std::env::temp_dir().join(format!(
            "place-me-backup-gate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let db = dir.join("place-me.db");

        // First open migrates a fresh file: no backup (nothing to protect).
        let pool = open(&db.display().to_string(), 1).await.expect("open");
        pool.close().await;
        let backups_after_first_open = count_backups(&db);
        assert_eq!(
            backups_after_first_open, 0,
            "a fresh install must not litter backups"
        );

        // Second open: content exists but migrations are current, so still no
        // backup. This is the assertion the flood violated.
        let pool = open(&db.display().to_string(), 1).await.expect("reopen");
        pool.close().await;
        assert_eq!(
            count_backups(&db),
            backups_after_first_open,
            "reopening a migrated database must not take a new backup"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn count_backups(db: &Path) -> usize {
        let stem = db
            .extension()
            .map(|_| {
                db.file_name()
                    .expect("file name")
                    .to_string_lossy()
                    .to_string()
            })
            .unwrap_or_default();
        let prefix = format!("{stem}.");
        std::fs::read_dir(db.parent().expect("parent"))
            .expect("read dir")
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().to_string();
                name.starts_with(&prefix) && name.ends_with(".bak")
            })
            .count()
    }

    /// The retention half of the fix: backups are pruned to `KEEP_BACKUPS`
    /// beside the database, newest kept.
    #[tokio::test]
    async fn backups_are_pruned_to_the_newest_few() {
        let dir = std::env::temp_dir().join(format!(
            "place-me-backup-prune-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let db = dir.join("place-me.db");

        let pool = open(&db.display().to_string(), 1).await.expect("open");
        pool.close().await;

        let total = KEEP_BACKUPS + 2;
        let mut created = Vec::new();
        for _ in 0..total {
            created.push(backup(&db).await.expect("backup"));
        }

        assert_eq!(
            count_backups(&db),
            KEEP_BACKUPS,
            "only the newest {KEEP_BACKUPS} backups are kept"
        );
        assert!(
            created[created.len() - 1].exists(),
            "the newest backup must survive pruning"
        );
        // The second-oldest original must be gone: seven backups, five kept,
        // two prunes, each deleting the oldest file present. created[0] is
        // deliberately not asserted on: when all seven land in the same
        // second, the seventh call reuses the plain-stamp name freed by the
        // sixth call's prune, so that path then holds the *newest* backup,
        // not the pruned original. created[1]'s suffixed name cannot be
        // reused within this many calls, so its absence proves the prune.
        assert!(
            !created[1].exists(),
            "the second-oldest backup must have been pruned"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_database_file_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("place-me-perms-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let db = dir.join("place-me.db");

        let pool = open(&db.display().to_string(), 1).await.expect("open");
        pool.close().await;

        let mode = std::fs::metadata(&db)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "got {:o}", mode & 0o777);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

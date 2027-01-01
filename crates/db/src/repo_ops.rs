//! Source registry, job queue, reminders, audit log and rejects.
//!
//! These are the operational tables: they make the service observable and
//! recoverable (F-12 to F-18, F-34, F-54, F-67). Everything here is written by
//! background work rather than by request handlers, so the recurring concerns are
//! concurrency (two workers, one job) and idempotency (a restart mid-send).

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};

use sqlx::Row;
use sqlx::SqlitePool;

use place_me_core as core;
use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::*;
use place_me_core::traits::{AuditRepo, JobRepo, ReminderRepo, SourceRepo};

use crate::error::{DbError, Result};
use crate::row::*;

// ----------------------------------------------------------------- sources

#[derive(Debug, Clone)]
pub struct SqliteSourceRepo {
    pool: SqlitePool,
    /// Failures before a source is auto-disabled (F-34).
    max_consecutive_failures: i64,
}

impl SqliteSourceRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            max_consecutive_failures: core::config::defaults::MAX_CONSECUTIVE_FAILURES,
        }
    }

    pub fn with_failure_threshold(pool: SqlitePool, max: i64) -> Self {
        Self {
            pool,
            max_consecutive_failures: max,
        }
    }

    pub async fn list(&self) -> Result<Vec<Source>> {
        let rows = sqlx::query(
            "SELECT id, type, name, enabled, schedule, config, last_run_at, last_success_at,
                    last_error, consecutive_failures
               FROM sources ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_source).collect()
    }

    pub async fn get(&self, id: SourceId) -> Result<Source> {
        let row = sqlx::query(
            "SELECT id, type, name, enabled, schedule, config, last_run_at, last_success_at,
                    last_error, consecutive_failures
               FROM sources WHERE id = ?",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::not_found("source", id))?;
        map_source(&row)
    }

    pub async fn upsert(&self, source: &Source) -> Result<()> {
        sqlx::query(
            "INSERT INTO sources (id, type, name, enabled, schedule, config, last_run_at,
                                  last_success_at, last_error, consecutive_failures,
                                  created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET
                 type = excluded.type, name = excluded.name, schedule = excluded.schedule,
                 config = excluded.config, updated_at = excluded.updated_at",
        )
        .bind(source.id.0.to_string())
        .bind(source.r#type.as_str())
        .bind(&source.name)
        .bind(i64::from(source.enabled))
        .bind(&source.schedule)
        .bind(encode_json(&source.config))
        .bind(&source.last_run_at)
        .bind(&source.last_success_at)
        .bind(&source.last_error)
        .bind(source.consecutive_failures)
        .bind(now_wire())
        .bind(now_wire())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn patch(&self, id: SourceId, patch: &SourcePatch) -> Result<Source> {
        let current = self.get(id).await?;

        if let Some(schedule) = &patch.schedule {
            core::validate::cron_expression("source", schedule)
                .map_err(|e| DbError::validation("source", "schedule", e))?;
        }

        let enabled = patch.enabled.unwrap_or(current.enabled);
        let config = patch
            .config
            .clone()
            .unwrap_or_else(|| current.config.clone());
        let schedule = patch
            .schedule
            .clone()
            .unwrap_or_else(|| current.schedule.clone());

        sqlx::query(
            "UPDATE sources SET enabled = ?, schedule = ?, config = ?, updated_at = ? WHERE id = ?",
        )
        .bind(i64::from(enabled))
        .bind(&schedule)
        .bind(encode_json(&config))
        .bind(now_wire())
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;

        let mut next = current;
        next.enabled = enabled;
        next.schedule = schedule;
        next.config = config;
        Ok(next)
    }

    pub async fn delete(&self, id: SourceId) -> Result<()> {
        let res = sqlx::query("DELETE FROM sources WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("source", id));
        }
        Ok(())
    }

    /// Records the outcome of a run and derives health (F-34).
    ///
    /// A source is auto-disabled after `max_consecutive_failures` so a
    /// permanently broken feed stops costing a request and a log line on every
    /// tick. It is *not* deleted, and `last_error` is kept, so the UI can still
    /// explain why it went quiet.
    pub async fn record_run(
        &self,
        id: SourceId,
        outcome: std::result::Result<(), String>,
    ) -> Result<Source> {
        let current = self.get(id).await?;
        let now = now_wire();

        let (error, failures, success): (Option<String>, i64, Option<String>) = match &outcome {
            Ok(()) => (None, 0, Some(now.clone())),
            Err(e) => (
                Some(e.clone()),
                current.consecutive_failures + 1,
                current.last_success_at.clone(),
            ),
        };

        let enabled = if failures >= self.max_consecutive_failures {
            false
        } else {
            current.enabled
        };

        sqlx::query(
            "UPDATE sources SET last_run_at = ?, last_success_at = ?, last_error = ?,
                    consecutive_failures = ?, enabled = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&now)
        .bind(&success)
        .bind(&error)
        .bind(failures)
        .bind(i64::from(enabled))
        .bind(&now)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;

        let mut next = current;
        next.last_run_at = Some(now.clone());
        next.last_success_at = success;
        next.last_error = error;
        next.consecutive_failures = failures;
        next.enabled = enabled;
        Ok(next)
    }

    /// Records a failed attempt that the job queue is about to retry.
    ///
    /// Deliberately does NOT increment `consecutive_failures`: that counter is
    /// charged once per finished sync job (see `record_run`), not once per
    /// retry. Charging per attempt meant one transient outage -- five job
    /// retries inside ~15 minutes of backoff -- exhausted the whole
    /// auto-disable budget, and sources stayed disabled long after the
    /// upstream recovered. `last_error` and `last_run_at` still move, so the
    /// UI shows the attempt and why it failed.
    pub async fn record_attempt_error(&self, id: SourceId, error: &str) -> Result<Source> {
        let current = self.get(id).await?;
        let now = now_wire();
        sqlx::query(
            "UPDATE sources SET last_run_at = ?, last_error = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&now)
        .bind(error)
        .bind(&now)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        let mut next = current;
        next.last_run_at = Some(now);
        next.last_error = Some(error.to_string());
        Ok(next)
    }

    pub async fn health(&self) -> Result<Vec<(String, SourceHealth)>> {
        Ok(self
            .list()
            .await?
            .into_iter()
            .map(|s| (s.name, s.health))
            .collect())
    }

    /// Enabled sources whose next run is overdue by more than `slack_multiple`
    /// times their interval (F-18).
    ///
    /// Computed from `last_run_at` rather than a persisted next-run stamp, so it
    /// is correct even if the process was down when it should have fired.
    /// Enabled sources overdue by more than `slack_intervals` of their interval (F-18).
    ///
    /// Derived from `last_run_at` rather than a persisted "next run" stamp, so it
    /// stays correct across a restart: an interval can be approximated without a
    /// full cron parser, and "was it overdue" is the only question being asked.
    pub async fn overdue(&self, now: DateTime<Utc>, slack_intervals: u32) -> Result<Vec<Source>> {
        let sources = self.list().await?;
        let mut out = Vec::new();
        for s in sources {
            if !s.enabled {
                continue;
            }
            let Some(interval) = core::cron::approx_interval(&s.schedule) else {
                continue;
            };
            let slack = interval
                .checked_mul(i32::try_from(slack_intervals).unwrap_or(i32::MAX))
                .unwrap_or(Duration::days(365));

            // A source that has never run is overdue by definition; using `now` as
            // its reference avoids treating it as infinitely late and re-syncing it
            // on every single boot.
            let reference = match &s.last_run_at {
                Some(at) => at.parse::<DateTime<Utc>>().unwrap_or(now),
                None => now - slack,
            };
            if now - reference > slack {
                out.push(s);
            }
        }
        Ok(out)
    }
}

/// Health derived from a source's own bookkeeping, not stored.
///
/// Deriving it keeps `sources` free of a column that could disagree with
/// `consecutive_failures`, which is the field that actually decides.
fn health_of(s: &SourceRow) -> SourceHealth {
    // A source that has been failing reports as failing even after it is
    // auto-disabled. `enabled` is checked SECOND, not first: the auto-disable fires
    // once `consecutive_failures` reaches the threshold, so testing `!enabled`
    // first made every broken source report a bland "disabled" forever, and the
    // Pipeline screen's Failing counter read 0 during a real outage -- the source
    // had stopped working and the one number meant to say so said nothing.
    //
    // So `disabled` means "switched off deliberately and not currently broken",
    // which is a user choice. A failing source stays `failing`; the caller can see
    // `enabled == false` alongside it.
    let by_failures = match s.consecutive_failures {
        0 if s.last_success_at.is_some() => SourceHealth::Ok,
        0 => SourceHealth::Stale,
        1 => SourceHealth::Degraded,
        _ => SourceHealth::Failing,
    };
    if s.enabled || by_failures == SourceHealth::Failing {
        by_failures
    } else {
        SourceHealth::Disabled
    }
}

struct SourceRow {
    id: SourceId,
    r#type: SourceType,
    name: String,
    enabled: bool,
    schedule: String,
    config: serde_json::Value,
    last_run_at: Option<String>,
    last_success_at: Option<String>,
    last_error: Option<String>,
    consecutive_failures: i64,
}

impl SourceRow {
    fn into_source(self) -> Result<Source> {
        let health = health_of(&self);
        Ok(Source {
            id: self.id,
            r#type: self.r#type,
            name: self.name,
            enabled: self.enabled,
            schedule: self.schedule,
            config: self.config,
            last_run_at: self.last_run_at,
            last_success_at: self.last_success_at,
            last_error: self.last_error,
            consecutive_failures: self.consecutive_failures,
            health,
        })
    }
}

fn map_source(row: &sqlx::sqlite::SqliteRow) -> Result<Source> {
    let t = decode("sources", "type", &string(row, "type"), SourceType::parse)?;
    let id = SourceId::parse(&string(row, "id")).unwrap_or_else(|_| SourceId::new());
    SourceRow {
        id,
        r#type: t,
        name: string(row, "name"),
        enabled: flag(row, "enabled"),
        schedule: string(row, "schedule"),
        config: json(row, "config"),
        last_run_at: opt_string(row, "last_run_at"),
        last_success_at: opt_string(row, "last_success_at"),
        last_error: opt_string(row, "last_error"),
        consecutive_failures: int(row, "consecutive_failures"),
    }
    .into_source()
}

#[async_trait]
impl SourceRepo for SqliteSourceRepo {
    async fn list(&self) -> core::Result<Vec<Source>> {
        SqliteSourceRepo::list(self)
            .await
            .map_err(core::Error::from)
    }

    async fn get(&self, id: SourceId) -> core::Result<Source> {
        SqliteSourceRepo::get(self, id)
            .await
            .map_err(core::Error::from)
    }

    async fn upsert(&self, source: &Source) -> core::Result<()> {
        SqliteSourceRepo::upsert(self, source)
            .await
            .map_err(core::Error::from)
    }

    async fn record_run(
        &self,
        id: SourceId,
        outcome: std::result::Result<(), String>,
    ) -> core::Result<()> {
        SqliteSourceRepo::record_run(self, id, outcome)
            .await
            .map(|_| ())
            .map_err(core::Error::from)
    }

    async fn health(&self) -> core::Result<Vec<(String, SourceHealth)>> {
        SqliteSourceRepo::health(self)
            .await
            .map_err(core::Error::from)
    }
}

// -------------------------------------------------------------------- jobs

#[derive(Debug, Clone)]
pub struct SqliteJobRepo {
    pool: SqlitePool,
}

/// How long a claimed job may run before another worker assumes it died (F-12).
pub const LOCK_STALE_AFTER_SECS: i64 = 900;

/// A claimed job older than this is assumed to have lost its worker (F-12).
pub fn lock_stale_after() -> Duration {
    Duration::seconds(LOCK_STALE_AFTER_SECS)
}

impl SqliteJobRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Adds a job. `run_at` in the past runs immediately.
    /// Adds a job, or returns the existing queued one for the same `dedupe_key`.
    ///
    /// Dedupe is what stops the runner queueing a source once per tick while it is
    /// already waiting. The conflict is resolved with `DO NOTHING` and the row is
    /// then read back, so a duplicate enqueue is a cheap no-op rather than an error
    /// the caller has to interpret.
    pub async fn enqueue_at(
        &self,
        kind: JobKind,
        payload: serde_json::Value,
        run_at: DateTime<Utc>,
    ) -> Result<JobId> {
        // A unique key by default: dedupe is opt-in. Using an empty key would make
        // every enqueue collide with every other and silently drop jobs.
        self.enqueue_at_for(kind, payload, run_at, format!("job:{}", JobId::new().0))
            .await
    }

    /// As [`Self::enqueue_at`], with an explicit dedupe key.
    ///
    /// The key identifies what the job is for -- a source id for a sync, empty for
    /// global work -- so re-queueing the same work while one copy is still pending
    /// is a no-op.
    pub async fn enqueue_at_for(
        &self,
        kind: JobKind,
        payload: serde_json::Value,
        run_at: DateTime<Utc>,
        dedupe_key: String,
    ) -> Result<JobId> {
        let id = JobId::new();
        sqlx::query(
            "INSERT INTO jobs (id, kind, payload, state, run_at, attempts, last_error,
                               locked_at, created_at, dedupe_key)
             VALUES (?, ?, ?, 'queued', ?, 0, NULL, NULL, ?, ?)
             ON CONFLICT DO NOTHING",
        )
        .bind(id.0.to_string())
        .bind(kind.as_str())
        .bind(encode_json(&payload))
        .bind(wire_instant(run_at))
        .bind(now_wire())
        .bind(&dedupe_key)
        .execute(&self.pool)
        .await?;

        // `DO NOTHING` means the insert was suppressed, so this id is not in the
        // table. Read back the job that is already queued for this key.
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT id FROM jobs WHERE kind = ? AND dedupe_key = ? AND state = 'queued' LIMIT 1",
        )
        .bind(kind.as_str())
        .bind(&dedupe_key)
        .fetch_optional(&self.pool)
        .await?;

        match existing {
            Some(found) => JobId::parse(&found).map_err(|_| DbError::corrupt("jobs", "id", found)),
            // No queued row: either the insert succeeded, or the job was claimed and
            // completed between the two statements. Both mean the work is scheduled.
            None => Ok(id),
        }
    }

    /// Atomically claims up to `limit` due jobs.
    ///
    /// The claim is a single `UPDATE ... WHERE id IN (SELECT ... LIMIT n)` inside
    /// one statement, so two workers cannot both take the same job: the second
    /// one's `SELECT` sees the rows already flipped to `running`. Claiming with
    /// `SELECT` then `UPDATE` would leave a window where a crash between the two
    /// leaves a job claimed by nobody.
    pub async fn claim(&self, limit: u32, now: DateTime<Utc>) -> Result<Vec<Job>> {
        let sql = format!(
            "UPDATE jobs
                SET state = 'running', locked_at = ?, attempts = attempts + 1
              WHERE id IN (
                    SELECT id FROM jobs
                     WHERE state = 'queued' AND run_at <= ?
                     ORDER BY run_at ASC
                     LIMIT {}
                  )
              RETURNING id, kind, payload, state, run_at, attempts, last_error, locked_at, created_at",
            limit
        );

        let rows = sqlx::query(&sql)
            .bind(wire_instant(now))
            .bind(wire_instant(now))
            .fetch_all(&self.pool)
            .await?;

        let mut jobs: Vec<Job> = rows.iter().map(map_job).collect::<Result<Vec<_>>>()?;
        // `RETURNING` makes no ordering promise, so the subquery's ORDER BY does not
        // survive into the result set. Without this sort a small batch limit can
        // hand back newer jobs first and starve an older one indefinitely.
        jobs.sort_by_key(|j| j.run_at.clone());
        Ok(jobs)
    }

    pub async fn complete(
        &self,
        id: JobId,
        outcome: std::result::Result<(), String>,
    ) -> Result<()> {
        let (state, error) = match &outcome {
            Ok(()) => ("done", None),
            Err(e) => ("failed", Some(e.clone())),
        };
        sqlx::query("UPDATE jobs SET state = ?, last_error = ?, locked_at = NULL WHERE id = ?")
            .bind(state)
            .bind(&error)
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Puts a failed job back in the queue for another attempt, with the delay
    /// already computed by the caller's backoff (F-14).
    pub async fn retry_later(&self, id: JobId, run_at: DateTime<Utc>, error: &str) -> Result<()> {
        sqlx::query(
            "UPDATE jobs SET state = 'queued', run_at = ?, last_error = ?, locked_at = NULL
              WHERE id = ?",
        )
        .bind(wire_instant(run_at))
        .bind(error)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list(&self, limit: u32) -> Result<Vec<Job>> {
        let rows = sqlx::query(
            "SELECT id, kind, payload, state, run_at, attempts, last_error, locked_at, created_at
               FROM jobs ORDER BY run_at DESC LIMIT ?",
        )
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_job).collect()
    }

    /// Whether any job with this kind and dedupe key has ever been recorded.
    ///
    /// The unique index is partial (`state = 'queued'`), so it only prevents two
    /// copies waiting at once. A weekly job that finishes would otherwise be
    /// enqueued again on the next tick. Callers that need "once per period" use
    /// this check before enqueueing.
    pub async fn exists_for(&self, kind: JobKind, dedupe_key: &str) -> Result<bool> {
        let found: Option<i64> =
            sqlx::query_scalar("SELECT 1 FROM jobs WHERE kind = ? AND dedupe_key = ? LIMIT 1")
                .bind(kind.as_str())
                .bind(dedupe_key)
                .fetch_optional(&self.pool)
                .await?;
        Ok(found.is_some())
    }

    /// Jobs of one kind, newest first. Used by the browser-preparation queue so
    /// its history is not mixed with source syncs in the diagnostics list.
    pub async fn list_by_kind(&self, kind: JobKind, limit: u32) -> Result<Vec<Job>> {
        let rows = sqlx::query(
            "SELECT id, kind, payload, state, run_at, attempts, last_error, locked_at, created_at
               FROM jobs WHERE kind = ? ORDER BY run_at DESC LIMIT ?",
        )
        .bind(kind.as_str())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_job).collect()
    }

    /// Jobs in any of `states`, newest first.
    ///
    /// The Doctor asks for `failed` and `running`, the two states that mean
    /// something is stuck or broken. The SQL is built from a closed enum's own
    /// strings, so the `IN` list cannot be influenced by a caller.
    pub async fn list_by_states(&self, states: &[JobState], limit: u32) -> Result<Vec<Job>> {
        if states.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; states.len()].join(", ");
        let sql = format!(
            "SELECT id, kind, payload, state, run_at, attempts, last_error, locked_at, created_at
               FROM jobs WHERE state IN ({placeholders}) ORDER BY run_at DESC LIMIT ?"
        );
        let mut query = sqlx::query(&sql);
        for state in states {
            query = query.bind(state.as_str());
        }
        let rows = query.bind(i64::from(limit)).fetch_all(&self.pool).await?;
        rows.iter().map(map_job).collect()
    }

    /// Jobs waiting to run, for `/metrics` (F-69).
    pub async fn depth(&self) -> Result<i64> {
        let row = sqlx::query("SELECT COUNT(*) AS n FROM jobs WHERE state = 'queued'")
            .fetch_one(&self.pool)
            .await?;
        Ok(int(&row, "n"))
    }

    /// Reclaims jobs whose worker died mid-run (F-12).
    ///
    /// On boot this is what turns a hard kill during a sync back into pending work
    /// instead of a job stuck in `running` forever.
    pub async fn recover_stale(&self, now: DateTime<Utc>) -> Result<u64> {
        let cutoff = now - lock_stale_after();
        let res = sqlx::query(
            "UPDATE jobs SET state = 'queued', locked_at = NULL
              WHERE state = 'running'
                AND (locked_at IS NULL OR locked_at < ?)",
        )
        .bind(wire_instant(cutoff))
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    /// Job history retention (PRD §14: 30 days).
    pub async fn prune_before(&self, cutoff: DateTime<Utc>) -> Result<u64> {
        let res =
            sqlx::query("DELETE FROM jobs WHERE state IN ('done', 'failed') AND created_at < ?")
                .bind(wire_instant(cutoff))
                .execute(&self.pool)
                .await?;
        Ok(res.rows_affected())
    }
}

fn map_job(row: &sqlx::sqlite::SqliteRow) -> Result<Job> {
    Ok(Job {
        id: JobId::parse(&string(row, "id")).unwrap_or_else(|_| JobId::new()),
        kind: decode("jobs", "kind", &string(row, "kind"), JobKind::parse)?,
        payload: json(row, "payload"),
        state: decode("jobs", "state", &string(row, "state"), JobState::parse)?,
        run_at: place_me_core::dates::to_wire(instant(row, "jobs", "run_at")?),
        attempts: int(row, "attempts"),
        last_error: opt_string(row, "last_error"),
        locked_at: opt_instant(row, "jobs", "locked_at")?.map(wire_instant),
        created_at: place_me_core::dates::to_wire(instant(row, "jobs", "created_at")?),
    })
}

#[async_trait]
impl JobRepo for SqliteJobRepo {
    async fn enqueue(
        &self,
        kind: JobKind,
        payload: serde_json::Value,
        run_at: DateTime<Utc>,
    ) -> core::Result<JobId> {
        SqliteJobRepo::enqueue_at(self, kind, payload, run_at)
            .await
            .map_err(core::Error::from)
    }

    async fn claim(&self, limit: u32, now: DateTime<Utc>) -> core::Result<Vec<Job>> {
        SqliteJobRepo::claim(self, limit, now)
            .await
            .map_err(core::Error::from)
    }

    async fn complete(
        &self,
        id: JobId,
        outcome: std::result::Result<(), String>,
    ) -> core::Result<()> {
        SqliteJobRepo::complete(self, id, outcome)
            .await
            .map_err(core::Error::from)
    }

    async fn list(&self, limit: u32) -> core::Result<Vec<Job>> {
        SqliteJobRepo::list(self, limit)
            .await
            .map_err(core::Error::from)
    }

    async fn depth(&self) -> core::Result<i64> {
        SqliteJobRepo::depth(self).await.map_err(core::Error::from)
    }

    async fn recover_stale(&self, stale_before: DateTime<Utc>) -> core::Result<u64> {
        SqliteJobRepo::recover_stale(self, stale_before)
            .await
            .map_err(core::Error::from)
    }
}

// --------------------------------------------------------------- reminders

#[derive(Debug, Clone)]
pub struct SqliteReminderRepo {
    pool: SqlitePool,
}

impl SqliteReminderRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self, include_terminal: bool) -> Result<Vec<Reminder>> {
        let rows = if include_terminal {
            sqlx::query(
                "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                        last_error, dedupe_key, created_at, updated_at
                   FROM reminders ORDER BY due_at ASC",
            )
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                        last_error, dedupe_key, created_at, updated_at
                   FROM reminders WHERE status = 'queued' ORDER BY due_at ASC",
            )
            .fetch_all(&self.pool)
            .await?
        };
        rows.iter().map(map_reminder).collect()
    }

    /// Creates a reminder, or returns the existing one when `dedupe_key` matches.
    ///
    /// This is what makes the generator idempotent (F-54): re-running it after a
    /// restart must not stack a second "7d before deadline" reminder for the same
    /// opportunity.
    pub async fn create_idempotent(&self, reminder: &Reminder) -> Result<(Reminder, bool)> {
        if let Some(existing) = self.find_by_dedupe(&reminder.dedupe_key).await? {
            return Ok((existing, false));
        }
        let now = now_wire();
        sqlx::query(
            "INSERT INTO reminders (id, target_type, target_id, due_at, channel, status,
                                    attempts, last_error, dedupe_key, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, 'queued', 0, NULL, ?, ?, ?)",
        )
        .bind(reminder.id.0.to_string())
        .bind(reminder.target_type.as_str())
        .bind(&reminder.target_id)
        .bind(&reminder.due_at)
        .bind(reminder.channel.as_str())
        .bind(&reminder.dedupe_key)
        .bind(&now)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        let mut created = reminder.clone();
        created.status = ReminderStatus::Queued;
        created.created_at = now.clone();
        created.updated_at = now;
        Ok((created, true))
    }

    pub async fn find_by_dedupe(&self, key: &str) -> Result<Option<Reminder>> {
        let row = sqlx::query(
            "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                    last_error, dedupe_key, created_at, updated_at
               FROM reminders WHERE dedupe_key = ?",
        )
        .bind(key)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_reminder).transpose()
    }

    pub async fn get(&self, id: ReminderId) -> Result<Reminder> {
        let row = sqlx::query(
            "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                    last_error, dedupe_key, created_at, updated_at
               FROM reminders WHERE id = ?",
        )
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::not_found("reminder", id))?;
        map_reminder(&row)
    }

    /// Reminders due at or before `now`.
    pub async fn due(&self, now: DateTime<Utc>, limit: u32) -> Result<Vec<Reminder>> {
        let rows = sqlx::query(
            "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                    last_error, dedupe_key, created_at, updated_at
               FROM reminders WHERE status = 'queued' AND due_at <= ?
              ORDER BY due_at ASC LIMIT ?",
        )
        .bind(wire_instant(now))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_reminder).collect()
    }

    /// Due reminders for one channel.
    ///
    /// In-app rows are delivered by being listed in the agenda, so marking them
    /// sent must not depend on SMTP being configured. Querying per channel also
    /// stops a backlog of overdue in-app rows from starving email delivery.
    pub async fn due_channel(
        &self,
        now: DateTime<Utc>,
        channel: Channel,
        limit: u32,
    ) -> Result<Vec<Reminder>> {
        let rows = sqlx::query(
            "SELECT id, target_type, target_id, due_at, channel, status, attempts,
                    last_error, dedupe_key, created_at, updated_at
               FROM reminders WHERE status = 'queued' AND channel = ? AND due_at <= ?
              ORDER BY due_at ASC LIMIT ?",
        )
        .bind(channel.as_str())
        .bind(wire_instant(now))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_reminder).collect()
    }

    pub async fn update(&self, reminder: &Reminder) -> Result<()> {
        sqlx::query(
            "UPDATE reminders SET due_at = ?, channel = ?, status = ?, attempts = ?,
                    last_error = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&reminder.due_at)
        .bind(reminder.channel.as_str())
        .bind(reminder.status.as_str())
        .bind(reminder.attempts)
        .bind(&reminder.last_error)
        .bind(now_wire())
        .bind(reminder.id.0.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Records a failed delivery attempt, keeping the reminder queued for retry.
    pub async fn record_attempt(
        &self,
        id: ReminderId,
        error: &str,
        max_attempts: i64,
    ) -> Result<Reminder> {
        let mut r = self.get(id).await?;
        r.attempts += 1;
        r.last_error = Some(error.to_string());
        r.status = if r.attempts >= max_attempts {
            // Out of attempts: stop retrying rather than failing forever.
            ReminderStatus::Failed
        } else {
            ReminderStatus::Queued
        };
        self.update(&r).await?;
        Ok(r)
    }

    pub async fn delete(&self, id: ReminderId) -> Result<bool> {
        let res = sqlx::query("DELETE FROM reminders WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    /// The dedupe key for a generated reminder (F-54).
    ///
    /// Includes the target, the offset and the *deadline it was derived from*, so a
    /// deadline that moves produces a new reminder while re-running the generator
    /// for an unchanged deadline does not.
    pub fn dedupe_key(
        target_type: ReminderTargetType,
        target_id: &str,
        offset: &str,
        deadline: &str,
    ) -> String {
        // `as_str()` rather than `Display`: the key is persisted, so it must match
        // the database representation of the enum, not a pretty-printed form that
        // could change.
        format!("{}:{target_id}:{offset}:{deadline}", target_type.as_str())
    }
}

fn map_reminder(row: &sqlx::sqlite::SqliteRow) -> Result<Reminder> {
    const E: &str = "reminders";
    Ok(Reminder {
        id: ReminderId::parse(&string(row, "id")).unwrap_or_else(|_| ReminderId::new()),
        target_type: decode(
            E,
            "target_type",
            &string(row, "target_type"),
            ReminderTargetType::parse,
        )?,
        target_id: string(row, "target_id"),
        due_at: place_me_core::dates::to_wire(instant(row, E, "due_at")?),
        channel: decode(E, "channel", &string(row, "channel"), Channel::parse)?,
        status: decode(E, "status", &string(row, "status"), ReminderStatus::parse)?,
        attempts: int(row, "attempts"),
        last_error: opt_string(row, "last_error"),
        dedupe_key: string(row, "dedupe_key"),
        created_at: place_me_core::dates::to_wire(instant(row, E, "created_at")?),
        updated_at: place_me_core::dates::to_wire(instant(row, E, "updated_at")?),
    })
}

#[async_trait]
impl ReminderRepo for SqliteReminderRepo {
    async fn list(&self, include_terminal: bool) -> core::Result<Vec<Reminder>> {
        SqliteReminderRepo::list(self, include_terminal)
            .await
            .map_err(core::Error::from)
    }

    async fn get(&self, id: ReminderId) -> core::Result<Reminder> {
        SqliteReminderRepo::get(self, id)
            .await
            .map_err(core::Error::from)
    }

    async fn upsert(&self, reminder: &Reminder) -> core::Result<()> {
        SqliteReminderRepo::update(self, reminder)
            .await
            .map_err(core::Error::from)
    }

    async fn delete(&self, id: ReminderId) -> core::Result<bool> {
        SqliteReminderRepo::delete(self, id)
            .await
            .map_err(core::Error::from)
    }

    async fn due(&self, now: DateTime<Utc>, limit: u32) -> core::Result<Vec<Reminder>> {
        SqliteReminderRepo::due(self, now, limit)
            .await
            .map_err(core::Error::from)
    }
}

// ------------------------------------------------------------------ audit

#[derive(Debug, Clone)]
pub struct SqliteAuditRepo {
    pool: SqlitePool,
}

impl SqliteAuditRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn recent(&self, limit: u32) -> Result<Vec<AuditEntry>> {
        let rows = sqlx::query(
            "SELECT id, at, actor, action, entity, entity_id, diff
               FROM audit_log ORDER BY id DESC LIMIT ?",
        )
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|r| {
                Ok(AuditEntry {
                    id: int(r, "id"),
                    at: place_me_core::dates::to_wire(instant(r, "audit_log", "at")?),
                    actor: string(r, "actor"),
                    action: string(r, "action"),
                    entity: string(r, "entity"),
                    entity_id: string(r, "entity_id"),
                    diff: opt_json(r, "diff"),
                })
            })
            .collect()
    }
}

#[async_trait]
impl AuditRepo for SqliteAuditRepo {
    async fn record(
        &self,
        actor: &Actor,
        action: &str,
        entity: &str,
        entity_id: &str,
        diff: Option<serde_json::Value>,
    ) -> core::Result<()> {
        sqlx::query(
            "INSERT INTO audit_log (at, actor, action, entity, entity_id, diff)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(now_wire())
        .bind(actor.to_string())
        .bind(action)
        .bind(entity)
        .bind(entity_id)
        .bind(diff.as_ref().map(encode_json))
        .execute(&self.pool)
        .await
        .map_err(|e| core::Error::Internal(e.to_string()))?;
        Ok(())
    }

    async fn recent(&self, limit: u32) -> core::Result<Vec<AuditEntry>> {
        SqliteAuditRepo::recent(self, limit)
            .await
            .map_err(core::Error::from)
    }
}

// ---------------------------------------------------------------- rejects

#[derive(Debug, Clone)]
pub struct SqliteRejectRepo {
    pool: SqlitePool,
}

impl SqliteRejectRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Records an item the pipeline refused, with the reason (F-35).
    ///
    /// Rejects are kept rather than logged-and-dropped: when a feed silently
    /// stops yielding results, the rejects table is where the reason is.
    pub async fn record(
        &self,
        source_id: SourceId,
        reason: RejectReason,
        detail: Option<&str>,
        raw: &serde_json::Value,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO rejects (id, source_id, reason, detail, raw, at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(source_id.0.to_string())
        .bind(reason.as_str())
        .bind(detail)
        .bind(encode_json(raw))
        .bind(now_wire())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list(&self, source_id: Option<SourceId>, limit: u32) -> Result<Vec<Reject>> {
        let rows = match source_id {
            Some(id) => {
                sqlx::query(
                    "SELECT id, source_id, reason, detail, raw, at FROM rejects
                      WHERE source_id = ? ORDER BY at DESC LIMIT ?",
                )
                .bind(id.0.to_string())
                .bind(i64::from(limit))
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query(
                    "SELECT id, source_id, reason, detail, raw, at FROM rejects
                      ORDER BY at DESC LIMIT ?",
                )
                .bind(i64::from(limit))
                .fetch_all(&self.pool)
                .await?
            }
        };

        rows.iter()
            .map(|r| {
                Ok(Reject {
                    id: RejectId::parse(&string(r, "id")).unwrap_or_else(|_| RejectId::new()),
                    source_id: SourceId::parse(&string(r, "source_id"))
                        .unwrap_or_else(|_| SourceId::new()),
                    reason: decode(
                        "rejects",
                        "reason",
                        &string(r, "reason"),
                        RejectReason::parse,
                    )?,
                    detail: opt_string(r, "detail"),
                    raw: json(r, "raw"),
                    at: place_me_core::dates::to_wire(instant(r, "rejects", "at")?),
                })
            })
            .collect()
    }

    /// Reject counts by reason, for `/verify` and `/metrics`.
    pub async fn counts_by_reason(&self) -> Result<Vec<(RejectReason, i64)>> {
        let rows = sqlx::query("SELECT reason, COUNT(*) AS n FROM rejects GROUP BY reason")
            .fetch_all(&self.pool)
            .await?;
        let mut out = Vec::new();
        for r in rows {
            let raw = string(&r, "reason");
            if let Some(reason) = RejectReason::parse(&raw) {
                out.push((reason, int(&r, "n")));
            }
        }
        Ok(out)
    }

    /// Retention for rejects: 30 days is enough to explain a recent regression
    /// without growing without bound.
    pub async fn prune_before(&self, cutoff: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM rejects WHERE at < ?")
            .bind(wire_instant(cutoff))
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }
}

// -------------------------------------------------------------- deliveries

#[derive(Debug, Clone)]
pub struct SqliteDeliveryRepo {
    pool: SqlitePool,
}

impl SqliteDeliveryRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn record(
        &self,
        channel: Channel,
        kind: &str,
        payload_hash: &str,
        status: DeliveryStatus,
        error: Option<&str>,
    ) -> Result<Delivery> {
        let id = DeliveryId::new();
        let sent_at = matches!(status, DeliveryStatus::Sent).then(now_wire);
        sqlx::query(
            "INSERT INTO deliveries (id, channel, kind, payload_hash, status, error, sent_at,
                                     created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(channel.as_str())
        .bind(kind)
        .bind(payload_hash)
        .bind(status.as_str())
        .bind(error)
        .bind(&sent_at)
        .bind(now_wire())
        .execute(&self.pool)
        .await?;

        Ok(Delivery {
            id,
            channel,
            kind: kind.to_string(),
            payload_hash: payload_hash.to_string(),
            status,
            error: error.map(str::to_string),
            sent_at,
        })
    }

    /// Whether an identical payload was already delivered inside the dedupe window
    /// (F-61).
    ///
    /// Without this a digest that has not changed gets resent on every tick, which
    /// is how a notification channel becomes something the user mutes.
    pub async fn recently_delivered(
        &self,
        payload_hash: &str,
        window: Duration,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let cutoff = now - window;
        let row = sqlx::query(
            "SELECT COUNT(*) AS n FROM deliveries
              WHERE payload_hash = ? AND status = 'sent' AND created_at >= ?",
        )
        .bind(payload_hash)
        .bind(wire_instant(cutoff))
        .fetch_one(&self.pool)
        .await?;
        Ok(int(&row, "n") > 0)
    }

    /// Whether this channel was already tried for an identical payload inside the
    /// dedupe window.
    ///
    /// Counts failures as well as successes: a digest loop that retries a broken
    /// SMTP host every tick is worse than one that waits for the next window.
    /// Per channel, so one failed channel cannot suppress a healthy one.
    pub async fn recently_attempted_on(
        &self,
        channel: Channel,
        payload_hash: &str,
        window: Duration,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let cutoff = now - window;
        let row = sqlx::query(
            "SELECT COUNT(*) AS n FROM deliveries
              WHERE channel = ? AND payload_hash = ? AND created_at >= ?",
        )
        .bind(channel.as_str())
        .bind(payload_hash)
        .bind(wire_instant(cutoff))
        .fetch_one(&self.pool)
        .await?;
        Ok(int(&row, "n") > 0)
    }

    pub async fn list(&self, limit: u32) -> Result<Vec<Delivery>> {
        let rows = sqlx::query(
            "SELECT id, channel, kind, payload_hash, status, error, sent_at FROM deliveries
              ORDER BY created_at DESC LIMIT ?",
        )
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(Delivery {
                    id: DeliveryId::parse(&string(r, "id")).unwrap_or_else(|_| DeliveryId::new()),
                    channel: decode(
                        "deliveries",
                        "channel",
                        &string(r, "channel"),
                        Channel::parse,
                    )?,
                    kind: string(r, "kind"),
                    payload_hash: string(r, "payload_hash"),
                    status: decode(
                        "deliveries",
                        "status",
                        &string(r, "status"),
                        DeliveryStatus::parse,
                    )?,
                    error: opt_string(r, "error"),
                    sent_at: opt_instant(r, "deliveries", "sent_at")?.map(wire_instant),
                })
            })
            .collect()
    }

    pub async fn prune_before(&self, cutoff: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query("DELETE FROM deliveries WHERE created_at < ?")
            .bind(wire_instant(cutoff))
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }
}

/// Lets the pipeline record rejects through this repository.
///
/// Rejects are kept rather than logged and dropped: when a feed silently stops
/// yielding results, this table is where the reason is.
#[async_trait::async_trait]
impl core::traits::RejectSink for SqliteRejectRepo {
    async fn record(
        &self,
        source_id: SourceId,
        reason: RejectReason,
        detail: &str,
        raw: &serde_json::Value,
    ) -> core::error::Result<()> {
        // The inherent method, so this does not recurse through the trait impl.
        SqliteRejectRepo::record(self, source_id, reason, Some(detail), raw)
            .await
            .map_err(core::Error::from)
    }
}

/// A perk on its way in, borrowed from the connector's output.
#[derive(Debug, Clone, Copy)]
pub struct NewPerk<'a> {
    pub source_id: &'a str,
    pub external_id: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub category: &'a str,
    pub offer_url: &'a str,
    pub source_url: &'a str,
    pub posted_at: Option<&'a str>,
    pub now: &'a str,
}

/// Student perks, from the Resourify catalogue.
///
/// Its own table and its own repo: a perk is not an opportunity and must never be
/// counted, scored or expired as one.
#[derive(Debug, Clone)]
pub struct SqlitePerkRepo {
    pool: SqlitePool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Perk {
    pub id: String,
    pub source_id: String,
    pub external_id: String,
    pub title: String,
    pub description: String,
    pub category: String,
    /// Where the offer is redeemed. Not our summary page.
    pub offer_url: String,
    pub source_url: String,
    pub posted_at: Option<String>,
    pub first_seen_at: String,
    pub last_seen_at: String,
    /// Whether the publisher marks this offer as student-specific.
    ///
    /// Carried all the way to the API because the opposite -- an assumption that
    /// a "student perks" page holds student perks -- is exactly the kind of thing
    /// this app refuses to print. Resourify's catalogue is public discounts, and
    /// calling them student benefits because the user asked for student benefits
    /// would be a fabrication the schema already had the data to disprove.
    pub is_student: bool,
}

impl SqlitePerkRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    const COLUMNS: &'static str = "id, source_id, external_id, title, description, \
                                 category, offer_url, source_url, posted_at, \
                                 first_seen_at, last_seen_at, is_student";

    /// Insert or refresh by the publisher's own slug.
    ///
    /// `posted_at` is COALESCEd, exactly like the opportunities table: a feed
    /// that stops stamping a date must not erase the one we already hold, and a
    /// missing date is never replaced with today.
    /// One perk, as read from the publisher.
    ///
    /// A struct rather than nine positional arguments: the call site had
    /// `&"",  "", &url, &source_url, posted.as_deref(), &now` in sequence,
    /// where a swap of two `&str`s compiles and silently writes the offer URL
    /// into the page we read it from.
    pub async fn upsert(&self, perk: NewPerk<'_>) -> Result<()> {
        let NewPerk {
            source_id,
            external_id,
            title,
            description,
            category,
            offer_url,
            source_url,
            posted_at,
            now,
        } = perk;
        let id = uuid_like();
        sqlx::query(
            "INSERT INTO perks (id, source_id, external_id, title, description, category,
                                offer_url, source_url, posted_at, first_seen_at, last_seen_at)
             VALUES (?,?,?,?,?,?,?,?,?,?,?)
             ON CONFLICT (source_id, external_id) DO UPDATE SET
                 title = excluded.title,
                 description = excluded.description,
                 category = excluded.category,
                 offer_url = excluded.offer_url,
                 source_url = excluded.source_url,
                 posted_at = COALESCE(excluded.posted_at, perks.posted_at),
                 last_seen_at = excluded.last_seen_at",
        )
        .bind(id)
        .bind(source_id)
        .bind(external_id)
        .bind(title)
        .bind(description)
        .bind(category)
        .bind(offer_url)
        .bind(source_url)
        .bind(posted_at)
        .bind(now)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Newest first, then by title. `is_test`/`is_seed` do not exist on this
    /// table: nothing seeds it and no QA fixture writes to it, so a filter
    /// pretending otherwise would be noise.
    pub async fn list(&self, limit: u32) -> Result<Vec<Perk>> {
        let rows = sqlx::query(&format!(
            "SELECT {} FROM perks
              ORDER BY COALESCE(posted_at, first_seen_at) DESC, title ASC
              LIMIT ?",
            Self::COLUMNS
        ))
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|r| Perk {
                id: sget(r, "id"),
                source_id: sget(r, "source_id"),
                external_id: sget(r, "external_id"),
                title: sget(r, "title"),
                description: sget(r, "description"),
                category: sget(r, "category"),
                offer_url: sget(r, "offer_url"),
                source_url: sget(r, "source_url"),
                posted_at: get(r, "posted_at"),
                first_seen_at: sget(r, "first_seen_at"),
                last_seen_at: sget(r, "last_seen_at"),
                is_student: r
                    .try_get::<Option<i64>, _>("is_student")
                    .unwrap_or(Some(0))
                    .unwrap_or(0)
                    != 0,
            })
            .collect())
    }
}

fn sget(row: &sqlx::sqlite::SqliteRow, col: &str) -> String {
    row.try_get::<String, _>(col).unwrap_or_default()
}

fn get(row: &sqlx::sqlite::SqliteRow, col: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(col).unwrap_or(None)
}

/// A row id. Separate from the opportunity id namespace so a perk id can never
/// collide with an opportunity id.
fn uuid_like() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;
    use crate::repo_learning::SqliteSkillRepo;
    use crate::repo_opportunity::SqliteOpportunityRepo;

    async fn sources() -> SqliteSourceRepo {
        SqliteSourceRepo::new(open_in_memory().await.expect("db"))
    }

    async fn jobs() -> SqliteJobRepo {
        SqliteJobRepo::new(open_in_memory().await.expect("db"))
    }

    async fn reminders() -> SqliteReminderRepo {
        SqliteReminderRepo::new(open_in_memory().await.expect("db"))
    }

    async fn audit() -> SqliteAuditRepo {
        SqliteAuditRepo::new(open_in_memory().await.expect("db"))
    }

    async fn rejects() -> SqliteRejectRepo {
        SqliteRejectRepo::new(open_in_memory().await.expect("db"))
    }

    async fn deliveries() -> SqliteDeliveryRepo {
        SqliteDeliveryRepo::new(open_in_memory().await.expect("db"))
    }

    fn source(name: &str) -> Source {
        Source {
            id: SourceId::new(),
            r#type: SourceType::Rss,
            name: name.into(),
            enabled: true,
            schedule: "0 */6 * * *".into(),
            config: serde_json::json!({"url": "https://example.com/feed"}),
            last_run_at: None,
            last_success_at: None,
            last_error: None,
            consecutive_failures: 0,
            health: SourceHealth::Ok,
        }
    }

    #[tokio::test]
    async fn sources_round_trip() {
        let r = sources().await;
        let s = source("ctftime");
        r.upsert(&s).await.expect("upsert");

        let back = r.get(s.id).await.expect("get");
        assert_eq!(back.name, "ctftime");
        assert_eq!(back.config["url"], "https://example.com/feed");
        // Health is derived from the source's own bookkeeping on read, so it
        // reflects "enabled but never synced" rather than the caller's field.
        assert_eq!(back.health, SourceHealth::Stale);
    }

    #[tokio::test]
    async fn health_degrades_with_consecutive_failures() {
        let r = sources().await;
        let s = source("flaky");
        r.upsert(&s).await.expect("upsert");

        // Never run: enabled but no data yet, so `stale` rather than `degraded`.
        assert_eq!(r.get(s.id).await.expect("get").health, SourceHealth::Stale);

        r.record_run(s.id, Err("timeout".into()))
            .await
            .expect("fail");
        let after_one = r.get(s.id).await.expect("get");
        assert_eq!(after_one.consecutive_failures, 1);
        assert_eq!(after_one.health, SourceHealth::Degraded);
        assert_eq!(after_one.last_error.as_deref(), Some("timeout"));

        // A job attempt that will be retried records its error without being
        // charged: five retries inside one outage must not read as five
        // failed runs.
        for _ in 0..5 {
            r.record_attempt_error(s.id, "timeout")
                .await
                .expect("attempt");
        }
        let after_attempts = r.get(s.id).await.expect("get");
        assert_eq!(after_attempts.consecutive_failures, 1);
        assert!(after_attempts.enabled);
        assert_eq!(after_attempts.last_error.as_deref(), Some("timeout"));

        // A success resets the counter; otherwise one bad day poisons the source
        // forever.
        r.record_run(s.id, Ok(())).await.expect("ok");
        let after_ok = r.get(s.id).await.expect("get");
        assert_eq!(after_ok.consecutive_failures, 0);
        assert_eq!(after_ok.health, SourceHealth::Ok);
        assert!(after_ok.last_error.is_none());
    }

    #[tokio::test]
    async fn a_source_is_auto_disabled_after_repeated_failures() {
        let pool = open_in_memory().await.expect("db");
        let r = SqliteSourceRepo::with_failure_threshold(pool, 3);
        let s = source("broken");
        r.upsert(&s).await.expect("upsert");

        for _ in 0..3 {
            r.record_run(s.id, Err("nope".into())).await.expect("fail");
        }

        let after = r.get(s.id).await.expect("get");
        assert!(
            !after.enabled,
            "auto-disabled so it stops costing a request per tick"
        );
        // Reports the FAULT, not a bland "disabled". Auto-disable is a consequence of
        // the failures, so collapsing the two meant the Pipeline screen's Failing
        // counter read 0 for a source that had in fact stopped working -- the outage
        // was invisible precisely when it mattered.
        assert_eq!(
            after.health,
            SourceHealth::Failing,
            "an auto-disabled source must still report why"
        );
        // Still present, with the reason, so the UI can explain the silence.
        assert_eq!(r.list().await.expect("list").len(), 1);
        assert_eq!(after.last_error.as_deref(), Some("nope"));
    }

    #[tokio::test]
    async fn patching_a_source_validates_the_schedule() {
        let r = sources().await;
        let s = source("ctftime");
        r.upsert(&s).await.expect("upsert");

        assert!(r
            .patch(
                s.id,
                &SourcePatch {
                    schedule: Some("nonsense".into()),
                    ..Default::default()
                }
            )
            .await
            .is_err());

        let ok = r
            .patch(
                s.id,
                &SourcePatch {
                    enabled: Some(false),
                    schedule: Some("0 0 * * *".into()),
                    config: None,
                },
            )
            .await
            .expect("patch");
        assert!(!ok.enabled);
        assert_eq!(ok.schedule, "0 0 * * *");
    }

    #[tokio::test]
    async fn jobs_survive_and_are_claimed_once() {
        let r = jobs().await;
        let past = Utc::now() - Duration::minutes(5);
        r.enqueue_at(JobKind::Sync, serde_json::json!({"source": "gh"}), past)
            .await
            .expect("enqueue");

        // Two workers race; the claim must hand the job to exactly one.
        let a = r.claim(10, Utc::now()).await.expect("claim a");
        let b = r.claim(10, Utc::now()).await.expect("claim b");
        assert_eq!(a.len(), 1);
        assert!(b.is_empty(), "a claimed job is not handed out twice");
        assert_eq!(a[0].state, JobState::Running);
        assert_eq!(a[0].attempts, 1);
    }

    #[tokio::test]
    async fn a_job_scheduled_for_the_future_is_not_claimed() {
        let r = jobs().await;
        r.enqueue_at(
            JobKind::Sync,
            serde_json::json!({}),
            Utc::now() + Duration::hours(1),
        )
        .await
        .expect("enqueue");
        assert!(r.claim(10, Utc::now()).await.expect("claim").is_empty());
    }

    #[tokio::test]
    async fn claiming_is_ordered_by_run_time() {
        let r = jobs().await;
        let now = Utc::now();
        r.enqueue_at(
            JobKind::Sync,
            serde_json::json!({"n": 2}),
            now - Duration::minutes(1),
        )
        .await
        .expect("late");
        r.enqueue_at(
            JobKind::Sync,
            serde_json::json!({"n": 1}),
            now - Duration::minutes(10),
        )
        .await
        .expect("early");

        let claimed = r.claim(10, now).await.expect("claim");
        assert_eq!(claimed[0].payload["n"], 1, "oldest due job runs first");
    }

    #[tokio::test]
    async fn stale_locks_are_recovered() {
        // The crash-recovery path: a worker killed mid-sync must not leave a job
        // stuck in `running` forever.
        let r = jobs().await;
        r.enqueue_at(
            JobKind::Sync,
            serde_json::json!({}),
            Utc::now() - Duration::minutes(1),
        )
        .await
        .expect("enqueue");
        let claimed = r.claim(1, Utc::now()).await.expect("claim");
        assert_eq!(claimed.len(), 1);

        // Nothing to recover while the lock is fresh.
        assert_eq!(r.recover_stale(Utc::now()).await.expect("recover"), 0);

        // Simulate the lock ageing out.
        let recovered = r
            .recover_stale(Utc::now() + lock_stale_after() + Duration::seconds(1))
            .await
            .expect("recover");
        assert_eq!(recovered, 1);
        assert!(r.claim(1, Utc::now()).await.expect("claim").len() == 1);
    }

    #[tokio::test]
    async fn job_history_is_pruned_by_age() {
        let r = jobs().await;
        r.enqueue_at(JobKind::Sync, serde_json::json!({}), Utc::now())
            .await
            .expect("enqueue");
        let claimed = r.claim(1, Utc::now()).await.expect("claim");
        r.complete(claimed[0].id, Ok(())).await.expect("complete");

        assert_eq!(
            r.prune_before(Utc::now() - Duration::days(31))
                .await
                .expect("prune"),
            0
        );
        assert_eq!(
            r.prune_before(Utc::now() + Duration::days(1))
                .await
                .expect("prune"),
            1
        );
    }

    #[tokio::test]
    async fn queue_depth_is_reported() {
        let r = jobs().await;
        for _ in 0..3 {
            r.enqueue_at(JobKind::Sync, serde_json::json!({}), Utc::now())
                .await
                .expect("enqueue");
        }
        assert_eq!(r.depth().await.expect("depth"), 3);
        r.claim(10, Utc::now()).await.expect("claim");
        assert_eq!(
            r.depth().await.expect("depth"),
            0,
            "claimed jobs leave the queue"
        );
    }

    #[tokio::test]
    async fn reminder_generation_is_idempotent() {
        // The property that stops a restart from stacking duplicate reminders.
        let r = reminders().await;
        let key = SqliteReminderRepo::dedupe_key(
            ReminderTargetType::Opportunity,
            "opp-1",
            "7d",
            "2026-12-01T00:00:00Z",
        );
        let make = || Reminder {
            id: ReminderId::new(),
            target_type: ReminderTargetType::Opportunity,
            target_id: "opp-1".into(),
            due_at: "2026-11-24T00:00:00Z".into(),
            channel: Channel::Telegram,
            status: ReminderStatus::Queued,
            attempts: 0,
            last_error: None,
            dedupe_key: key.clone(),
            created_at: now_wire(),
            updated_at: now_wire(),
        };

        let (first, created_first) = r.create_idempotent(&make()).await.expect("create");
        assert!(created_first);

        let (second, created_second) = r.create_idempotent(&make()).await.expect("create again");
        assert!(!created_second, "the second call must not insert");
        assert_eq!(first.id, second.id);
        assert_eq!(r.list(true).await.expect("list").len(), 1);
    }

    #[tokio::test]
    async fn a_moved_deadline_produces_a_new_reminder() {
        let _r = reminders().await;
        let a = SqliteReminderRepo::dedupe_key(
            ReminderTargetType::Opportunity,
            "opp-1",
            "7d",
            "2026-12-01T00:00:00Z",
        );
        let b = SqliteReminderRepo::dedupe_key(
            ReminderTargetType::Opportunity,
            "opp-1",
            "7d",
            "2026-12-08T00:00:00Z",
        );
        assert_ne!(a, b, "a shifted deadline is a different reminder");
    }

    #[tokio::test]
    async fn failed_attempts_are_counted_and_capped() {
        let r = reminders().await;
        let (rem, _) = r
            .create_idempotent(&Reminder {
                id: ReminderId::new(),
                target_type: ReminderTargetType::Opportunity,
                target_id: "opp-1".into(),
                due_at: "2026-10-01T00:00:00Z".into(),
                channel: Channel::Email,
                status: ReminderStatus::Queued,
                attempts: 0,
                last_error: None,
                dedupe_key: "k".into(),
                created_at: now_wire(),
                updated_at: now_wire(),
            })
            .await
            .expect("create");

        let after_one = r
            .record_attempt(rem.id, "smtp down", 3)
            .await
            .expect("attempt");
        assert_eq!(after_one.attempts, 1);
        assert_eq!(after_one.status, ReminderStatus::Queued, "still retried");

        r.record_attempt(rem.id, "smtp down", 3)
            .await
            .expect("attempt");
        let after_three = r
            .record_attempt(rem.id, "smtp down", 3)
            .await
            .expect("attempt");
        assert_eq!(after_three.attempts, 3);
        assert_eq!(
            after_three.status,
            ReminderStatus::Failed,
            "stops retrying once the cap is reached"
        );
    }

    #[tokio::test]
    async fn due_reminders_exclude_terminal_ones() {
        let r = reminders().await;
        let mk = |key: &str, due: &str| Reminder {
            id: ReminderId::new(),
            target_type: ReminderTargetType::Opportunity,
            target_id: "opp".into(),
            due_at: due.into(),
            channel: Channel::Telegram,
            status: ReminderStatus::Queued,
            attempts: 0,
            last_error: None,
            dedupe_key: key.into(),
            created_at: now_wire(),
            updated_at: now_wire(),
        };
        let (a, _) = r
            .create_idempotent(&mk("a", "2020-01-01T00:00:00Z"))
            .await
            .expect("a");
        r.create_idempotent(&mk("b", "2030-01-01T00:00:00Z"))
            .await
            .expect("b");

        let due = r.due(Utc::now(), 10).await.expect("due");
        assert_eq!(due.len(), 1, "only the past-due reminder");
        assert_eq!(due[0].id, a.id);
    }

    #[tokio::test]
    async fn due_channel_does_not_let_in_app_rows_starve_email() {
        let r = reminders().await;
        let mk = |key: &str, channel: Channel| Reminder {
            id: ReminderId::new(),
            target_type: ReminderTargetType::Goal,
            target_id: "goal".into(),
            due_at: "2020-01-01T00:00:00Z".into(),
            channel,
            status: ReminderStatus::Queued,
            attempts: 0,
            last_error: None,
            dedupe_key: key.into(),
            created_at: now_wire(),
            updated_at: now_wire(),
        };
        r.create_idempotent(&mk("a", Channel::InApp))
            .await
            .expect("in-app");
        let email = r
            .create_idempotent(&mk("b", Channel::Email))
            .await
            .expect("email");

        let due_in_app = r
            .due_channel(Utc::now(), Channel::InApp, 10)
            .await
            .expect("due in-app");
        assert_eq!(due_in_app.len(), 1);
        let due_email = r
            .due_channel(Utc::now(), Channel::Email, 10)
            .await
            .expect("due email");
        assert_eq!(due_email.len(), 1);
        assert_eq!(due_email[0].id, email.0.id);
    }

    #[tokio::test]
    async fn audit_records_actor_and_diff() {
        let r = audit().await;
        r.record(
            &Actor::User,
            "update",
            "skill",
            "skill-1",
            Some(serde_json::json!({"level": {"from": 1, "to": 2}})),
        )
        .await
        .expect("record");
        r.record(
            &Actor::System("sync:github".into()),
            "create",
            "opportunity",
            "opp-1",
            None,
        )
        .await
        .expect("record");

        let rows = r.recent(10).await.expect("recent");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].action, "create", "newest first");
        assert_eq!(rows[0].actor, "system:sync:github");
        assert_eq!(rows[1].actor, "user");
        assert_eq!(rows[1].diff.clone().expect("diff")["level"]["to"], 2);
    }

    #[tokio::test]
    async fn rejects_keep_the_reason_and_the_raw_payload() {
        let r = rejects().await;
        let sid = SourceId::new();
        r.record(
            sid,
            RejectReason::UnparseableDate,
            Some("could not parse 'soonish'"),
            &serde_json::json!({"title": "Mystery event", "deadline": "soonish"}),
        )
        .await
        .expect("record");

        let rows = r.list(Some(sid), 10).await.expect("list");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].reason, RejectReason::UnparseableDate);
        assert_eq!(rows[0].raw["title"], "Mystery event");

        let counts = r.counts_by_reason().await.expect("counts");
        assert_eq!(counts[0], (RejectReason::UnparseableDate, 1));
    }

    #[tokio::test]
    async fn duplicate_payloads_are_suppressed_inside_the_window() {
        // F-61: without this, an unchanged digest is resent on every tick.
        let r = deliveries().await;
        let hash = "abc123";
        let now = Utc::now();

        assert!(!r
            .recently_delivered(hash, Duration::seconds(3600), now)
            .await
            .expect("check"));
        r.record(
            Channel::Telegram,
            "daily_digest",
            hash,
            DeliveryStatus::Sent,
            None,
        )
        .await
        .expect("record");
        assert!(r
            .recently_delivered(hash, Duration::seconds(3600), now)
            .await
            .expect("check"));

        // Outside the window it is sent again.
        assert!(!r
            .recently_delivered(hash, Duration::seconds(1), now + Duration::seconds(120))
            .await
            .expect("check"));
    }

    #[tokio::test]
    async fn a_failed_delivery_does_not_suppress_a_resend() {
        let r = deliveries().await;
        let hash = "h";
        r.record(
            Channel::Email,
            "digest",
            hash,
            DeliveryStatus::Failed,
            Some("smtp down"),
        )
        .await
        .expect("record");
        assert!(
            !r.recently_delivered(hash, Duration::seconds(3600), Utc::now())
                .await
                .expect("check"),
            "a failure must leave the next attempt allowed"
        );
    }

    #[tokio::test]
    async fn opportunity_retention_prunes_only_archived_rows() {
        let pool = open_in_memory().await.expect("db");
        let r = SqliteOpportunityRepo::new(pool.clone());
        let mk = |title: &str, url: &str, deadline: Option<&str>, status: OpportunityStatus| {
            Opportunity {
                id: OpportunityId::new(),
                r#type: OpportunityType::Internship,
                title: title.into(),
                organizer: "Acme".into(),
                url: url.into(),
                canonical_url: place_me_core::urls::canonicalize(url),
                deadline_at: deadline.map(str::to_string),
                starts_at: None,
                ends_at: None,
                location: None,
                remote: false,
                prize: None,
                eligibility: None,
                skills: vec![],
                source_id: SourceId::new(),
                external_id: None,
                status,
                relevance_score: None,
                verified: Verified::Unverified,
                first_seen_at: now_wire(),
                posted_at: None,
                country: None,
                last_seen_at: "2020-01-01T00:00:00Z".into(),
                raw: None,
            }
        };
        r.upsert_batch(&[
            mk(
                "Old archived",
                "https://a.com/1",
                None,
                OpportunityStatus::Archived,
            ),
            mk(
                "Live",
                "https://a.com/2",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");

        let removed = r.prune_archived_before(Utc::now()).await.expect("prune");
        assert_eq!(removed, 1, "only the archived row is prunable");
        assert_eq!(r.live(Utc::now(), 10).await.expect("live").len(), 1);
    }

    #[tokio::test]
    async fn skills_survive_a_repository_round_trip() {
        let pool = open_in_memory().await.expect("db");
        let r = SqliteSkillRepo::new(pool);
        let s = r
            .create(&SkillInput {
                name: "Kubernetes".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: Some(3),
                target_date: Some("2026-12-31".into()),
                notes: None,
                source: SkillSource::Github,
            })
            .await
            .expect("create");

        let back = place_me_core::traits::SkillRepo::get(&r, s.id)
            .await
            .expect("get");
        assert_eq!(back.name, "Kubernetes");
        assert_eq!(back.source, SkillSource::Github);
        assert_eq!(back.target_date.as_deref(), Some("2026-12-31"));
    }
}

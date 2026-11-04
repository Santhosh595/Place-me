//! The background runner: claims due jobs, runs handlers, records the outcome.
//!
//! Everything below existed before this -- the queue, the retry policy, the
//! handler registry, the stale-job recovery -- but no loop drove it, so
//! `POST /sources/{id}/sync` returned a job id for a job nothing would ever pick
//! up, and `/health` reported a runner that was never attached.
//!
//! One loop does three things on each tick:
//!
//! 1. recover jobs whose worker died, so one crash does not strand a job forever
//! 2. enqueue work that the cron schedules say is due
//! 3. claim and run what is due
//!
//! Order matters. Recovery has to precede claiming, or a job stranded by the
//! previous crash is invisible for one more tick.

use std::sync::Arc;
use std::time::Duration;

use career_os_core::config::{defaults, Config};
use career_os_core::error::Error;
use career_os_core::ids::SourceId;
use career_os_jobs::Disposition;

use career_os_db::repo_ops::{SqliteJobRepo, SqliteSourceRepo};

use crate::service::Db;

/// Lets the server start and stop the runner without depending on this crate.
///
/// `cli` depends on `api`, not the reverse, so the trait lives on the `api` side
/// and is implemented here.
#[async_trait::async_trait]
impl career_os_api::BackgroundRunner for Worker {
    async fn run_until(
        &self,
        shutdown: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>,
    ) {
        let handlers = default_handlers(&self.db, Arc::clone(&self.config));
        if let Err(e) = self.run(handlers, shutdown).await {
            tracing::error!(error = %e, "the worker stopped with an error");
        }
    }
}

/// Drives the queue until the process exits.
pub struct Worker {
    db: Db,
    config: Arc<Config>,
    policy: career_os_jobs::RetryPolicy,
}

impl Worker {
    pub fn new(db: Db, config: Arc<Config>) -> Self {
        Self {
            db,
            config,
            policy: career_os_jobs::RetryPolicy::default(),
        }
    }

    /// Runs until `shutdown` resolves.
    ///
    /// `handlers` is keyed by job kind; a kind with no handler is left queued
    /// rather than failed, because "nobody implemented this yet" is not the job's
    /// fault and burning its attempts would lose it.
    pub async fn run(
        &self,
        handlers: Vec<(
            career_os_core::enums::JobKind,
            Arc<dyn career_os_jobs::Handler>,
        )>,
        shutdown: impl std::future::Future<Output = ()> + Send,
    ) -> Result<(), Error> {
        let jobs = SqliteJobRepo::new(self.db.pool.clone());
        let tick = Duration::from_secs(defaults::JOB_TICK_SECS);

        tracing::info!(interval_secs = tick.as_secs(), "worker started");
        tokio::pin!(shutdown);

        // Work immediately rather than after one full tick. A job enqueued right
        // after startup would otherwise sit idle for 30 seconds, which reads as
        // "the sync did nothing" to anyone watching.
        let mut first_pass = true;

        loop {
            if !first_pass {
                tokio::select! {
                    () = &mut shutdown => {
                        tracing::info!("worker stopping");
                        return Ok(());
                    }
                    _ = tokio::time::sleep(tick) => {}
                }
            }
            first_pass = false;

            let now = chrono::Utc::now();

            // 1. Reclaim jobs whose worker died mid-run.
            match jobs.recover_stale(now).await {
                Ok(n) if n > 0 => tracing::warn!(count = n, "recovered jobs from a dead worker"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "could not recover stale jobs"),
            }

            // 2. Enqueue anything the schedules say is due.
            if let Err(e) = self.enqueue_due(&jobs, now).await {
                tracing::warn!(error = %e, "could not enqueue due work");
            }

            // 3. Deliver email reminders that are due. In-app rows stay queued
            // for the agenda; only the email channel needs an outbound send.
            match crate::reminders::deliver_due(&self.db, &self.config, now).await {
                Ok(n) if n > 0 => tracing::info!(count = n, "delivered due email reminders"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "could not deliver due reminders"),
            }

            // 4. Claim and run.
            let due = match jobs.claim(defaults::JOB_BATCH_SIZE, now).await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(error = %e, "could not claim jobs");
                    continue;
                }
            };

            for job in due {
                let Some((kind, handler)) = handlers.iter().find(|(k, _)| *k == job.kind) else {
                    // Put it back rather than failing it. Failing would consume the
                    // job and record an error the user cannot act on, when the real
                    // situation is simply that the handler does not exist yet.
                    let next = now + chrono::Duration::seconds(defaults::JOB_TICK_SECS as i64);
                    if let Err(e) = jobs
                        .retry_later(job.id, next, "no handler registered for this job kind")
                        .await
                    {
                        tracing::warn!(error = %e, id = %job.id, "could not defer job");
                    }
                    tracing::debug!(kind = ?job.kind, id = %job.id, "no handler registered");
                    continue;
                };

                if self.run_one(&jobs, *kind, handler.as_ref(), &job).await {
                    // The handler signalled a clean shutdown (the server is
                    // stopping); leave the remaining jobs queued.
                    return Ok(());
                }
            }
        }
    }

    /// Runs one job and records the outcome. Returns true if the worker should stop.
    async fn run_one(
        &self,
        jobs: &SqliteJobRepo,
        kind: career_os_core::enums::JobKind,
        handler: &dyn career_os_jobs::Handler,
        job: &career_os_core::models::Job,
    ) -> bool {
        let queued = career_os_jobs::QueuedJob {
            id: job.id,
            kind: job.kind,
            payload: serde_json::from_value(job.payload.clone()).unwrap_or_else(|_| {
                // A payload we cannot read is not worth failing the job over; the
                // handler sees an empty payload and runs for every source, which is
                // what an unreadable payload most likely meant.
                career_os_jobs::JobPayload::global()
            }),
            state: job.state,
            run_at: job.run_at.parse().unwrap_or(chrono::Utc::now()),
            attempts: job.attempts,
            last_error: job.last_error.clone(),
        };

        match handler.run(&queued).await {
            Ok(result) => {
                if let Err(e) = jobs.complete(job.id, Ok(())).await {
                    tracing::warn!(error = %e, id = %job.id, "could not record completion");
                }
                tracing::info!(
                    ?kind, id = %job.id, items = result.total(),
                    "job done: {}", result.summary()
                );
            }
            Err(e) => {
                let message = e.to_string();

                match career_os_jobs::classify(
                    &self.policy,
                    job.id,
                    job.attempts,
                    &Err(e),
                    chrono::Utc::now(),
                ) {
                    Disposition::Retry { at } => {
                        if let Err(err) = jobs.retry_later(job.id, at, &message).await {
                            tracing::warn!(error = %err, id = %job.id, "could not reschedule");
                        }
                        tracing::info!(
                            ?kind, id = %job.id, attempt = job.attempts, "retrying at {at}"
                        );
                    }
                    // Out of attempts, or an error that retrying cannot fix.
                    // Terminal on purpose: recorded so it shows up in the job history
                    // rather than vanishing.
                    Disposition::Failed { .. } => {
                        if let Err(err) = jobs.complete(job.id, Err(message)).await {
                            tracing::warn!(error = %err, id = %job.id, "could not record failure");
                        }
                        tracing::warn!(?kind, id = %job.id, attempt = job.attempts, "failed permanently");
                    }
                    Disposition::Done => unreachable!("the handler returned an error"),
                }
            }
        }

        false
    }

    /// Enqueues jobs for every source whose cron schedule is due.
    async fn enqueue_due(
        &self,
        jobs: &SqliteJobRepo,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<(), Error> {
        let sources = SqliteSourceRepo::new(self.db.pool.clone())
            .list()
            .await
            .map_err(|e| Error::Internal(e.to_string()))?;

        // The weekly trust re-check is not tied to a source, so it is enqueued here
        // rather than through a source schedule. Keyed on the current ISO week, so
        // exactly one runs per week no matter how many ticks fire in that week --
        // `is_due` alone would re-enqueue on every tick.
        {
            let week = now.format("%G-W%V").to_string();
            let key = format!("trust_recheck:{week}");
            // The unique index only covers queued rows, so a completed job would
            // be enqueued again on every tick. Ask the history, not just the queue.
            match jobs
                .exists_for(career_os_core::enums::JobKind::TrustRecheck, &key)
                .await
            {
                Ok(true) => {}
                Ok(false) => match jobs
                    .enqueue_at_for(
                        career_os_core::enums::JobKind::TrustRecheck,
                        serde_json::json!({ "week": week }),
                        now,
                        key,
                    )
                    .await
                {
                    Ok(id) => tracing::info!(id = %id.0, week, "enqueued weekly trust recheck"),
                    Err(e) => tracing::debug!(error = %e, "trust recheck already queued this week"),
                },
                Err(e) => tracing::warn!(error = %e, "could not check the weekly trust recheck"),
            }
        }

        for source in sources {
            if !source.enabled {
                continue;
            }

            let last_run = source
                .last_run_at
                .as_deref()
                .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok());

            // Exact cron semantics: due when a fire time the schedule actually
            // states has passed since the last run. The previous call passed a
            // slack argument that the callee discarded, so the comment about it
            // protecting against an early re-enqueue described nothing that
            // happened.
            let due = career_os_jobs::is_due(&source.schedule, last_run, now);

            if !due {
                continue;
            }

            let payload = serde_json::to_value(career_os_jobs::JobPayload::source(source.id))
                .unwrap_or_default();

            // Keyed by source, so a source already waiting is not queued again.
            match jobs
                .enqueue_at_for(
                    career_os_core::enums::JobKind::Sync,
                    payload,
                    now,
                    source.id.0.to_string(),
                )
                .await
            {
                Ok(id) => {
                    tracing::info!(source = %source.name, id = %id.0, "enqueued scheduled sync");
                }
                // The queue dedupes on (kind, source) while one is still queued, so
                // a second tick cannot stack duplicates. This arm is that path.
                Err(e) => tracing::debug!(source = %source.name, error = %e, "not enqueued"),
            }
        }

        Ok(())
    }
}

/// Builds the handler set the server runs.
///
/// Only kinds that do real work are registered. The rest stay unregistered rather
/// than being no-ops: a job that does nothing but reports success is worse than one
/// that stays queued and visible.
pub fn default_handlers(
    db: &Db,
    config: Arc<Config>,
) -> Vec<(
    career_os_core::enums::JobKind,
    Arc<dyn career_os_jobs::Handler>,
)> {
    vec![
        (
            career_os_core::enums::JobKind::Sync,
            Arc::new(SyncHandler {
                db: Db {
                    pool: db.pool.clone(),
                    path: db.path.clone(),
                },
                config: config.clone(),
            }),
        ),
        (
            career_os_core::enums::JobKind::TrustRecheck,
            Arc::new(TrustRecheckHandler {
                db: Db {
                    pool: db.pool.clone(),
                    path: db.path.clone(),
                },
            }),
        ),
        (
            career_os_core::enums::JobKind::PrepareApplication,
            Arc::new(PrepareApplicationHandler {
                db: Db {
                    pool: db.pool.clone(),
                    path: db.path.clone(),
                },
                config: config.clone(),
            }),
        ),
    ]
}

/// Fills one application form in the shared local browser and leaves it for the
/// reader to finish. It never clicks submit.
pub struct PrepareApplicationHandler {
    db: Db,
    config: Arc<Config>,
}

#[async_trait::async_trait]
impl career_os_jobs::Handler for PrepareApplicationHandler {
    fn handles(&self, kind: career_os_core::enums::JobKind) -> bool {
        kind == career_os_core::enums::JobKind::PrepareApplication
    }

    async fn run(
        &self,
        job: &career_os_jobs::QueuedJob,
    ) -> Result<career_os_jobs::JobResult, Error> {
        let application_id =
            job.payload.application_id.as_deref().ok_or_else(|| {
                Error::validation("job", "applicationId", "missing application id")
            })?;
        let site = job
            .payload
            .site
            .as_deref()
            .ok_or_else(|| Error::validation("job", "site", "missing site"))?;
        let state = career_os_api::AppState::new(self.config.clone(), self.db.pool.clone());
        let input = career_os_api::routes_browser::PrepareInput {
            application_id: application_id.to_string(),
            site: site.to_string(),
            url: job.payload.url.clone(),
            include_phone: job.payload.include_phone,
        };
        let value = career_os_api::routes_browser::prepare_draft(&state, input)
            .await
            .map_err(|error| error.into_inner())?;
        let draft = value
            .get("draft")
            .and_then(|draft| draft.get("ref"))
            .and_then(|reference| reference.as_str())
            .unwrap_or(application_id);
        tracing::info!(
            application = application_id,
            draft = draft,
            "prepared application"
        );
        Ok(career_os_jobs::JobResult::default())
    }
}

/// Re-analyses stale trust verdicts and moves items in and out of quarantine.
pub struct TrustRecheckHandler {
    db: Db,
}

#[async_trait::async_trait]
impl career_os_jobs::Handler for TrustRecheckHandler {
    fn handles(&self, kind: career_os_core::enums::JobKind) -> bool {
        kind == career_os_core::enums::JobKind::TrustRecheck
    }

    async fn run(
        &self,
        _job: &career_os_jobs::QueuedJob,
    ) -> Result<career_os_jobs::JobResult, Error> {
        let repo = career_os_db::repo_trust::TrustRepo::new(self.db.pool.clone());
        let cache = career_os_trust::DomainCache::new();
        let reputation = career_os_trust::ReputationProviders::from_env();
        let out = career_os_db::repo_trust::run_recheck(
            &repo,
            &career_os_db::repo_trust::TrustNetwork {
                cache: &cache,
                reputation: &reputation,
            },
            &career_os_db::repo_trust::RecheckSweep {
                now: chrono::Utc::now(),
                max_age_days: RECHECK_AGE_DAYS,
                limit: RECHECK_BATCH,
            },
        )
        .await
        .map_err(|e| Error::Internal(format!("trust recheck failed: {e}")))?;

        if out.checked > 0 {
            tracing::info!(
                checked = out.checked,
                quarantined = out.moved_to_quarantine,
                released = out.released,
                "weekly trust recheck"
            );
        }
        // Re-checking nothing is a success, not a failure: a fresh database has no
        // verdicts, and a job that failed on every quiet week would burn its
        // attempts and alert the operator about nothing.
        Ok(career_os_jobs::JobResult::default())
    }
}

/// How stale a verdict must be before the weekly job revisits it.
const RECHECK_AGE_DAYS: i64 = 7;
/// Ceiling per sweep, so a large corpus cannot turn a weekly job into a flood.
const RECHECK_BATCH: i64 = 200;

/// Runs one source sync as a queued job.
pub struct SyncHandler {
    db: Db,
    config: Arc<Config>,
}

#[async_trait::async_trait]
impl career_os_jobs::Handler for SyncHandler {
    fn handles(&self, kind: career_os_core::enums::JobKind) -> bool {
        kind == career_os_core::enums::JobKind::Sync
    }

    async fn run(
        &self,
        job: &career_os_jobs::QueuedJob,
    ) -> Result<career_os_jobs::JobResult, Error> {
        // A global sync runs every enabled source, which is what the manual
        // endpoint enqueues when no source is named.
        let sources: Vec<SourceId> = match job.payload.parses() {
            Some(id) => vec![id],
            None => SqliteSourceRepo::new(self.db.pool.clone())
                .list()
                .await
                .map_err(|e| Error::Internal(e.to_string()))?
                .into_iter()
                .filter(|s| s.enabled)
                .map(|s| s.id)
                .collect(),
        };

        if sources.is_empty() {
            // Nothing to do is a success: a scheduled run on a database with no
            // enabled sources is a no-op, not a failure to retry.
            return Ok(career_os_jobs::JobResult::default());
        }

        let mut result = career_os_jobs::JobResult::default();
        let mut last_error = None;

        for id in sources {
            match crate::sync::sync_source(&self.db, &self.config, id).await {
                Ok(report) => {
                    if let Some(e) = report.error {
                        // One bad source should not abandon the rest, but the job as a
                        // whole still has to report failure so it is retried.
                        last_error = Some(e);
                    }
                    result.accepted += report.accepted;
                    result.duplicates += report.merged;
                    result.rejected += report.rejected;
                }
                Err(e) => last_error = Some(e.to_string()),
            }
        }

        match last_error {
            Some(e) => Err(Error::Internal(e)),
            None => Ok(result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use career_os_jobs::Handler;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn db() -> Db {
        Db::open_in_memory().await.expect("db")
    }

    struct CountingHandler {
        runs: Arc<AtomicUsize>,
        fail: bool,
    }

    impl CountingHandler {
        fn new(fail: bool) -> Self {
            Self {
                runs: Arc::new(AtomicUsize::new(0)),
                fail,
            }
        }
    }

    #[async_trait::async_trait]
    impl career_os_jobs::Handler for CountingHandler {
        fn handles(&self, kind: career_os_core::enums::JobKind) -> bool {
            kind == career_os_core::enums::JobKind::Sync
        }

        async fn run(
            &self,
            _job: &career_os_jobs::QueuedJob,
        ) -> Result<career_os_jobs::JobResult, Error> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(Error::Internal("upstream is down".into()));
            }
            Ok(career_os_jobs::JobResult {
                accepted: 2,
                duplicates: 1,
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn the_worker_stops_when_asked() {
        // A runner that cannot drain is a runner that gets SIGKILLed.
        let d = db().await;
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let worker = Arc::new(Worker::new(d, Arc::new(Config::default())));

        let handle = tokio::spawn(async move {
            worker
                .run(vec![], async {
                    let _ = rx.await;
                })
                .await
        });

        tokio::time::sleep(Duration::from_millis(50)).await;
        let _ = tx.send(());

        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("must not hang")
            .expect("join")
            .expect("clean exit");
    }

    #[tokio::test]
    async fn a_job_with_no_handler_is_released_not_failed() {
        // "Nobody implemented this yet" is not the job's fault. Failing it would
        // burn its attempts and lose it.
        let d = db().await;
        let jobs = SqliteJobRepo::new(d.pool.clone());
        let id = jobs
            .enqueue_at(
                career_os_core::enums::JobKind::Prune,
                serde_json::json!({}),
                chrono::Utc::now(),
            )
            .await
            .expect("enqueue");

        let worker = Arc::new(Worker::new(d, Arc::new(Config::default())));
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let w = Arc::clone(&worker);
        tokio::spawn(async move {
            w.run(vec![], async {
                let _ = rx.await;
            })
            .await
        });

        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = tx.send(());

        let listed = jobs.list(50).await.expect("list");
        let job = listed.iter().find(|j| j.id == id).expect("job present");
        assert_ne!(
            job.state,
            career_os_core::enums::JobState::Failed,
            "an unhandled job must not be marked failed"
        );
    }

    #[tokio::test]
    async fn a_due_source_is_enqueued_once_not_once_per_tick() {
        // Without marking the source as enqueued, every tick sees the same schedule
        // as due and enqueues it again, forever.
        let d = db().await;
        SqliteSourceRepo::new(d.pool.clone())
            .upsert(&career_os_core::models::Source {
                id: SourceId::new(),
                r#type: career_os_core::enums::SourceType::Import,
                name: "always due".into(),
                enabled: true,
                // A schedule that is due every minute.
                schedule: "* * * * *".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: career_os_core::enums::SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        let jobs = SqliteJobRepo::new(d.pool.clone());
        let worker = Worker::new(d, Arc::new(Config::default()));

        for _ in 0..3 {
            worker
                .enqueue_due(&jobs, chrono::Utc::now())
                .await
                .expect("enqueue");
        }

        let sync_jobs = jobs
            .list(100)
            .await
            .expect("list")
            .into_iter()
            .filter(|j| j.kind == career_os_core::enums::JobKind::Sync)
            .count();

        assert_eq!(
            sync_jobs, 1,
            "three ticks must not enqueue the same source three times"
        );
    }

    #[tokio::test]
    async fn a_disabled_source_is_never_enqueued() {
        let d = db().await;
        SqliteSourceRepo::new(d.pool.clone())
            .upsert(&career_os_core::models::Source {
                id: SourceId::new(),
                r#type: career_os_core::enums::SourceType::Import,
                name: "paused".into(),
                enabled: false,
                schedule: "* * * * *".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: career_os_core::enums::SourceHealth::Disabled,
            })
            .await
            .expect("upsert");

        let jobs = SqliteJobRepo::new(d.pool.clone());
        let worker = Worker::new(d, Arc::new(Config::default()));
        worker
            .enqueue_due(&jobs, chrono::Utc::now())
            .await
            .expect("enqueue");

        // The weekly trust re-check is deliberately not tied to a source, so it is
        // enqueued even with every source paused. What this test cares about is that
        // no SYNC job appears -- asserting the queue is empty would be asserting that
        // the trust re-check does not exist.
        let listed = jobs.list(100).await.expect("list");
        assert!(
            !listed
                .iter()
                .any(|j| j.kind == career_os_core::enums::JobKind::Sync),
            "a disabled source must never enqueue a sync, got {listed:?}"
        );
    }

    #[tokio::test]
    async fn the_weekly_trust_recheck_is_enqueued_once_after_it_finishes() {
        let d = db().await;
        let jobs = SqliteJobRepo::new(d.pool.clone());
        let worker = Worker::new(d, Arc::new(Config::default()));
        let now = chrono::Utc::now();

        worker.enqueue_due(&jobs, now).await.expect("first enqueue");
        let first = jobs.list(100).await.expect("list");
        let recheck = first
            .iter()
            .find(|job| job.kind == career_os_core::enums::JobKind::TrustRecheck)
            .expect("weekly recheck");
        jobs.complete(recheck.id, Ok(()))
            .await
            .expect("complete recheck");

        worker
            .enqueue_due(&jobs, now)
            .await
            .expect("second enqueue");
        let second = jobs.list(100).await.expect("list");
        let count = second
            .iter()
            .filter(|job| job.kind == career_os_core::enums::JobKind::TrustRecheck)
            .count();
        assert_eq!(
            count, 1,
            "a finished weekly recheck must not be enqueued again on the next tick"
        );
    }

    #[tokio::test]
    async fn a_global_sync_with_no_enabled_sources_succeeds_as_a_no_op() {
        // A scheduled run on a database with nothing enabled is a no-op, not a
        // failure to retry forever.
        let d = db().await;
        let handler = SyncHandler {
            db: d,
            config: Arc::new(Config::default()),
        };
        let job = career_os_jobs::QueuedJob {
            id: career_os_core::ids::JobId::new(),
            kind: career_os_core::enums::JobKind::Sync,
            payload: career_os_jobs::JobPayload::global(),
            state: career_os_core::enums::JobState::Running,
            run_at: chrono::Utc::now(),
            attempts: 0,
            last_error: None,
        };

        let result = career_os_jobs::Handler::run(&handler, &job)
            .await
            .expect("must not error");
        assert!(result.is_empty());
    }

    /// The point of the whole runner: a queued job reaches a handler and the
    /// outcome is recorded. Everything else in the loop is bookkeeping.
    #[tokio::test]
    async fn a_queued_job_reaches_its_handler_and_is_recorded_done() {
        let d = db().await;
        let jobs = SqliteJobRepo::new(d.pool.clone());
        let id = jobs
            .enqueue_at(
                career_os_core::enums::JobKind::Sync,
                serde_json::json!({}),
                chrono::Utc::now(),
            )
            .await
            .expect("enqueue");

        let handler = Arc::new(CountingHandler::new(false));
        let worker = Worker::new(d, Arc::new(Config::default()));

        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let w = Arc::new(worker);
        let h: Arc<dyn career_os_jobs::Handler> = Arc::clone(&handler) as Arc<_>;
        let task = tokio::spawn(async move {
            w.run(vec![(career_os_core::enums::JobKind::Sync, h)], async {
                let _ = rx.await;
            })
            .await
        });

        // One tick is 30s, but the first pass runs immediately.
        for _ in 0..40 {
            if handler.runs.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = tx.send(());
        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;

        assert_eq!(
            handler.runs.load(Ordering::SeqCst),
            1,
            "the claimed job should reach the handler exactly once"
        );

        // Find our job by id rather than by position: the weekly trust re-check is
        // also enqueued on the first tick, so `listed[0]` is no longer this job.
        let listed = jobs.list(50).await.expect("list");
        let mine = listed
            .iter()
            .find(|j| j.id == id)
            .unwrap_or_else(|| panic!("job {id} missing from {listed:?}"));
        assert_eq!(mine.state, career_os_core::enums::JobState::Done);
        assert!(mine.last_error.is_none());
    }

    /// A failing handler must not be marked done, and must be rescheduled rather
    /// than lost.
    #[tokio::test]
    async fn a_failing_job_is_rescheduled_not_completed() {
        let d = db().await;
        let jobs = SqliteJobRepo::new(d.pool.clone());
        jobs.enqueue_at(
            career_os_core::enums::JobKind::Sync,
            serde_json::json!({}),
            chrono::Utc::now(),
        )
        .await
        .expect("enqueue");

        let handler = Arc::new(CountingHandler::new(true));
        let w = Arc::new(Worker::new(d, Arc::new(Config::default())));
        let h: Arc<dyn career_os_jobs::Handler> = Arc::clone(&handler) as Arc<_>;

        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            w.run(vec![(career_os_core::enums::JobKind::Sync, h)], async {
                let _ = rx.await;
            })
            .await
        });

        for _ in 0..40 {
            if handler.runs.load(Ordering::SeqCst) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = tx.send(());
        let _ = tokio::time::timeout(Duration::from_secs(5), task).await;

        let listed = jobs.list(50).await.expect("list");
        assert_ne!(
            listed[0].state,
            career_os_core::enums::JobState::Done,
            "a failed job must not be recorded as done"
        );
        assert!(
            listed[0].last_error.is_some(),
            "the failure must be recorded so it is visible in the job history"
        );
    }

    #[tokio::test]
    async fn prepare_handler_refuses_a_payload_without_an_application() {
        let handler = PrepareApplicationHandler {
            db: db().await,
            config: Arc::new(Config::default()),
        };
        let job = career_os_jobs::QueuedJob {
            id: career_os_core::ids::JobId::new(),
            kind: career_os_core::enums::JobKind::PrepareApplication,
            payload: career_os_jobs::JobPayload::global(),
            state: career_os_core::enums::JobState::Running,
            run_at: chrono::Utc::now(),
            attempts: 1,
            last_error: None,
        };
        let error = handler.run(&job).await.expect_err("missing application id");
        assert!(
            matches!(error, Error::Validation { .. }),
            "a malformed queue payload must fail permanently, got {error:?}"
        );
    }

    #[tokio::test]
    async fn only_kinds_with_real_work_have_a_handler_by_default() {
        // Registering the remaining kinds as no-ops would report success for work
        // that never happened. `Sync`, `TrustRecheck` and `PrepareApplication` do
        // real work; `notify`, `verify_links`, `digest` and `prune` still do not,
        // and stay unregistered.
        let d = db().await;
        let handlers = default_handlers(&d, Arc::new(Config::default()));

        let kinds: Vec<career_os_core::enums::JobKind> = handlers.iter().map(|(k, _)| *k).collect();
        assert!(kinds.contains(&career_os_core::enums::JobKind::Sync));
        assert!(kinds.contains(&career_os_core::enums::JobKind::TrustRecheck));
        assert!(kinds.contains(&career_os_core::enums::JobKind::PrepareApplication));
        assert_eq!(
            handlers.len(),
            3,
            "only kinds with real handlers should be registered, got {kinds:?}"
        );
        for unhandled in [
            career_os_core::enums::JobKind::Notify,
            career_os_core::enums::JobKind::VerifyLinks,
            career_os_core::enums::JobKind::Digest,
            career_os_core::enums::JobKind::Prune,
        ] {
            assert!(
                !kinds.contains(&unhandled),
                "{unhandled:?} has no handler and must stay unregistered"
            );
        }
    }
}

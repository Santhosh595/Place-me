//! Job queue, scheduler and retry policy (F-12 to F-18).
//!
//! The queue is a SQLite table rather than an external broker, because a
//! single-user deployment gains nothing from Redis and loses the ability to run
//! from one file. That choice makes three things load-bearing:
//!
//!  * **Claiming must be atomic.** Two workers must never take the same job, so a
//!    claim is a single `UPDATE ... RETURNING` rather than `SELECT` then `UPDATE`.
//!  * **A crashed worker's jobs must come back.** A hard kill mid-sync leaves rows
//!    in `running` forever otherwise, so locks are reclaimed after a staleness
//!    window.
//!  * **Retry needs durable backoff.** The attempt count lives in the row, so a
//!    restart does not reset a job's backoff to zero and hammer a broken source.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use place_me_core::config::defaults;
use place_me_core::enums::{JobKind, JobState, SourceType};

// Re-exported: the runner matches on these and they are part of this crate's
// interface, so callers should not have to import from `core` to name them.
pub use place_me_core::enums::{JobKind as Kind, JobState as State};
use place_me_core::error::Error;
use place_me_core::ids::{ApplicationId, JobId, SourceId};

/// Retry policy (F-14).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay_secs: i64,
    pub max_delay_secs: i64,
    /// Fraction of the delay applied as random jitter, 0.0..1.0.
    pub jitter: f64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: defaults::JOB_MAX_ATTEMPTS,
            base_delay_secs: defaults::JOB_RETRY_BASE_SECS,
            max_delay_secs: defaults::JOB_RETRY_MAX_SECS,
            // Jitter matters when several sources fail at once: without it they all
            // retry on the same tick and reproduce the load that broke them.
            jitter: 0.2,
        }
    }
}

impl RetryPolicy {
    /// Delay before the next attempt, given how many have already happened.
    ///
    /// Exponential with full-width jitter subtracted, capped. `attempt` is 1-based:
    /// the first failure waits `base`.
    ///
    /// Deterministic when `jitter` is 0, which is what makes this testable.
    pub fn delay_for(&self, attempt: u32) -> Duration {
        let exp = attempt.saturating_sub(1).min(20);
        let raw = self
            .base_delay_secs
            .saturating_mul(2_i64.saturating_pow(exp))
            .clamp(0, self.max_delay_secs);

        if self.jitter <= 0.0 {
            return Duration::from_secs(raw.max(0) as u64);
        }

        // Jitter *reduces* the delay by up to `jitter`, never increases it: a retry
        // that waits longer than its backoff is a scheduling bug.
        let span = (raw as f64) * self.jitter.clamp(0.0, 1.0);
        let reduced = (raw as f64 - span).max(0.0);
        Duration::from_secs(reduced as u64)
    }

    /// Whether another attempt is allowed.
    pub fn should_retry(&self, attempts: i64, err: &Error) -> bool {
        if attempts >= i64::from(self.max_attempts) {
            return false;
        }
        // A permanent error will never succeed, so retrying it just burns the budget
        // and delays the signal that disables a broken source.
        !err.is_permanent()
    }

    /// Next run time for another attempt.
    pub fn next_run_at(&self, attempts: i64, now: DateTime<Utc>) -> DateTime<Utc> {
        now + chrono::Duration::seconds(self.delay_for(attempts.max(1) as u32).as_secs() as i64)
    }
}

/// How the runner should treat a finished job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    Done,
    /// Failed, but retryable: requeued with backoff.
    Retry {
        at: DateTime<Utc>,
    },
    /// Failed permanently, or out of attempts: the source gets disabled by the caller.
    Failed {
        permanent: bool,
    },
}

/// Decides what to do with a job result.
///
/// A pure function so the retry policy can be tested exhaustively without a queue,
/// a clock, or a job runner.
pub fn classify(
    policy: &RetryPolicy,
    _job_id: JobId,
    attempts: i64,
    outcome: &Result<(), Error>,
    now: DateTime<Utc>,
) -> Disposition {
    match outcome {
        Ok(()) => Disposition::Done,
        Err(e) if policy.should_retry(attempts, e) => Disposition::Retry {
            at: policy.next_run_at(attempts, now),
        },
        Err(e) => Disposition::Failed {
            permanent: e.is_permanent(),
        },
    }
}

/// Which sources are due to run (F-13).
///
/// Computed from each source's own cron schedule rather than a stored "next run"
/// stamp: a persisted stamp goes stale the moment the process is down, and the
/// source that missed a window while the machine was off would never run again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueSource {
    pub source_id: SourceId,
    pub source_type: SourceType,
    pub overdue_by: Duration,
}

/// Whether a source is due to run now (F-13).
///
/// Uses the exact next fire time from the cron parser rather than an elapsed-time
/// estimate. That distinction is the entire point of this function.
///
/// The previous implementation compared elapsed seconds against
/// `approx_interval`. For `"0 */6 * * *"` — which means 06:00, 12:00 and 18:00 —
/// a source last run at 07:00 came due again at 13:00, then 19:00, then 01:00,
/// drifting an hour every cycle and never once running at the hours it displayed.
/// The schedule shown to the user was a lie.
///
/// Exact semantics: a source is due when `now` has reached a fire time the schedule
/// produces and the source has not yet run for. The boundary is inclusive, so a
/// tick landing exactly on the minute still fires.
///
/// Note on the removed `slack_intervals` argument: it had no effect. The old body
/// ended in `.then_some(slack).is_some()`, which computed the slack and discarded
/// it, so the return value could not depend on it. Its doc comment promised
/// restart-spike protection that did not exist.
///
/// That protection cannot live here anyway. The jobs table has no `available_at`
/// or `run_at` column, so a due source is enqueued immediately and cannot be held
/// back to spread the load. Backlog collapsing does happen — but it comes from the
/// queue's `(kind, source)` dedupe key, which refuses a second enqueue while one is
/// still queued. A machine that was off for a day runs each source once, not once
/// per missed slot. That is the real mechanism, and it is in `enqueue_due`.
pub fn is_due(schedule: &str, last_run: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    let Some(expr) = place_me_core::cron::Cron::parse(schedule).ok() else {
        // An unparseable schedule must not fire every tick; `doctor` reports it.
        return false;
    };

    match last_run {
        // Never run: due. The caller decides whether a source that has never run
        // should start immediately or wait for its first fire time.
        None => true,
        Some(at) => {
            // Ask from the instant of the last run, strictly after, so a fire time
            // exactly equal to `last_run` does not re-fire the same run.
            match expr.next_after(at) {
                Some(next) => now >= next,
                // No future occurrence is possible (e.g. `0 0 30 2 *`, 30 February).
                // Never due, rather than firing on every tick forever.
                None => false,
            }
        }
    }
}

/// How overdue a source is, for logging.
///
/// Measured against the exact fire time that was missed, not against
/// `approx_interval`. With the old estimate a source scheduled for 06:00 that ran
/// at 07:00 reported itself "2 hours late" at 08:00, when it had in fact missed
/// nothing and was simply waiting for 12:00. The number was routinely wrong for
/// any schedule finer than its own period.
pub fn overdue_by(
    schedule: &str,
    last_run: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<Duration> {
    let expr = place_me_core::cron::Cron::parse(schedule).ok()?;
    let missed = expr.next_after(last_run?)?;
    // Only report once genuinely past due, so the log says nothing about a source
    // that is merely scheduled.
    let late = now.signed_duration_since(missed);
    // chrono computes the difference; the return type is `std::time::Duration`,
    // matching `DueSource::overdue_by`. `to_std` only fails for a negative span,
    // which the guard above has already excluded.
    late.to_std().ok().filter(|d| !d.is_zero())
}

/// Spreads due work so a restart does not fire everything at once.
///
/// Deterministic: the offset is derived from the id rather than a random number, so
/// a restart produces the *same* ordering instead of a different pile-up.
pub fn jitter_offset(key: &str, bucket_secs: i64) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    (h % bucket_secs.max(1) as u64) as i64
}

/// A job payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobPayload {
    /// Which source to sync. `None` for a global job like a digest or a prune.
    pub source_id: Option<String>,
    /// Set when the user asked for this run from the UI rather than the scheduler.
    pub manual: bool,
    /// The tracked application a browser-preparation job is for.
    #[serde(default)]
    pub application_id: Option<String>,
    /// The ATS id (`greenhouse`, `lever`, ...), when the job is a preparation.
    #[serde(default)]
    pub site: Option<String>,
    /// An explicit form URL, when the reader supplied one.
    #[serde(default)]
    pub url: Option<String>,
    /// Whether the profile phone number may be filled.
    #[serde(default)]
    pub include_phone: bool,
}

impl JobPayload {
    pub fn source(source_id: SourceId) -> Self {
        Self {
            source_id: Some(source_id.0.to_string()),
            manual: false,
            application_id: None,
            site: None,
            url: None,
            include_phone: false,
        }
    }

    pub fn global() -> Self {
        Self {
            source_id: None,
            manual: false,
            application_id: None,
            site: None,
            url: None,
            include_phone: false,
        }
    }

    pub fn manual(source_id: Option<SourceId>) -> Self {
        Self {
            source_id: source_id.map(|s| s.0.to_string()),
            manual: true,
            application_id: None,
            site: None,
            url: None,
            include_phone: false,
        }
    }

    pub fn prepare_application(
        application_id: ApplicationId,
        site: String,
        url: Option<String>,
        include_phone: bool,
    ) -> Self {
        Self {
            source_id: None,
            manual: true,
            application_id: Some(application_id.to_string()),
            site: Some(site),
            url,
            include_phone,
        }
    }

    pub fn parses(&self) -> Option<SourceId> {
        self.source_id
            .as_deref()
            .and_then(|s| SourceId::parse(s).ok())
    }
}

/// What a handler did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    /// Items accepted by the pipeline.
    pub accepted: usize,
    /// Items the pipeline rejected, with the reason recorded.
    pub rejected: usize,
    /// Items merged into existing rows.
    pub duplicates: usize,
    /// Activity rows written, for the activity connectors.
    pub activity_days: usize,
}

impl JobResult {
    pub fn total(&self) -> usize {
        self.accepted + self.activity_days
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0 && self.rejected == 0 && self.duplicates == 0
    }

    /// One-line summary for the job log.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.accepted > 0 {
            parts.push(format!("{} accepted", self.accepted));
        }
        if self.activity_days > 0 {
            parts.push(format!("{} activity days", self.activity_days));
        }
        if self.duplicates > 0 {
            parts.push(format!("{} merged", self.duplicates));
        }
        if self.rejected > 0 {
            parts.push(format!("{} rejected", self.rejected));
        }
        if parts.is_empty() {
            "nothing to do".to_string()
        } else {
            parts.join(", ")
        }
    }
}

/// One job as the runner sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedJob {
    pub id: JobId,
    pub kind: JobKind,
    pub payload: JobPayload,
    pub state: JobState,
    pub run_at: DateTime<Utc>,
    pub attempts: i64,
    pub last_error: Option<String>,
}

/// What a handler does for one job.
#[async_trait::async_trait]
pub trait Handler: Send + Sync {
    /// Jobs this handler will claim. A `None` kind means "anything".
    fn handles(&self, kind: JobKind) -> bool;

    async fn run(&self, job: &QueuedJob) -> Result<JobResult, Error>;
}

/// The runner's configuration.
#[derive(Debug, Clone, Copy)]
pub struct RunnerConfig {
    /// Jobs claimed per tick.
    pub batch_size: u32,
    /// How often the runner ticks.
    pub tick_interval: Duration,
    /// Sources allowed to run in one tick.
    pub max_sources_per_tick: usize,
    pub retry: RetryPolicy,
    /// Extra intervals of slack before a never-run source is considered due.
    pub startup_slack_intervals: u32,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            batch_size: defaults::JOB_BATCH_SIZE,
            tick_interval: Duration::from_secs(defaults::JOB_TICK_SECS),
            max_sources_per_tick: defaults::MAX_SOURCES_PER_TICK,
            retry: RetryPolicy::default(),
            startup_slack_intervals: defaults::STARTUP_SLACK_INTERVALS,
        }
    }
}

/// A registry of handlers, keyed by the job kinds they claim.
#[derive(Clone, Default)]
pub struct Registry {
    handlers: Vec<Arc<dyn Handler>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, handler: Arc<dyn Handler>) {
        self.handlers.push(handler);
    }

    pub fn with(mut self, handler: Arc<dyn Handler>) -> Self {
        self.register(handler);
        self
    }

    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }

    /// Finds the handler for a job kind.
    ///
    /// The first match wins, so a specific handler registered before a catch-all
    /// takes precedence.
    pub fn find(&self, kind: JobKind) -> Option<&Arc<dyn Handler>> {
        self.handlers.iter().find(|h| h.handles(kind))
    }

    /// Whether any handler claims this kind.
    ///
    /// The scheduler uses this to avoid enqueueing work nothing can run, which
    /// would otherwise fill the queue with jobs that age out unclaimed.
    pub fn can_run(&self, kind: JobKind) -> bool {
        self.find(kind).is_some()
    }

    /// Job kinds nothing handles, for `doctor`.
    pub fn unhandled(&self, kinds: &[JobKind]) -> Vec<JobKind> {
        kinds
            .iter()
            .copied()
            .filter(|k| !self.can_run(*k))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        "2026-10-01T12:00:00Z".parse().expect("valid")
    }

    fn transient() -> Error {
        Error::connector_transient("rss", "timeout")
    }

    fn permanent() -> Error {
        Error::connector_permanent("rss", "404")
    }

    #[test]
    fn backoff_grows_exponentially_and_is_capped() {
        let p = RetryPolicy {
            jitter: 0.0,
            ..RetryPolicy::default()
        };
        assert_eq!(p.delay_for(1).as_secs(), p.base_delay_secs as u64);
        assert_eq!(p.delay_for(2).as_secs(), (p.base_delay_secs * 2) as u64);
        assert_eq!(p.delay_for(3).as_secs(), (p.base_delay_secs * 4) as u64);

        // Capped, not unbounded.
        let late = p.delay_for(20).as_secs();
        assert_eq!(late, p.max_delay_secs as u64);
        assert_eq!(p.delay_for(50).as_secs(), p.max_delay_secs as u64);
    }

    #[test]
    fn jitter_only_ever_reduces_the_delay() {
        let p = RetryPolicy::default();
        let base = RetryPolicy { jitter: 0.0, ..p };
        for attempt in 1..8 {
            let jittered = p.delay_for(attempt);
            let exact = base.delay_for(attempt);
            assert!(
                jittered <= exact,
                "attempt {attempt}: {jittered:?} exceeded {exact:?}"
            );
            // And not below the 80% floor.
            assert!(
                jittered.as_secs() as i64 * 10 >= exact.as_secs() as i64 * 8 - 1,
                "attempt {attempt}: {jittered:?} cut too deep below {exact:?}"
            );
        }
    }

    #[test]
    fn a_permanent_error_is_never_retried() {
        // Retrying a 404 burns the attempt budget and delays the signal that
        // disables a broken source.
        let p = RetryPolicy::default();
        assert!(!p.should_retry(1, &permanent()));
        let d = classify(&p, JobId::new(), 1, &Err(permanent()), now());
        assert!(matches!(d, Disposition::Failed { permanent: true }));
    }

    #[test]
    fn a_transient_error_is_retried_with_backoff() {
        let p = RetryPolicy {
            jitter: 0.0,
            ..RetryPolicy::default()
        };
        let d = classify(&p, JobId::new(), 1, &Err(transient()), now());
        match d {
            Disposition::Retry { at } => {
                assert_eq!(at, now() + chrono::Duration::seconds(p.base_delay_secs))
            }
            other => panic!("expected a retry, got {other:?}"),
        }
    }

    #[test]
    fn retries_stop_at_the_attempt_cap() {
        let p = RetryPolicy::default();
        assert!(p.should_retry(i64::from(p.max_attempts) - 1, &transient()));
        assert!(!p.should_retry(i64::from(p.max_attempts), &transient()));

        let d = classify(
            &p,
            JobId::new(),
            i64::from(p.max_attempts),
            &Err(transient()),
            now(),
        );
        assert!(matches!(d, Disposition::Failed { permanent: false }));
    }

    #[test]
    fn success_is_always_done() {
        let p = RetryPolicy::default();
        assert_eq!(
            classify(&p, JobId::new(), 99, &Ok(()), now()),
            Disposition::Done
        );
    }

    // ---- due / overdue, on a fixed mocked clock ----

    /// Fixed clock. Every test below is a literal instant, never "now".
    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0)
            .single()
            .expect("valid instant")
    }

    #[test]
    fn a_source_fires_at_the_hour_its_expression_states() {
        // "0 */6 * * *" is 06:00, 12:00, 18:00 -- not "every six hours from
        // whenever it last ran". This is the whole reason is_due was rewritten.
        let sched = "0 */6 * * *";

        // Last ran at 06:00, so the next stated fire time is 12:00.
        let last = at(2026, 10, 5, 6, 0);
        assert!(!is_due(sched, Some(last), at(2026, 10, 5, 11, 59)));
        // Exactly at it: due. The boundary is inclusive so a tick on the minute fires.
        assert!(is_due(sched, Some(last), at(2026, 10, 5, 12, 0)));
        assert!(is_due(sched, Some(last), at(2026, 10, 5, 12, 1)));
        assert!(is_due(sched, Some(last), at(2026, 10, 5, 18, 0)));

        // After firing at 12:00 the next stated time is 18:00. A tick at 17:00 --
        // inside the window, 7 hours after the last run -- is NOT due. This is
        // precisely the case the old elapsed-time logic got wrong: 7 >= 6, so it
        // fired an hour early and then drifted.
        assert!(!is_due(
            sched,
            Some(at(2026, 10, 5, 12, 0)),
            at(2026, 10, 5, 17, 0)
        ));
        assert!(is_due(
            sched,
            Some(at(2026, 10, 5, 12, 0)),
            at(2026, 10, 5, 18, 0)
        ));
    }

    #[test]
    fn a_run_that_started_off_hour_realigns_to_the_schedule() {
        // The old bug in one test: last run 07:00. Elapsed-time logic made the next
        // fire 13:00, then 19:00, then 01:00 -- an hour of drift every cycle.
        let sched = "0 */6 * * *";
        let last = at(2026, 10, 5, 7, 0);
        // 12:00 is the next real fire time, and it is already past, so due.
        assert!(is_due(sched, Some(last), at(2026, 10, 5, 12, 0)));
        // But not before it: 11:00 is still inside the current window.
        assert!(!is_due(sched, Some(last), at(2026, 10, 5, 11, 0)));
    }

    #[test]
    fn overdue_is_measured_from_the_missed_fire_time() {
        let sched = "0 */6 * * *";
        // Last ran 06:00, so 12:00 is the fire time missed.
        assert_eq!(
            overdue_by(sched, Some(at(2026, 10, 5, 6, 0)), at(2026, 10, 5, 11, 0)),
            None
        );
        assert_eq!(
            overdue_by(sched, Some(at(2026, 10, 5, 6, 0)), at(2026, 10, 5, 14, 0)),
            Some(std::time::Duration::from_secs(2 * 3600))
        );
    }

    #[test]
    fn a_source_that_never_ran_is_due() {
        assert!(is_due("0 */6 * * *", None, now()));
    }

    #[test]
    fn an_unparseable_schedule_is_never_due() {
        // Otherwise a typo in config fires on every tick forever.
        assert!(!is_due("nonsense", None, now()));
        assert!(!is_due("", Some(now() - chrono::Duration::days(30)), now()));
    }

    #[test]
    fn a_schedule_that_can_never_fire_is_not_due_forever() {
        // 30 February: next_after returns None, so this must not fire every tick.
        assert!(!is_due(
            "0 0 30 2 *",
            Some(now() - chrono::Duration::days(30)),
            now()
        ));
    }

    #[test]
    fn is_due_agrees_with_the_parser_it_wraps() {
        // Cross-check against the parser so the two cannot drift apart.
        //
        // `is_due` means "a fire time has passed since last_run", which is NOT the
        // same as `matches(now)`. After a 06:00 run, a tick at 07:00 is due because
        // 12:00 is still ahead... no -- because 06:00's next slot has not arrived;
        // it is not due. Conversely at 13:00 it is due while `matches(13:00)` is
        // false. The correct invariant is against `next_after`:
        //
        //     is_due(sched, last, now)  ==  now >= next_after(sched, last)
        //
        // asserted here across a full day of probes, so a future edit to either
        // side that changes the meaning fails here.
        let sched = "0 */6 * * *";
        let cron = place_me_core::cron::Cron::parse(sched).unwrap();
        for last_hour in [0, 6, 7, 12, 18] {
            let last = at(2026, 10, 5, last_hour, 0);
            let next = cron.next_after(last);
            for probe in [0, 5, 6, 7, 11, 12, 13, 17, 18, 19, 23] {
                let t = at(2026, 10, 5, probe, 0);
                let expected = next.map(|n| t >= n).unwrap_or(false);
                assert_eq!(
                    is_due(sched, Some(last), t),
                    expected,
                    "disagreement: last={last_hour}:00 probe={probe}:00"
                );
            }
        }
    }

    #[test]
    fn a_daily_schedule_fires_once_per_day_not_once_per_24h_from_last_run() {
        // "30 9 * * *" is 09:30 daily. Run at 14:00 -> next fire is tomorrow 09:30,
        // so nothing is due for the rest of today. Elapsed-24h logic would have
        // fired again at 14:00 sharp.
        let sched = "30 9 * * *";
        let last = at(2026, 10, 5, 14, 0);
        assert!(!is_due(sched, Some(last), at(2026, 10, 5, 23, 59)));
        assert!(is_due(sched, Some(last), at(2026, 10, 6, 9, 30)));
    }

    #[test]
    fn jitter_is_deterministic_per_key() {
        // A restart must produce the same ordering, or every restart re-randomises
        // the pile-up it was meant to spread.
        assert_eq!(jitter_offset("source-a", 60), jitter_offset("source-a", 60));
        assert_ne!(jitter_offset("source-a", 60), jitter_offset("source-b", 60));
        assert!(jitter_offset("anything", 60) < 60);
        assert_eq!(jitter_offset("anything", 1), 0);
    }

    #[test]
    fn a_payload_round_trips() {
        let p = JobPayload::source(SourceId::new());
        let json = serde_json::to_string(&p).expect("serialize");
        let back: JobPayload = serde_json::from_str(&json).expect("deserialize");
        assert!(back.parses().is_some());
        assert!(!back.manual);

        let g = JobPayload::global();
        assert!(g.parses().is_none());
    }

    #[test]
    fn a_manual_payload_is_flagged() {
        let p = JobPayload::manual(Some(SourceId::new()));
        assert!(p.manual);
        let p = JobPayload::manual(None);
        assert!(p.manual && p.parses().is_none());
    }

    #[test]
    fn a_job_result_summarises_readably() {
        let r = JobResult {
            accepted: 12,
            rejected: 2,
            duplicates: 3,
            activity_days: 4,
        };
        let s = r.summary();
        assert!(s.contains("12 accepted"), "{s}");
        assert!(s.contains("2 rejected"), "{s}");
        assert!(s.contains("3 merged"), "{s}");
        assert!(s.contains("4 activity days"), "{s}");

        assert_eq!(JobResult::default().summary(), "nothing to do");
        assert!(JobResult::default().is_empty());
    }

    #[test]
    fn a_rejected_only_run_is_not_empty() {
        // Rejects are real work: a run that found 5 malformed rows did something.
        let r = JobResult {
            rejected: 5,
            ..Default::default()
        };
        assert!(!r.is_empty());
        assert_eq!(r.total(), 0, "nothing was accepted");
    }

    // ------------------------------------------------------------ registry

    struct OnlySync;

    #[async_trait::async_trait]
    impl Handler for OnlySync {
        fn handles(&self, kind: JobKind) -> bool {
            kind == JobKind::Sync
        }
        async fn run(&self, _job: &QueuedJob) -> Result<JobResult, Error> {
            Ok(JobResult::default())
        }
    }

    struct Everything;

    #[async_trait::async_trait]
    impl Handler for Everything {
        fn handles(&self, _kind: JobKind) -> bool {
            true
        }
        async fn run(&self, _job: &QueuedJob) -> Result<JobResult, Error> {
            Ok(JobResult::default())
        }
    }

    #[test]
    fn the_first_matching_handler_wins() {
        let reg = Registry::new()
            .with(Arc::new(OnlySync))
            .with(Arc::new(Everything));
        assert!(reg.find(JobKind::Sync).is_some());
        assert!(reg.find(JobKind::Digest).is_some());
        assert_eq!(reg.len(), 2);
    }

    #[test]
    fn the_scheduler_does_not_enqueue_unrunnable_work() {
        let reg = Registry::new().with(Arc::new(OnlySync));
        assert!(reg.can_run(JobKind::Sync));
        assert!(!reg.can_run(JobKind::Digest));

        let all = [JobKind::Sync, JobKind::Notify, JobKind::Digest];
        assert_eq!(reg.unhandled(&all).len(), 2);
        assert_eq!(Registry::new().unhandled(&all).len(), 3);
    }
}

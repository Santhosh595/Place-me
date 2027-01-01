//! `place-me sync` and the job worker: connector → pipeline → database.
//!
//! This is the seam that was missing. Every piece existed — connectors fetch,
//! the pipeline normalises and scores, the repositories persist — but nothing
//! called them in sequence, so `POST /sources/{id}/sync` enqueued a job that no
//! worker ever picked up.
//!
//! Design notes worth keeping:
//!
//! - One source at a time, sequentially. SQLite serialises writers anyway, so
//!   concurrency here buys contention rather than throughput.
//! - A failing source records the failure and moves on. One broken board must not
//!   stop the other sources from syncing.
//! - Auth problems are distinguished from transient ones, because the fix is
//!   different: a 401 needs the user to add a token, a timeout needs a retry.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use place_me_core::traits::Connector;

use place_me_core::config::Config;
use place_me_core::enums::ActivitySource;
use place_me_core::error::Error;
use place_me_core::ids::SourceId;
use place_me_core::models::{Opportunity, Profile, Skill};

use place_me_connectors::ConnectorSpec;
use place_me_db::repo_learning::SqliteProfileRepo;
use place_me_db::repo_learning::SqliteSkillRepo;
use place_me_db::repo_opportunity::SqliteOpportunityRepo;
use place_me_db::repo_ops::SqliteRejectRepo;
use place_me_db::repo_ops::SqliteSourceRepo;

use crate::service::Db;

/// What one sync did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub source: String,
    pub fetched: usize,
    pub accepted: usize,
    pub merged: usize,
    pub rejected: usize,
    /// Set when the source failed. The run continues with the next source.
    pub error: Option<String>,
    /// Whether another attempt could plausibly succeed. Drives the exit code, so a
    /// transient outage is distinguishable from a credential that needs fixing.
    pub retryable: bool,
    /// Whether the failure is permanent: retrying this exact request cannot
    /// succeed, so the job queue must not burn its attempts on it, and the one
    /// attempt that ran still charges the source's failure budget.
    pub permanent: bool,
}

impl std::fmt::Display for SyncReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:<24} {:>5} fetched  {:>4} new  {:>4} merged  {:>4} rejected",
            self.source, self.fetched, self.accepted, self.merged, self.rejected
        )?;
        if let Some(e) = &self.error {
            write!(f, "  FAILED: {e}")?;
        }
        Ok(())
    }
}

/// Why a source failed, which determines whether retrying could ever help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The request never completed: timeout, DNS, connection refused.
    Transient,
    /// Credentials are missing or rejected. Retrying will not fix this.
    Auth,
    /// The upstream answered, but not with anything usable.
    Permanent,
}

impl Failure {
    /// Classifies a connector error.
    ///
    /// `Error::Connector` already carries a `permanent` flag, set by the connector
    /// that produced it, so this reads that rather than pattern-matching the
    /// Display output. Inferring it from the message was tried first and is
    /// fragile: any connector that words its error differently silently changes
    /// the retry policy.
    fn classify(err: &place_me_core::error::ConnectorError) -> Self {
        match err {
            place_me_core::error::Error::Connector {
                permanent, reason, ..
            } => {
                if *permanent {
                    Self::Permanent
                } else if is_auth_problem(reason) {
                    Self::Auth
                } else {
                    Self::Transient
                }
            }
            // An upstream that answered with an error status, or an I/O problem,
            // is worth another attempt.
            place_me_core::error::Error::Upstream(_) | place_me_core::error::Error::Io(_) => {
                Self::Transient
            }
            // A malformed payload will be malformed next time too.
            _ => Self::Permanent,
        }
    }

    /// Whether the job queue should schedule another attempt.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Transient | Self::Auth)
    }
}

/// Whether a message describes a credentials problem.
///
/// Auth is separated from transient because the fix differs: a token has to be
/// added, whereas a timeout just needs another attempt. Retrying a 401 in a loop
/// is how a source ends up auto-disabled without the user ever being told why.
fn is_auth_problem(reason: &str) -> bool {
    let text = reason.to_lowercase();
    [
        "401",
        "403",
        "unauthorized",
        "forbidden",
        "api key",
        "token",
        "credential",
    ]
    .iter()
    .any(|m| text.contains(m))
}

/// Builds the bounded HTTP client connectors use.
///
/// Timeout and connection limits are set here rather than left at reqwest's
/// defaults: a connector that hangs must not hold a sync worker forever, and the
/// PRD caps outbound concurrency.
fn http_client(config: &Config) -> Result<reqwest::Client, Error> {
    // Safe resolver: connector URLs are user-editable source config, so DNS
    // must never hand back a private/loopback address for them. The textual
    // pre-check in connectors::http stays as an early, clearer error.
    place_me_trust::ssrf::client_builder()
        .timeout(Duration::from_secs(config.request_timeout_secs.max(1)))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("place-me/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| Error::Internal(format!("could not build the HTTP client: {e}")))
}

/// How a failed attempt is charged against a source's failure budget.
///
/// `consecutive_failures` exists to disable a source that stays broken across
/// several *scheduled runs*. The job queue retries a failed job up to
/// `JOB_MAX_ATTEMPTS` times inside minutes of backoff, so charging every
/// attempt turned a single transient outage into a permanent disable: five
/// retries exhausted the budget, the source was switched off, and nothing
/// ever switched it back on after the upstream recovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCharge {
    /// A standalone run (CLI): one run, one charge.
    CountNow,
    /// One attempt of a queued job. Charged only when the job is finished
    /// with this source: its final attempt, or a permanent failure that
    /// retrying cannot fix.
    JobAttempt {
        /// True when this is the job's last allowed attempt.
        final_attempt: bool,
    },
}

impl FailureCharge {
    fn counts(&self, failure: Failure) -> bool {
        match self {
            FailureCharge::CountNow => true,
            FailureCharge::JobAttempt { final_attempt } => {
                *final_attempt || matches!(failure, Failure::Permanent)
            }
        }
    }
}

/// Syncs one source, charging a failure to its budget once.
pub async fn sync_source(
    db: &Db,
    config: &Config,
    source_id: SourceId,
) -> Result<SyncReport, Error> {
    sync_source_with_charge(db, config, source_id, FailureCharge::CountNow).await
}

/// Syncs one source as one attempt of a queued job; see [`FailureCharge`].
pub async fn sync_source_with_charge(
    db: &Db,
    config: &Config,
    source_id: SourceId,
    charge: FailureCharge,
) -> Result<SyncReport, Error> {
    let sources = SqliteSourceRepo::new(db.pool.clone());
    let source = sources
        .get(source_id)
        .await
        .map_err(|e| Error::Internal(e.to_string()))?;

    let mut report = SyncReport {
        source: source.name.clone(),
        ..Default::default()
    };

    let spec = ConnectorSpec {
        source_id: source.id,
        source_type: source.r#type,
        config: source.config.clone(),
    };

    // No connector for this type is a configuration fact, not a failure: it is
    // reported so `doctor` can list it, and the source is left alone.
    let Some(connector) = place_me_connectors::build(&spec) else {
        report.error = Some(format!(
            "no connector for source type `{}`",
            source.r#type.as_str()
        ));
        return Ok(report);
    };

    let timezone: chrono_tz::Tz = config.timezone.parse().unwrap_or(chrono_tz::UTC);
    let ctx = place_me_core::traits::Ctx {
        timezone,
        http: http_client(config)?,
        config: source.config.clone(),
        source_id: source.id,
        production: config.app_env == place_me_core::config::Environment::Production,
    };

    // --- fetch -------------------------------------------------------------
    let raw = match connector.fetch(&ctx).await {
        Ok(items) => items,
        Err(e) => {
            let failure = Failure::classify(&e);
            report.retryable = failure.is_retryable();
            report.permanent = matches!(failure, Failure::Permanent);
            report.error = Some(describe(failure, &e.to_string()));
            record_failure(db, &source.id, &mut report, charge, failure).await;
            return Ok(report);
        }
    };
    report.fetched = raw.len();

    // --- activity sources --------------------------------------------------
    // Activity connectors do not produce opportunities. Their `normalize` returns
    // Err *by design* (a GitHub event batch is not an opportunity), so sending
    // them through the opportunity pipeline throws the data away and records it
    // as a reject -- which is what made GitHub report `1 fetched, 0 new, 1
    // rejected` while claiming a successful run and writing nothing.
    //
    // This branch must therefore sit BEFORE normalize. It was originally placed
    // after the pipeline, where it read `outcome.accepted.len()` -- a count that
    // is always 0 for these sources, so it early-returned and never wrote a row.
    if let Some(activity_name) = activity_source(source.r#type) {
        return record_activity(db, &source.id, activity_name, &raw, &mut report, charge).await;
    }

    // --- perk sources ------------------------------------------------------
    // Perks are stored in their own table. This branch sits before `normalize`
    // for the same reason the activity branch does: the opportunity pipeline
    // would happily accept a free trial, score it, and put it in a feed whose
    // every other row is measured by days-to-deadline.
    if matches!(
        source.r#type,
        place_me_core::enums::SourceType::Resourify
            | place_me_core::enums::SourceType::Studentperks
    ) {
        return record_perks(db, &source.id, connector.as_ref(), &raw, &mut report).await;
    }

    // --- normalize ---------------------------------------------------------
    let raw_count = raw.len();
    let mut normalized = Vec::with_capacity(raw_count);
    for item in raw {
        match connector.normalize(item) {
            Ok(n) => normalized.push(n),
            // A single malformed item must not fail the whole batch; upstream
            // feeds contain junk routinely.
            Err(_) => report.rejected += 1,
        }
    }

    eprintln!(
        "[sync-debug] source={} raw={} normalized={} with_posted_at={}",
        source.name,
        raw_count,
        normalized.len(),
        normalized.iter().filter(|n| n.posted_at.is_some()).count()
    );

    // --- pipeline ----------------------------------------------------------
    let opportunities = SqliteOpportunityRepo::new(db.pool.clone());
    let skills_repo = SqliteSkillRepo::new(db.pool.clone());
    let profile_repo = SqliteProfileRepo::new(db.pool.clone());

    let skills: Vec<Skill> = skills_repo.list().await.unwrap_or_default();
    // A missing profile is normal on a fresh install, not an error: relevance
    // scoring just falls back to the skill overlap.
    let profile: Option<Profile> = profile_repo.get().await.ok();

    let pipeline = place_me_pipeline::Pipeline::new(config, source.r#type);
    let lookup = Arc::new(OpportunityLookup {
        repo: opportunities.clone(),
    });

    let outcome = pipeline
        .run(
            &normalized,
            source.id,
            profile.as_ref(),
            &skills,
            lookup,
            chrono::Utc::now(),
        )
        .await
        .map_err(|e| Error::Internal(format!("pipeline failed: {e}")))?;

    report.accepted = outcome.accepted.len();
    report.merged = outcome.duplicates;
    report.rejected += outcome.rejected.len();

    // --- persist -----------------------------------------------------------
    let rejects = SqliteRejectRepo::new(db.pool.clone());
    place_me_pipeline::persist(&opportunities, &outcome, &rejects, source.id)
        .await
        .map_err(|e| Error::Internal(format!("could not persist: {e}")))?;

    // Trust analysis on every ingested row. Routed through the same
    // `repo_trust::analyze_ingested` the HTTP import uses, so a row that arrives via
    // a connector is treated identically to one that arrives via a file upload.
    // Errors are logged rather than propagated: a sync that stored valid rows must
    // not be reported as failed because one URL could not be analysed.
    {
        let mut quarantined = 0usize;
        // Concurrent, not serial.
        //
        // Each row's trust analysis blocks on DNS: an MX lookup capped at 3s and
        // then SPF/DMARC TXT lookups capped again. Serially, a sync of 187 rows
        // is up to 187 x ~9s of pure waiting -- measured as a sync that appeared
        // to hang for 28 minutes while the process sat at 0.0% CPU with every
        // thread in `futex_do_wait`. It looked exactly like a deadlock and was
        // not one; it was a queue of network round-trips with nothing else in
        // flight.
        //
        // `buffer_unordered` keeps a bounded number in flight. Bounded rather
        // than unbounded because unbounded would turn a slow resolver into a
        // connection storm and could get us rate-limited or blocked.
        const TRUST_CONCURRENCY: usize = 16;
        // A per-row ceiling on top of the DNS timeouts, so one pathological
        // domain cannot hold the batch open past its own budget.
        const TRUST_ROW_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

        // Each task owns its own handles rather than borrowing the outer ones.
        // Borrowing them across the stream made the returned future's lifetime
        // depend on the enclosing function, which `FnOnce` cannot satisfy.
        // Owned rows, not borrowed ones. A stream over `&Opportunity` ties the
        // returned future to the enclosing borrow, and `FnOnce` cannot be
        // general enough for that -- it compiles as an error rather than as a
        // warning, which is the kindest possible outcome for this mistake.
        let accepted: Vec<Opportunity> = outcome.accepted.clone();
        let pool = db.pool.clone();
        let analyses = futures::stream::iter(accepted)
            .map(|opp| {
                let pool = pool.clone();
                async move {
                    let trust = place_me_db::repo_trust::TrustRepo::new(pool.clone());
                    let cache = place_me_trust::DomainCache::new();
                    let reputation = place_me_trust::ReputationProviders::from_env();
                    let net = place_me_db::repo_trust::TrustNetwork {
                        cache: &cache,
                        reputation: &reputation,
                    };
                    let id = opp.id.to_string();
                    let description = opp
                        .raw
                        .as_ref()
                        .and_then(|r| r.get("description").and_then(|d| d.as_str()))
                        .unwrap_or("")
                        .to_string();
                    let outcome = tokio::time::timeout(
                        TRUST_ROW_TIMEOUT,
                        place_me_db::repo_trust::analyze_ingested(
                            &trust,
                            &net,
                            &place_me_db::repo_trust::IngestItem {
                                opportunity_id: &id,
                                url: &opp.url,
                                title: &opp.title,
                                message: &description,
                                checked_at: chrono::Utc::now(),
                            },
                        ),
                    )
                    .await;
                    (id, outcome)
                }
            })
            .buffer_unordered(TRUST_CONCURRENCY);

        futures::pin_mut!(analyses);
        while let Some((id, outcome)) = analyses.next().await {
            match outcome {
                Ok(Ok(v)) if v.quarantined => quarantined += 1,
                Ok(Ok(_)) => {}
                // A row that ran out of time is not a failure of the sync. The
                // row is stored and its verdict can be recomputed on the weekly
                // recheck; failing here would report a good ingest as broken.
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, id = %id, "trust analysis failed on ingest")
                }
                Err(_) => {
                    tracing::warn!(id = %id, "trust analysis exceeded its row budget")
                }
            }
        }
        if quarantined > 0 {
            tracing::info!(quarantined, source = %source.name, "trust quarantine on sync");
        }
    }

    // Retire this source's rows it stopped returning.
    //
    // Only here, after the sync succeeded, and only when it returned something
    // substantial. Those two guards are the whole safety story: the reader of
    // `archive_absent_at` finds that absence is judged over a long grace
    // period, and this is what makes the grace period mean anything. A source
    // that returns nothing is not evidence that every one of its listings
    // closed -- it is much more often an outage or a parser that quietly
    // stopped matching, and archiving a feed on that evidence would be
    // destroying the user's data on a guess.
    //
    // The threshold is deliberately not a fraction of the last run: sources
    // here run between 20 and 100 items, and a source legitimately shrinking
    // to a fifth of its size is not distinguishable from one that broke.
    let archived_stale = if report.accepted >= MIN_ITEMS_TO_JUDGE_ABSENCE {
        let days = stale_after_days();
        opportunities
            .archive_absent_at(&source.id, days, chrono::Utc::now())
            .await
            .map_err(|e| Error::Internal(format!("archive_absent failed: {e}")))?
    } else {
        0
    };
    if archived_stale > 0 {
        tracing::info!(
            archived_stale,
            source = %source.name,
            "archived rows this source no longer returns"
        );
    }

    record_outcome(db, &source.id, &mut report, true).await;
    Ok(report)
}

/// Below this, a sync is treated as no evidence at all.
///
/// The smallest healthy source here returns ~20 items, so 10 leaves room for a
/// real shrinkage while still refusing to judge a source that returned nothing
/// or a handful of rows -- the shape an outage or a broken parser takes.
const MIN_ITEMS_TO_JUDGE_ABSENCE: usize = 10;

/// How long a row may go unseen before it is retired.
fn stale_after_days() -> i64 {
    std::env::var("PLACE_ME_STALE_ARCHIVE_DAYS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90)
}

/// Writes the perks a perk connector produced.
///
/// Nothing is invented here either: `posted_at` is whatever the publisher
/// stamped, and a perk that fails to normalize is counted as rejected rather
/// than being stored with blanks.
async fn record_perks(
    db: &Db,
    source_id: &SourceId,
    connector: &dyn Connector,
    raw: &[place_me_core::traits::RawItem],
    report: &mut SyncReport,
) -> Result<SyncReport, Error> {
    let repo = place_me_db::repo_ops::SqlitePerkRepo::new(db.pool.clone());
    // The caller supplied the clock; re-read it rather than stamping a new one here.
    let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();

    let mut written = 0usize;
    for item in raw {
        match connector.normalize(item.clone()) {
            Ok(n) => {
                let payload = &n.raw;
                let posted = n.posted_at.clone();
                let category = payload["category"].as_str().unwrap_or("").to_string();
                let source_url = payload["source_url"].as_str().unwrap_or("").to_string();
                let source_id_str = source_id.0.to_string();
                match repo
                    .upsert(place_me_db::repo_ops::NewPerk {
                        source_id: &source_id_str,
                        external_id: n.external_id.as_deref().unwrap_or(""),
                        title: &n.title,
                        description: n.eligibility.as_deref().unwrap_or(""),
                        category: &category,
                        offer_url: &n.url,
                        source_url: &source_url,
                        posted_at: posted.as_deref(),
                        now: &now,
                    })
                    .await
                {
                    Ok(()) => written += 1,
                    Err(e) => {
                        report.rejected += 1;
                        tracing::warn!(error = %e, "could not store a perk");
                    }
                }
            }
            Err(_) => report.rejected += 1,
        }
    }

    tracing::info!(
        perks = written,
        rejected = report.rejected,
        "perks ingested"
    );
    report.accepted = written;
    record_outcome(db, source_id, report, true).await;
    Ok(report.clone())
}

/// Which activity source a connector type feeds, if any.
fn activity_source(t: place_me_core::enums::SourceType) -> Option<ActivitySource> {
    use place_me_core::enums::SourceType as T;
    match t {
        T::Github => Some(ActivitySource::Github),
        T::Leetcode => Some(ActivitySource::Leetcode),
        T::Picoctf => Some(ActivitySource::Picoctf),
        _ => None,
    }
}

/// Writes the daily activity counts an activity connector actually produced.
///
/// The connector returns a single `RawItem` carrying a whole `ActivityBatch` of
/// per-day counts. Those real per-day counts are what gets written -- one row per
/// day the feed actually reported -- rather than a single "today" row with a
/// total, which would fabricate a streak out of one day of events.
///
/// A batch with no usable days is treated as a failure, not a silent success: an
/// empty result must never be reported as a healthy sync that collected nothing.
async fn record_activity(
    db: &Db,
    source_id: &SourceId,
    activity_source: ActivitySource,
    raw: &[place_me_core::traits::RawItem],
    report: &mut SyncReport,
    charge: FailureCharge,
) -> std::result::Result<SyncReport, Error> {
    let mut written = 0usize;
    let mut unavailable = false;
    for item in raw {
        let batch: place_me_connectors::github::ActivityBatch =
            match serde_json::from_value(item.payload.clone()) {
                Ok(b) => b,
                Err(e) => {
                    // Unreadable payload: record why, and do not claim success.
                    report.error = Some(format!("activity batch could not be read: {e}"));
                    report.permanent = true;
                    record_failure(db, source_id, report, charge, Failure::Permanent).await;
                    return Ok(report.clone());
                }
            };
        if batch.status.as_deref() == Some("unavailable") {
            unavailable = true;
            continue;
        }
        let activity = place_me_db::repo_activity::SqliteActivityRepo::new(db.pool.clone());
        for day in batch.days {
            let date = match chrono::NaiveDate::parse_from_str(&day.date, "%Y-%m-%d") {
                Ok(d) => d,
                Err(e) => {
                    report.rejected += 1;
                    tracing::warn!(%source_id, date = %day.date, error = %e, "skipping unparseable activity date");
                    continue;
                }
            };
            match activity.record(activity_source, date, day.count).await {
                Ok(()) => written += 1,
                Err(e) => {
                    report.error = Some(format!("could not record activity: {e}"));
                    record_failure(db, source_id, report, charge, Failure::Transient).await;
                    return Ok(report.clone());
                }
            }
        }
    }

    if written == 0 {
        // A connector that explicitly says it is unconfigured is not broken:
        // LeetCode without a session cookie is the canonical case. Record the
        // run as healthy with zero days so the source is not auto-disabled.
        if unavailable {
            report.accepted = 0;
            report.error = None;
            record_outcome(db, source_id, report, true).await;
            return Ok(report.clone());
        }
        // Zero days collected from a configured feed is a failing outcome, not a
        // healthy empty one.
        report.error = Some("activity feed returned no usable days".into());
        record_failure(db, source_id, report, charge, Failure::Transient).await;
        return Ok(report.clone());
    }

    report.accepted = written;
    record_outcome(db, source_id, report, true).await;
    Ok(report.clone())
}

/// Resolves an already-stored equivalent during a merge.
struct OpportunityLookup {
    repo: SqliteOpportunityRepo,
}

#[async_trait::async_trait]
impl place_me_pipeline::Lookup for OpportunityLookup {
    async fn find(
        &self,
        opp: &place_me_core::models::Opportunity,
    ) -> place_me_core::error::Result<Option<place_me_core::models::Opportunity>> {
        // `find_by_canonical_url` is on the repository trait, not the inherent impl.
        place_me_core::traits::OpportunityRepo::find_by_canonical_url(
            &self.repo,
            &opp.canonical_url,
        )
        .await
        .map_err(|e| Error::Internal(e.to_string()))
    }
}

/// Records a failed attempt, charging the failure budget only when this
/// attempt finishes the job for this source (see [`FailureCharge`]).
///
/// A non-charged attempt still stamps `last_error`/`last_run_at` via
/// `record_attempt_error`, so a retrying source shows why it is retrying
/// without marching toward auto-disable.
async fn record_failure(
    db: &Db,
    source_id: &SourceId,
    report: &mut SyncReport,
    charge: FailureCharge,
    failure: Failure,
) {
    if charge.counts(failure) {
        record_outcome(db, source_id, report, false).await;
    } else if let Some(error) = report.error.clone() {
        let sources = SqliteSourceRepo::new(db.pool.clone());
        if let Err(e) = sources.record_attempt_error(*source_id, &error).await {
            tracing::warn!(%source_id, error = %e, "could not record the attempt error");
        }
    }
}

/// Records the run's outcome on the source row and updates its health.
///
/// `record_run` owns the health transition and the auto-disable threshold, so this
/// only supplies the outcome and reads back what it decided.
async fn record_outcome(db: &Db, source_id: &SourceId, report: &mut SyncReport, succeeded: bool) {
    let sources = SqliteSourceRepo::new(db.pool.clone());

    let outcome = if succeeded {
        Ok(())
    } else {
        Err(report
            .error
            .clone()
            .unwrap_or_else(|| "sync failed for an unknown reason".to_string()))
    };

    match sources.record_run(*source_id, outcome).await {
        Ok(updated) => {
            // A source past the failure threshold is disabled by `record_run`;
            // say so, because "it stopped syncing" with no explanation is the
            // failure mode this exists to prevent.
            if !updated.enabled && updated.consecutive_failures > 0 {
                report.error = Some(format!(
                    "disabled after {} consecutive failures; re-enable it once the cause is fixed",
                    updated.consecutive_failures
                ));
            }
        }
        Err(e) => {
            tracing::warn!(%source_id, error = %e, "could not record the source outcome");
        }
    }
}

/// A message that tells the user what to do, not just what went wrong.
fn describe(failure: Failure, detail: &str) -> String {
    match failure {
        Failure::Auth => {
            format!("authentication failed, check the credentials for this source ({detail})")
        }
        Failure::Transient => format!("could not reach the source, will retry ({detail})"),
        Failure::Permanent => format!("the source returned something unusable ({detail})"),
    }
}

/// Syncs every enabled source, or one named source.
///
/// Sequential on purpose: SQLite serialises writers, so concurrent syncs would
/// contend rather than run faster. A source that fails does not stop the others.
pub async fn sync(
    db: &Db,
    config: &Config,
    only: Option<&str>,
    _force: bool,
) -> Result<Vec<SyncReport>, Error> {
    let sources = SqliteSourceRepo::new(db.pool.clone());
    let all = sources
        .list()
        .await
        .map_err(|e| Error::Internal(e.to_string()))?;

    let selected: Vec<_> = match only {
        Some(name) => {
            // Match on id or name, case-insensitively: the CLI argument is typed
            // by a human.
            let needle = name.to_lowercase();
            let found: Vec<_> = all
                .iter()
                .filter(|s| {
                    s.id.0.to_string().to_lowercase() == needle || s.name.to_lowercase() == needle
                })
                .cloned()
                .collect();

            if found.is_empty() {
                let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
                return Err(Error::Internal(format!(
                    "no source named `{name}`. Known sources: {}",
                    if names.is_empty() {
                        "(none -- run `place-me seed-demo` or add one)".to_string()
                    } else {
                        names.join(", ")
                    }
                )));
            }
            found
        }
        None => all.into_iter().filter(|s| s.enabled).collect(),
    };

    if selected.is_empty() {
        return Err(Error::Internal(
            "no enabled sources to sync. Enable one with `PATCH /sources/{id}` or pass a source name."
                .to_string(),
        ));
    }

    let mut reports = Vec::with_capacity(selected.len());
    for source in selected {
        reports.push(sync_source(db, config, source.id).await?);
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use place_me_core::enums::SourceHealth;

    fn connector_error(reason: &str, permanent: bool) -> place_me_core::error::Error {
        place_me_core::error::Error::Connector {
            connector: "test".into(),
            reason: reason.into(),
            permanent,
        }
    }

    #[test]
    fn an_auth_failure_is_recognised_even_when_the_connector_did_not_mark_it() {
        // The connector's own `permanent` flag is authoritative, but a connector
        // that forgets to set it should still not spin on a 401.
        for msg in [
            "401 Unauthorized",
            "403 forbidden",
            "missing api key",
            "bad token",
        ] {
            let e = connector_error(msg, false);
            assert_eq!(Failure::classify(&e), Failure::Auth, "{msg}");
        }
    }

    #[test]
    fn a_network_failure_is_retried() {
        for msg in [
            "request timed out",
            "connection refused",
            "503 Service Unavailable",
            "429 Too Many Requests",
        ] {
            let e = connector_error(msg, false);
            assert_eq!(Failure::classify(&e), Failure::Transient, "{msg}");
            assert!(Failure::classify(&e).is_retryable(), "{msg}");
        }
    }

    #[test]
    fn the_connectors_own_permanent_flag_is_believed() {
        // A connector that says "this will never work" is taken at its word, even
        // when the message reads like a transient problem.
        let e = connector_error("404 not found", true);
        assert_eq!(Failure::classify(&e), Failure::Permanent);
        assert!(!Failure::classify(&e).is_retryable());
    }

    #[test]
    fn an_upstream_error_status_is_transient() {
        assert_eq!(
            Failure::classify(&place_me_core::error::Error::Upstream("500".into())),
            Failure::Transient
        );
        assert_eq!(
            Failure::classify(&place_me_core::error::Error::Io("reset".into())),
            Failure::Transient
        );
    }

    #[test]
    fn the_message_says_what_to_do() {
        let auth = describe(Failure::Auth, "401");
        assert!(auth.contains("credentials"), "{auth}");

        let transient = describe(Failure::Transient, "timeout");
        assert!(transient.contains("retry"), "{transient}");
    }

    #[test]
    fn a_job_retry_is_charged_only_on_its_final_attempt_or_when_permanent() {
        let retrying = FailureCharge::JobAttempt {
            final_attempt: false,
        };
        assert!(!retrying.counts(Failure::Transient));
        assert!(!retrying.counts(Failure::Auth));
        // A permanent failure will never succeed on retry, so the one attempt
        // that ran is the run that gets charged.
        assert!(retrying.counts(Failure::Permanent));
        let last = FailureCharge::JobAttempt {
            final_attempt: true,
        };
        assert!(last.counts(Failure::Transient));
        assert!(FailureCharge::CountNow.counts(Failure::Transient));
    }

    #[tokio::test]
    async fn a_missing_feed_url_is_permanent_and_charged_once_per_finished_job() {
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        let id = SourceId::new();
        sources
            .upsert(&place_me_core::models::Source {
                id,
                r#type: place_me_core::enums::SourceType::Rss,
                name: "no url".into(),
                enabled: true,
                schedule: "0 */6 * * *".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        // A non-final job attempt against a permanent failure still charges
        // exactly once -- and reports permanent, so the worker fails the job
        // instead of retrying a request that cannot succeed.
        let report = sync_source_with_charge(
            &d,
            &Config::default(),
            id,
            FailureCharge::JobAttempt {
                final_attempt: false,
            },
        )
        .await
        .expect("sync");
        assert!(report.permanent, "{report:?}");
        assert!(!report.retryable, "{report:?}");
        let after = sources.get(id).await.expect("get");
        assert_eq!(after.consecutive_failures, 1);
        assert!(after.enabled);
        assert!(after.last_error.is_some());
    }

    #[tokio::test]
    async fn syncing_an_unknown_source_name_lists_the_real_ones() {
        let d = Db::open_in_memory().await.expect("db");
        let err = sync(&d, &Config::default(), Some("nope"), false)
            .await
            .expect_err("must fail");
        let msg = err.to_string();
        assert!(msg.contains("no source named `nope`"), "{msg}");
    }

    #[tokio::test]
    async fn syncing_with_no_enabled_sources_explains_why() {
        let d = Db::open_in_memory().await.expect("db");
        let err = sync(&d, &Config::default(), None, false)
            .await
            .expect_err("must fail");
        assert!(err.to_string().contains("no enabled sources"), "{err}");
    }

    #[tokio::test]
    async fn curated_perks_write_to_the_perk_table() {
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        let id = SourceId::new();
        sources
            .upsert(&place_me_core::models::Source {
                id,
                r#type: place_me_core::enums::SourceType::Studentperks,
                name: "Student perk catalogue".into(),
                enabled: true,
                schedule: "0 0 * * 1".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        let connector = place_me_connectors::studentperks::StudentPerksConnector::new(id);
        let raw = place_me_connectors::studentperks::entries_to_raw();
        let mut report = SyncReport::default();
        let result = record_perks(&d, &id, &connector, &raw, &mut report)
            .await
            .expect("record perks");
        assert_eq!(result.accepted, 12);

        let perks = place_me_db::repo_ops::SqlitePerkRepo::new(d.pool.clone())
            .list(50)
            .await
            .expect("list perks");
        assert_eq!(perks.len(), 12);
        assert!(perks.iter().all(|p| p.source_id == id.0.to_string()));
        assert!(perks.iter().all(|p| p.offer_url.starts_with("https://")));
    }

    /// The regression: activity batches were routed through the opportunity
    /// pipeline, whose `normalize` rejects them by design. The result was
    /// `1 fetched, 0 new, 1 rejected`, a `last_success_at` stamp, and zero rows
    /// written -- a source that looked healthy while collecting nothing.
    ///
    /// Per-day counts from the batch must reach the activity table.
    #[tokio::test]
    async fn an_activity_batch_writes_one_row_per_reported_day() {
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        let id = SourceId::new();
        sources
            .upsert(&place_me_core::models::Source {
                id,
                r#type: place_me_core::enums::SourceType::Github,
                name: "GitHub activity".into(),
                enabled: true,
                schedule: "0 9 * * *".into(),
                config: serde_json::json!({"username": "torvalds"}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        let batch = place_me_connectors::github::ActivityBatch {
            days: vec![
                place_me_connectors::github::DayCount {
                    date: "2026-10-03".into(),
                    count: 4,
                },
                place_me_connectors::github::DayCount {
                    date: "2026-10-04".into(),
                    count: 2,
                },
                place_me_connectors::github::DayCount {
                    date: "2026-10-05".into(),
                    count: 7,
                },
            ],
            scope: "public".into(),
            status: None,
        };
        let raw = vec![place_me_core::traits::RawItem {
            external_id: Some("github:public".into()),
            payload: serde_json::to_value(batch).expect("serialize"),
        }];

        let mut report = SyncReport {
            source: "GitHub activity".into(),
            fetched: 1,
            ..Default::default()
        };
        let out = record_activity(
            &d,
            &id,
            ActivitySource::Github,
            &raw,
            &mut report,
            FailureCharge::CountNow,
        )
        .await
        .expect("activity sync");

        assert_eq!(
            out.accepted, 3,
            "one row per reported day, not a single total"
        );
        assert!(out.error.is_none(), "{:?}", out.error);
        assert_eq!(out.rejected, 0);

        let rows: Vec<(String, i64)> =
            sqlx::query_as("SELECT date, count FROM activity WHERE is_seed = 0 ORDER BY date")
                .fetch_all(&d.pool)
                .await
                .expect("read activity");
        assert_eq!(
            rows,
            vec![
                ("2026-10-03".to_string(), 4i64),
                ("2026-10-04".to_string(), 2),
                ("2026-10-05".to_string(), 7),
            ],
            "each day must carry its own real count"
        );
    }

    /// An empty batch must be a *recorded failure*, not a healthy run that
    /// collected nothing -- that silent-success shape is what hid the bug above.
    #[tokio::test]
    async fn an_activity_batch_with_no_days_is_recorded_as_a_failure() {
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        let id = SourceId::new();
        sources
            .upsert(&place_me_core::models::Source {
                id,
                r#type: place_me_core::enums::SourceType::Github,
                name: "GitHub activity".into(),
                enabled: true,
                schedule: "0 9 * * *".into(),
                config: serde_json::json!({"username": "torvalds"}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        let batch = place_me_connectors::github::ActivityBatch {
            days: vec![],
            scope: "public".into(),
            status: None,
        };
        let raw = vec![place_me_core::traits::RawItem {
            external_id: Some("github:public".into()),
            payload: serde_json::to_value(batch).expect("serialize"),
        }];

        let mut report = SyncReport {
            source: "GitHub activity".into(),
            fetched: 1,
            ..Default::default()
        };
        let out = record_activity(
            &d,
            &id,
            ActivitySource::Github,
            &raw,
            &mut report,
            FailureCharge::CountNow,
        )
        .await
        .expect("activity sync");

        assert!(out.error.is_some(), "empty batch must not report success");
        let src = sources.get(id).await.expect("source");
        assert!(
            src.last_success_at.is_none(),
            "must not stamp a false success"
        );
        assert_eq!(src.consecutive_failures, 1, "failure must be counted");
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM activity")
            .fetch_one(&d.pool)
            .await
            .expect("count");
        assert_eq!(n, 0, "nothing may be invented");
    }

    #[tokio::test]
    async fn a_source_type_with_no_connector_reports_it_without_failing() {
        // `import` has no connector. That is a configuration fact, so the run
        // succeeds and says so rather than erroring out.
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        sources
            .upsert(&place_me_core::models::Source {
                id: SourceId::new(),
                r#type: place_me_core::enums::SourceType::Import,
                name: "manual import".into(),
                enabled: true,
                schedule: "0 9 * * *".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Stale,
            })
            .await
            .expect("upsert");

        let reports = sync(&d, &Config::default(), Some("manual import"), false)
            .await
            .expect("must not hard-fail");

        assert_eq!(reports.len(), 1);
        let err = reports[0].error.as_deref().expect("should explain");
        assert!(err.contains("no connector"), "{err}");
    }

    #[tokio::test]
    async fn a_disabled_source_is_skipped_but_an_explicit_request_still_runs_it() {
        let d = Db::open_in_memory().await.expect("db");
        let sources = SqliteSourceRepo::new(d.pool.clone());
        let id = SourceId::new();
        sources
            .upsert(&place_me_core::models::Source {
                id,
                r#type: place_me_core::enums::SourceType::Import,
                name: "paused".into(),
                enabled: false,
                schedule: "0 9 * * *".into(),
                config: serde_json::json!({}),
                last_run_at: None,
                last_success_at: None,
                last_error: None,
                consecutive_failures: 0,
                health: SourceHealth::Disabled,
            })
            .await
            .expect("upsert");

        // Not in the default run...
        assert!(sync(&d, &Config::default(), None, false).await.is_err());

        // ...but named explicitly, a paused source still runs. "Paused" means
        // "not on a schedule", not "unusable".
        let reports = sync(&d, &Config::default(), Some("paused"), false)
            .await
            .expect("explicit request must run");
        assert_eq!(reports.len(), 1);
    }

    #[test]
    fn a_report_reads_as_one_row() {
        let text = SyncReport {
            source: "GitHub activity".into(),
            fetched: 40,
            accepted: 12,
            merged: 3,
            rejected: 1,
            error: None,
            retryable: false,
            permanent: false,
        }
        .to_string();

        assert!(text.contains("GitHub activity"));
        assert!(text.contains("40 fetched"));
        assert!(!text.contains("FAILED"));
    }
}

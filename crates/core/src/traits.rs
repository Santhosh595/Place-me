//! The traits that define the seams between crates.
//!
//! `career-os-connectors` depends on `core` and `db` but never on `api`. `api`
//! depends on everything. That direction is what lets a connector be added
//! without touching a route handler (PRD 6).

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::enums::*;
use crate::error::{ConnectorError, Error, Result};
use crate::ids::*;
use crate::models::*;

/// Configuration and shared clients handed to a connector on every call.
pub struct Ctx {
    /// Resolved user timezone; all date maths happens in this zone.
    pub timezone: chrono_tz::Tz,
    /// Bounded HTTP client. Connectors must use this rather than constructing
    /// their own so outbound concurrency stays capped (PRD 3).
    pub http: reqwest::Client,
    /// Per-source config blob from the `sources` table.
    pub config: serde_json::Value,
    /// Connector id, so a connector can read its own secrets from config.
    pub source_id: SourceId,
    /// Set when `APP_ENV=production`; connectors must never log payload bodies.
    pub production: bool,
}

impl Ctx {
    /// Today's date **in the user's timezone**, not the machine's (F-50).
    pub fn today(&self) -> NaiveDate {
        Utc::now().with_timezone(&self.timezone).date_naive()
    }

    pub fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Health of a source after a run (F-34).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResult {
    pub ok: bool,
    pub item_count: usize,
    pub duration_ms: u64,
    pub detail: Option<String>,
}

/// One raw record as returned by a connector, before normalization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawItem {
    /// Identifier from the upstream source, when it has one.
    pub external_id: Option<String>,
    /// Anything the connector wants to keep for debugging/re-parsing.
    pub payload: serde_json::Value,
}

/// A normalized opportunity, ready for validation and dedupe.
#[derive(Debug, Clone)]
pub struct Normalized {
    pub r#type: OpportunityType,
    pub title: String,
    pub organizer: String,
    pub url: String,
    pub deadline_at: Option<DateTime<Utc>>,
    /// When the source published it, as an ISO `YYYY-MM-DD` date. Distinct from
    /// `deadline_at`: a listing can be open for months with no closing date.
    ///
    /// A date, not an instant: every source states this to the day, and running
    /// it through a timezone would invent a time of day nobody published.
    pub posted_at: Option<String>,
    /// ISO 3166-1 alpha-2, when the source states one. `None` when it did not.
    ///
    /// Never inferred from an organizer name: an Indian-sounding company can
    /// hire anywhere, and a filter built on that guess is confidently wrong.
    pub country: Option<String>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub location: Option<String>,
    pub remote: bool,
    pub prize: Option<String>,
    pub eligibility: Option<String>,
    pub skills: Vec<String>,
    pub external_id: Option<String>,
    /// Set when a date was present but ambiguous (e.g. `03/04/2026`). The item
    /// still normalizes, but `ambiguous_date` is recorded so a human can check
    /// it rather than the guess silently winning (F-39).
    pub ambiguous_date: Option<String>,
    pub raw: serde_json::Value,
}

impl Normalized {
    /// A blank shell for connectors to fill in.
    pub fn blank() -> Self {
        Self {
            r#type: OpportunityType::Event,
            title: String::new(),
            organizer: String::new(),
            url: String::new(),
            deadline_at: None,
            posted_at: None,
            country: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            external_id: None,
            ambiguous_date: None,
            raw: serde_json::Value::Null,
        }
    }
}

/// A connector to one upstream data source (PRD 6).
///
/// Adding a connector must require edits only inside `crates/connectors` plus
/// one registration line.
#[async_trait]
pub trait Connector: Send + Sync {
    /// Stable identifier, matching the connector module name.
    fn id(&self) -> &'static str;

    fn kind(&self) -> ConnectorKind;

    /// Default cron expression, used when a source row has no schedule.
    fn default_schedule(&self) -> &'static str;

    fn requires_auth(&self) -> bool;

    /// The only method allowed to touch the network.
    async fn fetch(&self, ctx: &Ctx) -> std::result::Result<Vec<RawItem>, ConnectorError>;

    /// Pure transformation; must be unit-testable against committed fixtures
    /// with no network (PRD 6, Section 9.2).
    fn normalize(
        &self,
        raw: RawItem,
    ) -> std::result::Result<Normalized, crate::error::NormalizeError>;

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult;
}

/// A notification adapter (PRD 6).
#[async_trait]
pub trait Notifier: Send + Sync {
    fn channel(&self) -> Channel;

    /// Sends and reports whether it succeeded. Implementations must not retry
    /// internally — the job runner owns retry/backoff (F-14).
    async fn send(&self, ctx: &NotifyCtx, message: &Notification)
        -> std::result::Result<(), Error>;
}

/// Shared state for a notification send.
pub struct NotifyCtx {
    pub http: reqwest::Client,
    pub config: serde_json::Value,
}

/// A rendered notification, ready for any channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    pub title: String,
    pub body: String,
    /// HTML alternative for email (F-56).
    pub html: Option<String>,
    /// Stable hash of the semantic content; used to suppress duplicate sends
    /// inside the dedupe window (F-61).
    pub payload_hash: String,
    pub kind: String,
}

/// Repository of opportunities. Implemented by `career-os-db`; consumed by
/// `pipeline`, `api` and `jobs`.
#[async_trait]
pub trait OpportunityRepo: Send + Sync {
    async fn get(&self, id: OpportunityId) -> Result<Opportunity>;
    async fn insert(&self, opp: &Opportunity) -> Result<()>;
    async fn update(&self, opp: &Opportunity) -> Result<()>;
    async fn list(
        &self,
        filter: &OpportunityFilter,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<Page<Opportunity>>;
    async fn live(&self, now: DateTime<Utc>, limit: u32) -> Result<Vec<Opportunity>>;
    async fn needs_date(&self, limit: u32) -> Result<Vec<Opportunity>>;
    async fn find_by_canonical_url(&self, canonical: &str) -> Result<Option<Opportunity>>;
    async fn archive_expired(&self, now: DateTime<Utc>) -> Result<u64>;
    async fn count_by_status(&self) -> Result<Vec<(OpportunityStatus, i64)>>;
    async fn all_sources(&self) -> Result<Vec<SourceId>>;
}

/// Repository of activity rows.
#[async_trait]
pub trait ActivityRepo: Send + Sync {
    async fn record(&self, source: ActivitySource, date: NaiveDate, count: i64) -> Result<()>;
    async fn list_since(&self, since: NaiveDate) -> Result<Vec<Activity>>;
    async fn active_days(
        &self,
        source: Option<ActivitySource>,
    ) -> Result<Vec<(ActivitySource, NaiveDate)>>;
}

/// Skill storage.
#[async_trait]
pub trait SkillRepo: Send + Sync {
    async fn list(&self) -> Result<Vec<Skill>>;
    async fn get(&self, id: SkillId) -> Result<Skill>;
    async fn upsert(&self, skill: &Skill) -> Result<()>;
    async fn delete(&self, id: SkillId) -> Result<()>;
}

/// Resource storage.
#[async_trait]
pub trait ResourceRepo: Send + Sync {
    async fn list(&self) -> Result<Vec<Resource>>;
    async fn get(&self, id: ResourceId) -> Result<Resource>;
    async fn find_by_url(&self, url: &str) -> Result<Option<Resource>>;
    async fn upsert(&self, resource: &Resource) -> Result<()>;
    async fn delete(&self, id: ResourceId) -> Result<()>;
}

/// Source registry.
#[async_trait]
pub trait SourceRepo: Send + Sync {
    async fn list(&self) -> Result<Vec<Source>>;
    async fn get(&self, id: SourceId) -> Result<Source>;
    async fn upsert(&self, source: &Source) -> Result<()>;
    async fn record_run(
        &self,
        id: SourceId,
        outcome: std::result::Result<(), String>,
    ) -> Result<()>;
    async fn health(&self) -> Result<Vec<(String, SourceHealth)>>;
}

/// Reminder storage.
#[async_trait]
pub trait ReminderRepo: Send + Sync {
    async fn list(&self, include_terminal: bool) -> Result<Vec<Reminder>>;
    async fn get(&self, id: ReminderId) -> Result<Reminder>;
    async fn upsert(&self, reminder: &Reminder) -> Result<()>;
    async fn delete(&self, id: ReminderId) -> Result<bool>;
    async fn due(&self, now: DateTime<Utc>, limit: u32) -> Result<Vec<Reminder>>;
}

/// Job-queue storage (F-12).
#[async_trait]
pub trait JobRepo: Send + Sync {
    async fn enqueue(
        &self,
        kind: JobKind,
        payload: serde_json::Value,
        run_at: DateTime<Utc>,
    ) -> Result<JobId>;
    /// Atomically claims up to `limit` due jobs, marking them `running`.
    /// Must not hand the same job to two workers (F-15).
    async fn claim(&self, limit: u32, now: DateTime<Utc>) -> Result<Vec<Job>>;
    async fn complete(&self, id: JobId, outcome: std::result::Result<(), String>) -> Result<()>;
    async fn list(&self, limit: u32) -> Result<Vec<Job>>;
    async fn depth(&self) -> Result<i64>;
    /// Clears locks older than `stale_after`, recovering jobs orphaned by a crash
    /// (F-12).
    async fn recover_stale(&self, stale_before: DateTime<Utc>) -> Result<u64>;
}

/// Audit log (F-67).
#[async_trait]
/// The application tracker (F-29).
#[async_trait]
pub trait ApplicationRepo: Send + Sync {
    async fn list(&self) -> Result<Vec<Application>>;
    /// Idempotent: applying to an opportunity twice returns the existing row.
    async fn create(&self, input: &ApplicationInput) -> Result<Application>;
    /// Applies the transition table (rule 4): forward moves are allowed,
    /// backwards moves and jumps need `force`, and a forced move is marked on
    /// the row and in the event log.
    async fn set_status(
        &self,
        id: ApplicationId,
        status: ApplicationStatus,
        force: bool,
    ) -> Result<Application>;
    async fn delete(&self, id: ApplicationId) -> Result<()>;
}

/// Progress goals (F-53).
#[async_trait]
pub trait GoalRepo: Send + Sync {
    async fn list(&self) -> Result<Vec<Goal>>;
    async fn create(&self, input: &GoalInput) -> Result<Goal>;
    async fn delete(&self, id: GoalId) -> Result<()>;
}

#[async_trait]
pub trait AuditRepo: Send + Sync {
    async fn record(
        &self,
        actor: &Actor,
        action: &str,
        entity: &str,
        entity_id: &str,
        diff: Option<serde_json::Value>,
    ) -> Result<()>;
    async fn recent(&self, limit: u32) -> Result<Vec<AuditEntry>>;
}

/// Batch upsert sink used by the pipeline's final stage.
#[async_trait]
pub trait UpsertSink: Send + Sync {
    /// Inserts or refreshes a batch in one transaction (PRD 6 pipeline).
    async fn upsert_batch(&self, opps: &[Opportunity]) -> Result<UpsertStats>;
}

/// Records rejects. Implemented by the db crate.
///
/// Declared here rather than in `pipeline` so `db` can implement it without
/// depending on `pipeline`. The dependency runs core <- pipeline <- db, and
/// putting this in pipeline would have forced it to run the other way.
#[async_trait::async_trait]
pub trait RejectSink: Send + Sync {
    async fn record(
        &self,
        source_id: SourceId,
        reason: RejectReason,
        detail: &str,
        raw: &serde_json::Value,
    ) -> Result<()>;
}

/// What a batch upsert actually did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpsertStats {
    pub inserted: u64,
    pub updated: u64,
    pub skipped: u64,
}

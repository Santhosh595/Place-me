//! Entity structs. These are the shapes the API serves, the pipeline produces
//! and the database stores.
//!
//! Field names are camelCase on the wire (`#[serde(rename_all = "camelCase")]`)
//! so the existing Next.js frontend consumes them without a mapping layer.
//! Column names in SQLite stay snake_case; the repository layer maps explicitly
//! rather than relying on a derive, so a column rename cannot silently change
//! the JSON.

use crate::location::LocationBucket;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::enums::*;
use crate::ids::*;

/// The single local profile (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: ProfileId,
    pub name: String,
    pub college: String,
    pub target_roles: Vec<String>,
    pub target_locations: Vec<String>,
    pub remote_ok: bool,
    /// IANA timezone, e.g. `Asia/Kolkata`. Streaks and quiet hours are computed
    /// against this, never the machine timezone (PRD 5).
    pub timezone: String,
    /// ISO 3166-1 alpha-2 home country picked on first run
    /// (`crates/core/src/regions.rs`). Absent until chosen: an existing
    /// install that never picked one keeps the legacy India-first
    /// behaviour rather than being relabelled.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub home_country: Option<String>,
    pub graduation_year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goals_text: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilePatch {
    pub name: Option<String>,
    pub college: Option<String>,
    pub target_roles: Option<Vec<String>>,
    pub target_locations: Option<Vec<String>>,
    pub remote_ok: Option<bool>,
    pub timezone: Option<String>,
    /// `Some(Some(code))` sets the home country, `Some(None)` clears it
    /// back to undecided, `None` leaves it alone -- the same nested-option
    /// shape `graduation_year` uses, because "clear this" and "do not
    /// touch this" must be distinguishable on the wire.
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub home_country: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub graduation_year: Option<Option<i32>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub goals_text: Option<Option<String>>,
}

/// A tracked skill (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: SkillId,
    pub name: String,
    pub category: String,
    pub status: SkillStatus,
    /// 0-5 (PRD 7 allows 0; the frontend's `level` is 1-5, so 0 renders as
    /// "not yet started" rather than clamping).
    pub level: i64,
    pub target_date: Option<String>,
    pub notes: Option<String>,
    pub source: SkillSource,
    /// Stamped on the FIRST transition to `done`; cleared on un-mark. A fact
    /// about when something happened, never a counter.
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// `POST /skills` body.
///
/// Every field except the name is optional and defaulted. A create payload is not a
/// stored entity: requiring `status` and `category` on every call means a client
/// that only wants to add "Rust" must invent values for both, and one that sends a
/// wrong category fights the taxonomy. Serde defaults the two the repository
/// derives anyway (`category` from the taxonomy, `status` to to-learn) and leaves
/// the rest genuinely optional.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInput {
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub status: SkillStatus,
    pub level: Option<i64>,
    /// `YYYY-MM-DD`. A string rather than a `NaiveDate` so the JSON shape and the
    /// OpenAPI schema agree by construction.
    pub target_date: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub source: SkillSource,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPatch {
    pub name: Option<String>,
    pub category: Option<String>,
    pub status: Option<SkillStatus>,
    pub level: Option<i64>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub target_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub notes: Option<Option<String>>,
}

/// A saved learning resource (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub id: ResourceId,
    pub url: String,
    pub title: String,
    pub description: Option<String>,
    pub r#type: ResourceType,
    pub skill_tags: Vec<String>,
    pub status: ResourceStatus,
    pub favicon: Option<String>,
    pub last_checked_at: Option<String>,
    pub link_ok: Option<bool>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceInput {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub r#type: Option<ResourceType>,
    #[serde(default)]
    pub skill_tags: Vec<String>,
    pub status: Option<ResourceStatus>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourcePatch {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub description: Option<Option<String>>,
    pub r#type: Option<ResourceType>,
    pub skill_tags: Option<Vec<String>>,
    pub status: Option<ResourceStatus>,
}

/// An opportunity (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Opportunity {
    pub id: OpportunityId,
    pub r#type: OpportunityType,
    pub title: String,
    pub organizer: String,
    pub url: String,
    /// Deduplicated, normalized URL. Unique across the table (PRD 7 indexes).
    pub canonical_url: String,
    /// UTC instant. `None` means the source gave us no usable date, which puts
    /// the row in `NeedsDate` rather than the live feed (F-38).
    pub deadline_at: Option<String>,
    pub starts_at: Option<String>,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub remote: bool,
    pub prize: Option<String>,
    pub eligibility: Option<String>,
    pub skills: Vec<String>,
    pub source_id: SourceId,
    /// Identifier assigned by the upstream source, when it has one.
    pub external_id: Option<String>,
    pub status: OpportunityStatus,
    pub relevance_score: Option<f64>,
    pub verified: Verified,
    pub first_seen_at: String,
    pub last_seen_at: String,
    /// When the SOURCE published it, as an ISO date. `None` when the source gave
    /// nothing usable; never derived from `first_seen_at`.
    pub posted_at: Option<String>,
    /// ISO 3166-1 alpha-2 country code when the source gave one. `None` when it
    /// did not; never guessed from the organizer name.
    pub country: Option<String>,
    /// Verbatim upstream payload, kept for debugging rejects and re-parsing when
    /// a connector's `normalize` improves.
    pub raw: Option<serde_json::Value>,
}

impl Opportunity {
    /// The wire value of the instant that decides whether this item is still
    /// live: the deadline, falling back to the end date for events that have no
    /// deadline. Returned borrowed; use [`parse_instant_field`] for the typed
    /// form.
    pub fn expiry_wire(&self) -> Option<&str> {
        self.deadline_at.as_deref().or(self.ends_at.as_deref())
    }

    /// The expiry instant, parsed. `None` when absent **or unparseable**, so a
    /// corrupt value degrades to "needs review" instead of breaking a listing.
    pub fn expiry_at(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        self.expiry_wire().and_then(|s| s.parse().ok())
    }

    /// Whether the item may appear in live endpoints (F-37).
    pub fn is_live_at(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        if !self.status.is_live() {
            return false;
        }
        // An undated item is never "live" even if its status says active; that
        // combination is a bug, and treating it as live would put an undated
        // row in the feed.
        match self.expiry_at() {
            Some(t) => t >= now,
            None => false,
        }
    }
}

/// Filter for `GET /opportunities` (F-35, F-41).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityFilter {
    pub r#type: Option<OpportunityType>,
    pub status: Option<OpportunityStatus>,
    pub source_id: Option<SourceId>,
    pub remote_only: Option<bool>,
    pub search: Option<String>,
    /// Include items with no date (the `needs_date` queue) instead of only live
    /// items. Defaults to false so the default feed never shows undated rows.
    pub include_needs_date: Option<bool>,
    /// Upper bound on days-until-deadline.
    pub closing_within_days: Option<i64>,
    pub verified: Option<Verified>,
    /// Canonical skill names to match, OR-ed. Empty means "do not filter on
    /// skills".
    ///
    /// OR rather than AND because that is what a multi-select filter means to
    /// the person using it: picking cybersecurity AND cloud and getting back
    /// the two or three rows that list both is not what anybody expects from a
    /// filter bar. Written as `IN (...)` rather than N `EXISTS` clauses so the
    /// query plan stays a single index probe on the skills column.
    pub skills: Vec<String>,
    /// Company / organiser substring, case-insensitive. Separate from `search`,
    /// which is full-text across everything: picking a company is a filter
    /// choice, and typing one into a search box is a query.
    pub organizer: Option<String>,
    /// Where it is: India, Remote or International.
    ///
    /// A PARTITION — the three values never overlap and always cover the feed,
    /// which is what lets the four tab counts sum to the total. `None` means no
    /// filter, which is the `All` tab. The rule is
    /// `core::location::bucket`, and the SQL behind it is generated from the
    /// same constants; see that module for the ordering and for why Remote is
    /// checked before India.
    pub bucket: Option<LocationBucket>,
}

/// A coding-activity record; unique on `(source, date)` (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: ActivityId,
    pub source: ActivitySource,
    pub date: String,
    pub count: i64,
    pub details: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RepoCacheEntry {
    pub id: RepoId,
    pub name: String,
    pub language: Option<String>,
    pub stars: Option<i64>,
    pub pushed_at: Option<String>,
    pub topics: Vec<String>,
}

/// A reminder (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: ReminderId,
    pub target_type: ReminderTargetType,
    pub target_id: String,
    pub due_at: String,
    pub channel: Channel,
    pub status: ReminderStatus,
    pub attempts: i64,
    pub last_error: Option<String>,
    /// Makes reminder creation idempotent (F-54): re-running the generator must
    /// not stack duplicate reminders for the same opportunity/offset.
    pub dedupe_key: String,
    pub created_at: String,
    pub updated_at: String,
}

/// `POST /reminders` body.
///
/// A create payload rather than the stored [`Reminder`], so the client does not have
/// to invent an id, timestamps or an attempt count that the server owns.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderInput {
    pub target_type: ReminderTargetType,
    pub target_id: String,
    /// ISO-8601 instant.
    pub due_at: String,
    /// Defaults to the in-app channel, which needs no credentials.
    #[serde(default)]
    pub channel: Channel,
    /// Optional; only needed to pre-seed an unusual state.
    #[serde(default)]
    pub status: Option<ReminderStatus>,
    pub dedupe_key: Option<String>,
}

impl ReminderInput {
    /// Builds the row to store.
    ///
    /// `dedupe_key` is derived when the client omits it, because the whole point of
    /// the key is that a re-run must not stack a duplicate — and a client that
    /// forgets to send one would otherwise silently disable that.
    pub fn into_reminder(self) -> Reminder {
        let now = crate::dates::to_wire(chrono::Utc::now());
        let dedupe_key = self
            .dedupe_key
            .unwrap_or_else(|| format!("{}:{}", self.target_type.as_str(), self.target_id));

        Reminder {
            id: ReminderId::new(),
            target_type: self.target_type,
            target_id: self.target_id,
            due_at: self.due_at,
            channel: self.channel,
            status: self.status.unwrap_or_default(),
            attempts: 0,
            last_error: None,
            dedupe_key,
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderPatch {
    pub due_at: Option<String>,
    pub channel: Option<Channel>,
    pub status: Option<ReminderStatus>,
}

/// A configured source (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: SourceId,
    pub r#type: SourceType,
    pub name: String,
    pub enabled: bool,
    /// Cron expression; interpreted in the user's timezone (F-13).
    pub schedule: String,
    pub config: serde_json::Value,
    pub last_run_at: Option<String>,
    pub last_success_at: Option<String>,
    pub last_error: Option<String>,
    pub consecutive_failures: i64,
    pub health: SourceHealth,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePatch {
    pub enabled: Option<bool>,
    pub schedule: Option<String>,
    pub config: Option<serde_json::Value>,
}

/// A queued job (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: JobId,
    pub kind: JobKind,
    pub payload: serde_json::Value,
    pub state: JobState,
    pub run_at: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub locked_at: Option<String>,
    pub created_at: String,
}

/// Application-tracker entry (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub id: ApplicationId,
    pub opportunity_id: Option<OpportunityId>,
    pub company: String,
    pub role: String,
    pub status: ApplicationStatus,
    pub applied_at: Option<String>,
    /// Where the lead came from, exactly as the reader typed it. Optional: an
    /// older row is not guessed into a source.
    pub source: Option<String>,
    /// The growth workspace's resume variant that went out, when the reader
    /// linked one. Stored as an opaque id; no cross-table join is implied.
    pub resume_variant_id: Option<String>,
    pub next_step: Option<String>,
    pub next_step_at: Option<String>,
    pub notes: Option<String>,
    pub links: Vec<String>,
    /// True when the status was moved against the transition table by an
    /// explicit force. Recorded so the history shows it was forced rather
    /// than looking like an ordinary step of the pipeline.
    pub forced: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationInput {
    /// `None` for a manual entry the user typed in themselves, which is why the
    /// one-per-opportunity guard applies only when this is set.
    pub opportunity_id: Option<OpportunityId>,
    pub company: String,
    pub role: String,
    pub status: Option<ApplicationStatus>,
    pub applied_at: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub resume_variant_id: Option<String>,
    pub next_step: Option<String>,
    pub next_step_at: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub links: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationPatch {
    pub status: Option<ApplicationStatus>,
    /// Move against the transition table on purpose. A forced move is recorded
    /// on the row and in the event log, so the history shows it was forced
    /// rather than looking like an ordinary step.
    #[serde(default)]
    pub force: Option<bool>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub applied_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub source: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub resume_variant_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub next_step: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub next_step_at: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::validate::double_option")]
    pub notes: Option<Option<String>>,
    pub links: Option<Vec<String>>,
}

/// A company the user is targeting (PRD 7).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TargetCompany {
    pub id: CompanyId,
    pub name: String,
    pub careers_url: String,
    pub ats: Ats,
    /// Opaque board identifier, e.g. the Greenhouse board token.
    pub board_token: Option<String>,
    pub keywords: Vec<String>,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CareersTarget {
    pub name: String,
    pub careers_url: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// A tracked company, derived from the applications the user has made.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Company {
    pub id: CompanyId,
    pub name: String,
    pub website: Option<String>,
    pub notes: Option<String>,
    pub tier: Option<CompanyTier>,
    /// How many applications the user has against this company. Derived, never
    /// incremented by hand — see the repo for why.
    pub applied_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Partial update for a tracked company.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyPatch {
    pub website: Option<String>,
    pub notes: Option<String>,
    pub tier: Option<CompanyTier>,
}

/// `PATCH /companies`: every field is optional, and `None` leaves it alone.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyInput {
    pub name: String,
    pub website: Option<String>,
    pub notes: Option<String>,
    pub tier: Option<CompanyTier>,
}

fn default_true() -> bool {
    true
}

/// A metric goal, e.g. "300 LeetCode solves by Dec 31" (PRD 7, F-53).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: GoalId,
    pub title: String,
    /// `leetcode_solves`, `github_commits`, `applications`, or `manual`.
    pub metric: String,
    pub target: f64,
    pub period_start: String,
    pub period_end: String,
    /// Cached progress so the digest does not recompute it per request.
    pub progress: f64,
    pub updated_at: String,
}

/// Progress toward a goal as a percentage, clamped to 0..=100.
///
/// Clamped rather than reported raw: a goal can overshoot (100 problems when the
/// target was 80), and "250% complete" is not a thing a progress bar can show.
/// A non-positive target yields 0 instead of dividing by zero.
pub fn percent_complete(goal: &Goal) -> f64 {
    if goal.target <= 0.0 {
        return 0.0;
    }
    ((goal.progress / goal.target) * 100.0).clamp(0.0, 100.0)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalInput {
    pub title: String,
    pub metric: String,
    pub target: f64,
    pub period_start: String,
    pub period_end: String,
}

/// A notification delivery attempt (PRD 7, F-61).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: DeliveryId,
    pub channel: Channel,
    pub kind: String,
    pub payload_hash: String,
    pub status: DeliveryStatus,
    pub error: Option<String>,
    pub sent_at: Option<String>,
}

/// A rejected raw item with its reason (F-35).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Reject {
    pub id: RejectId,
    pub source_id: SourceId,
    pub reason: RejectReason,
    pub detail: Option<String>,
    pub raw: serde_json::Value,
    pub at: String,
}

/// An audit-log row (F-67).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: i64,
    pub at: String,
    pub actor: String,
    pub action: String,
    pub entity: String,
    pub entity_id: String,
    pub diff: Option<serde_json::Value>,
}

/// The `/digest` read model (F-59).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Digest {
    pub date: String,
    pub closing_soon: Vec<Opportunity>,
    pub needs_date: Vec<Opportunity>,
    pub streak_status: Vec<StreakStatus>,
    pub next_learning_task: Option<Skill>,
    pub reminders_due: Vec<Reminder>,
    pub goals_overdue: Vec<Goal>,
}

/// Per-source streak summary (F-50).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreakStatus {
    pub source: ActivitySource,
    pub current: i64,
    pub longest: i64,
    pub active_today: bool,
}

/// Result of one page of a keyset-paginated listing.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Opaque cursor to pass back as `?cursor=`. Absent on the last page.
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

impl<T> Page<T> {
    pub fn single(items: Vec<T>) -> Self {
        Self {
            items,
            next_cursor: None,
            has_more: false,
        }
    }
}
// ------------------------------------------------------------ date helpers
//
// Entity structs carry dates as `String` so the JSON shape is documented by the
// type itself (OpenAPI, and the TypeScript types the frontend already has)
// rather than depending on utoipa's `chrono` feature. These helpers are the
// single conversion point, used by the repositories and the scoring code.

/// Parses a `YYYY-MM-DD` date field.
///
/// # Errors
/// Returns a `Normalize` error naming the field, so a corrupt row surfaces as
/// "skills.target_date is not a date" rather than a bare parse failure.
pub fn parse_date_field(
    entity: &'static str,
    field: &'static str,
    raw: &str,
) -> crate::Result<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|e| crate::Error::Normalize {
        reason: format!("{entity}.{field}: {e}"),
        field: Some(field.to_string()),
    })
}

/// Parses an RFC-3339 instant field. See [`parse_date_field`] for the error
/// contract.
pub fn parse_instant_field(
    entity: &'static str,
    field: &'static str,
    raw: &str,
) -> crate::Result<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&chrono::Utc))
        .map_err(|e| crate::Error::Normalize {
            reason: format!("{entity}.{field}: {e}"),
            field: Some(field.to_string()),
        })
}

/// Canonical wire form for a date field.
pub fn date_wire(d: chrono::NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// Canonical wire form for an instant field.
pub fn instant_wire(t: chrono::DateTime<chrono::Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

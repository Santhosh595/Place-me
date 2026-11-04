//! Domain enums. Each maps to exactly one `TEXT` value in SQLite via
//! `as_str`, and back via `parse_*`.
//!
//! The parsers return `Option`, not `Result`, on purpose: a value that came out
//! of a database we wrote is either a bug or corruption, and both cases are
//! handled the same way by the repository layer (explicit error), never by
//! silently defaulting to a valid-looking variant.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Skill lifecycle (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkillStatus {
    /// The default for a newly added skill: nothing has been started yet, and a
    /// `POST /skills` that omits the field should not claim otherwise.
    #[default]
    ToLearn,
    Learning,
    Done,
}

impl SkillStatus {
    pub const ALL: [Self; 3] = [Self::ToLearn, Self::Learning, Self::Done];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToLearn => "to-learn",
            Self::Learning => "learning",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "to-learn" => Some(Self::ToLearn),
            "learning" => Some(Self::Learning),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

/// Where a skill row came from (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum SkillSource {
    #[default]
    Manual,
    Github,
    Inferred,
}

impl SkillSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Github => "github",
            Self::Inferred => "inferred",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "manual" => Some(Self::Manual),
            "github" => Some(Self::Github),
            "inferred" => Some(Self::Inferred),
            _ => None,
        }
    }
}

/// Opportunity kind (PRD 7). Wider than the frontend's four — `job`, `ctf`,
/// `summit` and `contest` exist so upstream feeds do not have to be coerced
/// into `event` and lose information.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum OpportunityType {
    Internship,
    Job,
    Hackathon,
    Ctf,
    Event,
    Summit,
    Perk,
    Contest,
}

impl OpportunityType {
    pub const ALL: [Self; 8] = [
        Self::Internship,
        Self::Job,
        Self::Hackathon,
        Self::Ctf,
        Self::Event,
        Self::Summit,
        Self::Perk,
        Self::Contest,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Internship => "internship",
            Self::Job => "job",
            Self::Hackathon => "hackathon",
            Self::Ctf => "ctf",
            Self::Event => "event",
            Self::Summit => "summit",
            Self::Perk => "perk",
            Self::Contest => "contest",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "internship" => Some(Self::Internship),
            "job" => Some(Self::Job),
            "hackathon" => Some(Self::Hackathon),
            "ctf" => Some(Self::Ctf),
            "event" => Some(Self::Event),
            "summit" => Some(Self::Summit),
            "perk" => Some(Self::Perk),
            "contest" => Some(Self::Contest),
            _ => None,
        }
    }
}

/// Opportunity lifecycle (PRD 7).
///
/// `NeedsDate` is the queue PRD 5.2 requires: an item the collector could not
/// date is *not* dropped and *not* shown undated in the live feed — it parks
/// here until a human supplies a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpportunityStatus {
    Active,
    Archived,
    NeedsDate,
    Applied,
    Saved,
    Dismissed,
}

impl OpportunityStatus {
    pub const ALL: [Self; 6] = [
        Self::Active,
        Self::Archived,
        Self::NeedsDate,
        Self::Applied,
        Self::Saved,
        Self::Dismissed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
            Self::NeedsDate => "needs_date",
            Self::Applied => "applied",
            Self::Saved => "saved",
            Self::Dismissed => "dismissed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(Self::Active),
            "archived" => Some(Self::Archived),
            "needs_date" => Some(Self::NeedsDate),
            "applied" => Some(Self::Applied),
            "saved" => Some(Self::Saved),
            "dismissed" => Some(Self::Dismissed),
            _ => None,
        }
    }

    /// Whether the item may appear in live endpoints (F-37).
    pub fn is_live(self) -> bool {
        matches!(self, Self::Active | Self::Applied | Self::Saved)
    }
}

/// Link verification result (PRD 7, F-42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Verified {
    Unverified,
    Ok,
    Dead,
}

impl Verified {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::Ok => "ok",
            Self::Dead => "dead",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "unverified" => Some(Self::Unverified),
            "ok" => Some(Self::Ok),
            "dead" => Some(Self::Dead),
            _ => None,
        }
    }
}

/// Resource reading status (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResourceStatus {
    #[default]
    Unread,
    Reading,
    Done,
}

impl ResourceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Reading => "reading",
            Self::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "unread" => Some(Self::Unread),
            "reading" => Some(Self::Reading),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

/// Resource kind (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResourceType {
    Course,
    Article,
    Video,
    Repo,
    Book,
    #[default]
    Other,
}

impl ResourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Course => "course",
            Self::Article => "article",
            Self::Video => "video",
            Self::Repo => "repo",
            Self::Book => "book",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "course" => Some(Self::Course),
            "article" => Some(Self::Article),
            "video" => Some(Self::Video),
            "repo" => Some(Self::Repo),
            "book" => Some(Self::Book),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Activity provider (PRD 7).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ActivitySource {
    Github,
    Leetcode,
    Picoctf,
    Manual,
}

impl ActivitySource {
    pub const ALL: [Self; 4] = [Self::Github, Self::Leetcode, Self::Picoctf, Self::Manual];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Leetcode => "leetcode",
            Self::Picoctf => "picoctf",
            Self::Manual => "manual",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "github" => Some(Self::Github),
            "leetcode" => Some(Self::Leetcode),
            "picoctf" => Some(Self::Picoctf),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// What a reminder points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReminderTargetType {
    Opportunity,
    Skill,
    Habit,
    Application,
    Goal,
}

impl ReminderTargetType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opportunity => "opportunity",
            Self::Skill => "skill",
            Self::Habit => "habit",
            Self::Application => "application",
            Self::Goal => "goal",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "opportunity" => Some(Self::Opportunity),
            "skill" => Some(Self::Skill),
            "habit" => Some(Self::Habit),
            "application" => Some(Self::Application),
            "goal" => Some(Self::Goal),
            _ => None,
        }
    }
}

/// Delivery channel (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Email,
    Telegram,
    Discord,
    Ntfy,
    Webhook,
    #[default]
    InApp,
}

impl Channel {
    pub const ALL: [Self; 6] = [
        Self::Email,
        Self::Telegram,
        Self::Discord,
        Self::Ntfy,
        Self::Webhook,
        Self::InApp,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Telegram => "telegram",
            Self::Discord => "discord",
            Self::Ntfy => "ntfy",
            Self::Webhook => "webhook",
            Self::InApp => "in_app",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "email" => Some(Self::Email),
            "telegram" => Some(Self::Telegram),
            "discord" => Some(Self::Discord),
            "ntfy" => Some(Self::Ntfy),
            "webhook" => Some(Self::Webhook),
            "in_app" => Some(Self::InApp),
            _ => None,
        }
    }
}

/// Reminder delivery state (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReminderStatus {
    /// A new reminder starts queued; the other states are outcomes.
    #[default]
    Queued,
    Sent,
    Failed,
    Cancelled,
}

impl ReminderStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "sent" => Some(Self::Sent),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

/// Configured source kind (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceType {
    Github,
    Leetcode,
    Picoctf,
    Ctftime,
    Rss,
    Scrape,
    Import,
    Ats,
    /// Scraped New-Grad-Positions (SimplifyJobs).
    Simplifyjobs,
    Unstop,
    Devfolio,
    Devpost,
    Mlh,
    Internshala,
    /// Remotive's public remote-job API.
    Remotive,
    /// Arbeitnow's public job-board API.
    Arbeitnow,
    /// Remote OK's public JSON feed.
    Remoteok,
    /// Jobicy's public remote-job API.
    Jobicy,
    /// Himalayas' public remote-job API.
    Himalayas,
    /// Working Nomads' public JSON feed.
    Workingnomads,
    /// A curated list of official student programmes.
    Studentperks,
    /// Resourify: student discounts, trials, credits and freebies.
    ///
    /// A perk source rather than an opportunity one. Its rows go to the `perks`
    /// table and never touch the opportunities feed.
    Resourify,
}

impl SourceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Leetcode => "leetcode",
            Self::Picoctf => "picoctf",
            Self::Ctftime => "ctftime",
            Self::Rss => "rss",
            Self::Scrape => "scrape",
            Self::Import => "import",
            Self::Ats => "ats",
            Self::Simplifyjobs => "simplifyjobs",
            Self::Unstop => "unstop",
            Self::Devfolio => "devfolio",
            Self::Devpost => "devpost",
            Self::Mlh => "mlh",
            Self::Internshala => "internshala",
            Self::Remotive => "remotive",
            Self::Arbeitnow => "arbeitnow",
            Self::Remoteok => "remoteok",
            Self::Jobicy => "jobicy",
            Self::Himalayas => "himalayas",
            Self::Workingnomads => "workingnomads",
            Self::Studentperks => "studentperks",
            Self::Resourify => "resourify",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "github" => Some(Self::Github),
            "leetcode" => Some(Self::Leetcode),
            "picoctf" => Some(Self::Picoctf),
            "ctftime" => Some(Self::Ctftime),
            "rss" => Some(Self::Rss),
            "scrape" => Some(Self::Scrape),
            "import" => Some(Self::Import),
            "ats" => Some(Self::Ats),
            "simplifyjobs" => Some(Self::Simplifyjobs),
            "unstop" => Some(Self::Unstop),
            "devfolio" => Some(Self::Devfolio),
            "devpost" => Some(Self::Devpost),
            "mlh" => Some(Self::Mlh),
            "internshala" => Some(Self::Internshala),
            "remotive" => Some(Self::Remotive),
            "arbeitnow" => Some(Self::Arbeitnow),
            "remoteok" => Some(Self::Remoteok),
            "jobicy" => Some(Self::Jobicy),
            "himalayas" => Some(Self::Himalayas),
            "workingnomads" => Some(Self::Workingnomads),
            "studentperks" => Some(Self::Studentperks),
            "resourify" => Some(Self::Resourify),
            _ => None,
        }
    }
}

/// How much attention a tracked company deserves (F-41).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum CompanyTier {
    Dream,
    Target,
    Opportunistic,
    /// Discovered automatically, not chosen by the user.
    Unreviewed,
}

impl CompanyTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dream => "dream",
            Self::Target => "target",
            Self::Opportunistic => "opportunistic",
            Self::Unreviewed => "unreviewed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "dream" => Some(Self::Dream),
            "target" => Some(Self::Target),
            "opportunistic" => Some(Self::Opportunistic),
            "unreviewed" => Some(Self::Unreviewed),
            _ => None,
        }
    }
}

/// Health of a source, as surfaced by `/sources` and `/verify` (F-34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SourceHealth {
    Ok,
    /// Enabled but never successfully synced, so it has no data yet.
    Stale,
    Degraded,
    Failing,
    Disabled,
}

impl SourceHealth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Stale => "stale",
            Self::Degraded => "degraded",
            Self::Failing => "failing",
            Self::Disabled => "disabled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ok" => Some(Self::Ok),
            "stale" => Some(Self::Stale),
            "degraded" => Some(Self::Degraded),
            "failing" => Some(Self::Failing),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// What a connector produces (PRD 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    Activity,
    Opportunity,
    /// Produces `perks` rows rather than `opportunities`.
    ///
    /// A separate kind rather than a flag on the opportunity path: the two are
    /// stored in different tables, scored differently, and never share a query.
    Perk,
}

impl ConnectorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Opportunity => "opportunity",
            Self::Perk => "perk",
        }
    }
}

/// Queue job kind (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Sync,
    Notify,
    VerifyLinks,
    Digest,
    Prune,
    /// Weekly re-analysis of stale trust verdicts.
    TrustRecheck,
    /// Fill an application form in the local browser and leave it for review.
    PrepareApplication,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Notify => "notify",
            Self::VerifyLinks => "verify_links",
            Self::Digest => "digest",
            Self::Prune => "prune",
            Self::TrustRecheck => "trust_recheck",
            Self::PrepareApplication => "prepare_application",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "sync" => Some(Self::Sync),
            "notify" => Some(Self::Notify),
            "verify_links" => Some(Self::VerifyLinks),
            "digest" => Some(Self::Digest),
            "prune" => Some(Self::Prune),
            "trust_recheck" => Some(Self::TrustRecheck),
            "prepare_application" => Some(Self::PrepareApplication),
            _ => None,
        }
    }
}

/// Job lifecycle state (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
}

impl JobState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// Application-tracker stage (PRD 7).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationStatus {
    /// The default for a new entry, matching the column default: a tracked role the
    /// user has not applied to yet.
    #[default]
    Wishlist,
    Applied,
    OnlineAssessment,
    Interview,
    Offer,
    Rejected,
    Withdrawn,
}

impl ApplicationStatus {
    pub const ALL: [Self; 7] = [
        Self::Wishlist,
        Self::Applied,
        Self::OnlineAssessment,
        Self::Interview,
        Self::Offer,
        Self::Rejected,
        Self::Withdrawn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wishlist => "wishlist",
            Self::Applied => "applied",
            Self::OnlineAssessment => "oa",
            Self::Interview => "interview",
            Self::Offer => "offer",
            Self::Rejected => "rejected",
            Self::Withdrawn => "withdrawn",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "wishlist" => Some(Self::Wishlist),
            "applied" => Some(Self::Applied),
            "oa" => Some(Self::OnlineAssessment),
            "interview" => Some(Self::Interview),
            "offer" => Some(Self::Offer),
            "rejected" => Some(Self::Rejected),
            "withdrawn" => Some(Self::Withdrawn),
            _ => None,
        }
    }

    /// Whether the process is still live — drives which applications the digest
    /// treats as needing a next step.
    ///
    /// An `Offer` counts as closed: the outcome is settled, so the digest should
    /// stop prompting for a next step.
    pub fn is_open(self) -> bool {
        !matches!(self, Self::Rejected | Self::Withdrawn | Self::Offer)
    }

    /// Whether the outcome is final and the row must not move again.
    ///
    /// Distinct from [`Self::is_open`]: an `Offer` is settled but not refused, so it
    /// is terminal for tracking purposes while still being a success the user may
    /// want to record against.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Rejected | Self::Withdrawn | Self::Offer)
    }
}

/// Applicant tracking system for a target company (PRD 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum Ats {
    Greenhouse,
    Lever,
    Ashby,
    Workable,
    #[default]
    Custom,
}

impl Ats {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Greenhouse => "greenhouse",
            Self::Lever => "lever",
            Self::Ashby => "ashby",
            Self::Workable => "workable",
            Self::Custom => "custom",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "greenhouse" => Some(Self::Greenhouse),
            "lever" => Some(Self::Lever),
            "ashby" => Some(Self::Ashby),
            "workable" => Some(Self::Workable),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// Best-effort ATS detection from a careers URL (F-63).
    ///
    /// Pure string matching on the host, so it is trivially testable and never
    /// makes a network call. Unknown hosts fall back to `Custom`, which the
    /// connector treats as "manual import" rather than guessing.
    pub fn detect_from_url(url: &str) -> Self {
        let lower = url.to_ascii_lowercase();
        let host = lower
            .split("://")
            .nth(1)
            .unwrap_or(&lower)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");

        if host.contains("greenhouse.io") || host.contains("greenhouse.com") {
            Self::Greenhouse
        } else if host.contains("lever.co") {
            Self::Lever
        } else if host.contains("ashbyhq.com") {
            Self::Ashby
        } else if host.contains("workable.com") {
            Self::Workable
        } else {
            Self::Custom
        }
    }
}

/// Delivery outcome (PRD 7, F-61).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    Sent,
    Failed,
    Deduped,
}

impl DeliveryStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::Deduped => "deduped",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "sent" => Some(Self::Sent),
            "failed" => Some(Self::Failed),
            "deduped" => Some(Self::Deduped),
            _ => None,
        }
    }
}

/// Reason an item was rejected by the pipeline (F-35).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    MissingTitle,
    MissingUrl,
    UnparseableDate,
    AmbiguousDate,
    InvalidType,
    InvalidStatus,
    Duplicate,
    BlockedSource,
    MalformedRecord,
}

impl RejectReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MissingTitle => "missing_title",
            Self::MissingUrl => "missing_url",
            Self::UnparseableDate => "unparseable_date",
            Self::AmbiguousDate => "ambiguous_date",
            Self::InvalidType => "invalid_type",
            Self::InvalidStatus => "invalid_status",
            Self::Duplicate => "duplicate",
            Self::BlockedSource => "blocked_source",
            Self::MalformedRecord => "malformed_record",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "missing_title" => Some(Self::MissingTitle),
            "missing_url" => Some(Self::MissingUrl),
            "unparseable_date" => Some(Self::UnparseableDate),
            "ambiguous_date" => Some(Self::AmbiguousDate),
            "invalid_type" => Some(Self::InvalidType),
            "invalid_status" => Some(Self::InvalidStatus),
            "duplicate" => Some(Self::Duplicate),
            "blocked_source" => Some(Self::BlockedSource),
            "malformed_record" => Some(Self::MalformedRecord),
            _ => None,
        }
    }
}

/// A string-parsed enum.
///
/// Every wire enum implements this so route handlers can share one
/// `parse_enum` helper instead of writing a `match` per parameter. Returning
/// `Option` rather than `Result` keeps the impl a one-liner and lets the caller
/// attach the field name that failed.
pub trait Parse: Sized + Copy {
    fn parse(raw: &str) -> Option<Self>;
}

impl Parse for SkillStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for SkillSource {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for OpportunityType {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for OpportunityStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for Verified {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ResourceStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ResourceType {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ActivitySource {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ReminderTargetType {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for Channel {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ReminderStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for SourceType {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for CompanyTier {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for SourceHealth {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for JobKind {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for JobState {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for ApplicationStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for Ats {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for DeliveryStatus {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

impl Parse for RejectReason {
    fn parse(raw: &str) -> Option<Self> {
        Self::parse(raw)
    }
}

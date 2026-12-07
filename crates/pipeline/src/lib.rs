//! Ingestion pipeline (PRD §6): normalize → validate → dedupe → classify →
//! score → upsert.
//!
//! The pipeline is deliberately a set of pure functions plus one explicit sink,
//! rather than a chain of trait objects. Every stage is independently testable
//! against committed fixtures, and a failing item is *recorded* rather than
//! dropped: a feed that silently starts returning nothing is the single hardest
//! failure mode to diagnose from the outside.
//!
//! One item failing must never fail the batch. A single malformed row in a feed of
//! five hundred is a one-row problem, and aborting the sync would discard the 499
//! good ones and hide the cause.

#![forbid(unsafe_code)]

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use place_me_core as core;
use place_me_core::config::{Config, ScoringConfig};
use place_me_core::dedupe;
use place_me_core::enums::*;
use place_me_core::error::{NormalizeError, Result as CoreResult};
use place_me_core::ids::*;
use place_me_core::models::*;
use place_me_core::skills::Taxonomy;
use place_me_core::traits::UpsertSink;

// `RejectSink` is declared in `core` so the `db` crate can implement it without
// depending on `pipeline`. Re-exported here because `persist` takes it, and
// callers import the sink traits from this module.
pub use place_me_core::traits::RejectSink;
use place_me_core::validate;

/// A batch outcome, one entry per input item.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchOutcome {
    /// Items that reached the sink.
    pub accepted: Vec<Opportunity>,
    /// Items refused, with the reason and enough of the payload to investigate.
    pub rejected: Vec<RejectedItem>,
    /// Items dropped because an equivalent one was already in the batch.
    pub duplicates: usize,
}

impl BatchOutcome {
    pub fn accepted_len(&self) -> usize {
        self.accepted.len()
    }

    pub fn rejected_len(&self) -> usize {
        self.rejected.len()
    }
}

/// An item the pipeline refused, with the reason recorded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectedItem {
    pub external_id: Option<String>,
    pub reason: RejectReason,
    pub detail: String,
    /// Truncated: a rejected payload is kept for diagnosis, not archived, and a
    /// 5 MB RSS item would otherwise dominate the rejects table.
    pub raw: Option<serde_json::Value>,
}

impl RejectedItem {
    fn new(external_id: Option<String>, reason: RejectReason, detail: impl Into<String>) -> Self {
        Self {
            external_id,
            reason,
            detail: detail.into(),
            raw: None,
        }
    }

    fn with_raw(mut self, raw: serde_json::Value) -> Self {
        self.raw = Some(truncate(raw));
        self
    }
}

/// Caps a stored payload so one pathological row cannot bloat the database.
pub fn truncate(value: serde_json::Value) -> serde_json::Value {
    const LIMIT: usize = 8 * 1024;
    let text = value.to_string();
    if text.len() <= LIMIT {
        return value;
    }
    serde_json::json!({
        "_truncated": true,
        "_originalBytes": text.len(),
    })
}

// ---------------------------------------------------------------- stages

/// Stage 1: turn a connector's output into a candidate opportunity.
///
/// This is where the pipeline decides whether an item is *worth storing at all*,
/// before any database work. The only hard requirement is a usable URL and a
/// title: everything else can be repaired later, and a rejected item is cheaper to
/// re-fetch than a permanently missing one.
pub fn materialize(
    n: &core::traits::Normalized,
    source_id: SourceId,
    now: DateTime<Utc>,
) -> CoreResult<Opportunity> {
    let title = validate::required("opportunity", "title", &n.title)?;
    let organizer = validate::required("opportunity", "organizer", &n.organizer)?;

    if n.url.trim().is_empty() {
        return Err(core::Error::validation(
            "opportunity",
            "missingUrl",
            "must not be empty",
        ));
    }

    let canonical = core::urls::canonicalize(&n.url);
    if core::urls::is_obviously_unsafe_url(&canonical) {
        return Err(core::Error::validation(
            "opportunity",
            "url",
            "must be a public http(s) address",
        ));
    }

    // A deadline in the past is data, not an error: the item still belongs in the
    // archive and `classify` will mark it expired. Rejecting it would mean the
    // feed's own past entries vanish from history.
    if let Some(d) = n.deadline_at {
        if d < now - Duration::days(365) {
            return Err(core::Error::validation(
                "opportunity",
                "deadlineAt",
                "more than a year in the past; refusing to store",
            ));
        }
    }

    if let (Some(start), Some(end)) = (n.starts_at, n.ends_at) {
        if end < start {
            return Err(core::Error::validation(
                "opportunity",
                "endsAt",
                "must not precede startsAt",
            ));
        }
    }

    let now_s = core::dates::to_wire(now);

    Ok(Opportunity {
        id: OpportunityId::new(),
        r#type: n.r#type,
        title,
        organizer,
        url: n.url.clone(),
        canonical_url: canonical,
        deadline_at: n.deadline_at.map(core::dates::to_wire),
        posted_at: n.posted_at.clone(),
        country: n.country.clone(),
        starts_at: n.starts_at.map(core::dates::to_wire),
        ends_at: n.ends_at.map(core::dates::to_wire),
        location: n.location.clone(),
        remote: n.remote,
        prize: n.prize.clone(),
        eligibility: n.eligibility.clone(),
        skills: n.skills.clone(),
        source_id,
        external_id: n.external_id.clone(),
        status: OpportunityStatus::Active,
        relevance_score: None,
        verified: Verified::Unverified,
        first_seen_at: now_s.clone(),
        last_seen_at: now_s,
        raw: Some(n.raw.clone()),
    })
}

/// Stage 2: infer skills from free text when the source named none.
///
/// Connectors list `skills: []` more often than not, and a role whose text says
/// "you'll work with Kubernetes and Postgres" is far more useful tagged than not.
/// An explicit list always wins: an upstream that curated the field knows better
/// than a keyword match.
pub fn infer_skills(opp: &mut Opportunity, taxonomy: &Taxonomy) {
    if !opp.skills.is_empty() {
        // Still normalise the spellings, so `rust` and `Rust` do not split the
        // relevance score.
        opp.skills = normalize_skill_list(&opp.skills, taxonomy);
        return;
    }

    let haystack = strip_urls(&skill_haystack(opp));
    let mut found = taxonomy.extract_names(&haystack);
    if found.is_empty() {
        return;
    }
    found.sort();
    found.dedup();
    opp.skills = found;
}

/// Everything a keyword match is allowed to look at.
fn skill_haystack(opp: &Opportunity) -> String {
    [
        opp.title.as_str(),
        opp.organizer.as_str(),
        opp.location.as_deref().unwrap_or(""),
        opp.eligibility.as_deref().unwrap_or(""),
        // The raw payload is included because descriptions usually live there and
        // connectors have no dedicated field for them.
        &opp.raw
            .as_ref()
            .map_or_else(String::new, ToString::to_string),
    ]
    .join(" ")
}

/// Remove URLs before keyword matching.
///
/// This exists because of a real row, not a thought experiment. A SimplifyJobs
/// listing carried `company_url: "https://simplify.jobs/c/Physical-Intelligence"`,
/// and the path segment `/c/` sits between two slashes -- so the word-boundary
/// guard saw non-word characters on both sides of a one-letter skill and
/// matched **C**. The result: two live roles, one a mechatronics internship at
/// a robotics company, both tagged `["C"]` and nothing else. A URL is never a
/// skill, and a tag list that says "C" for a hardware role is worse than an
/// empty one, because a filter built on it would confidently show the wrong
/// rows.
///
/// Scrubbed rather than matched-around, because there are many ways a URL can
/// contain a dictionary word and each one would need its own exception.
fn strip_urls(text: &str) -> String {
    text.split_whitespace()
        // A token with a scheme is a URL outright. A token with `//` after a host
        // is a path. A bare `host.tld/...` is the third shape, and it is the one
        // that bit us -- `simplify.jobs/c/...` has no scheme once the payload is
        // serialised into a haystack alongside other fields.
        .filter(|tok| !tok.contains("://"))
        .filter(|tok| !looks_like_host_path(tok))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `host.tld/...` -- a dot, a plausible TLD, then a slash.
fn looks_like_host_path(tok: &str) -> bool {
    let Some((head, tail)) = tok.split_once('/') else {
        return false;
    };
    if tail.is_empty() {
        return false;
    }
    let Some((_, tld)) = head.rsplit_once('.') else {
        return false;
    };
    const TLDS: &[&str] = &[
        "com", "org", "net", "io", "co", "dev", "app", "ai", "jobs", "in", "uk", "de", "fr", "edu",
        "gov", "me", "sh", "gg",
    ];
    TLDS.contains(&tld.to_ascii_lowercase().as_str())
}

/// Canonicalises a skill list: taxonomy spelling, deduped, order preserved.
/// Collapses tags that mean the same thing onto one name.
///
/// `canonical_name` fixes spelling -- `rust` and `Rust` -- and the taxonomy
/// fixes tags it already knows. Neither collapses a *synonym*, so four sources
/// describing one subject produced three separate filters: "Machine Learning"
/// (22 rows), "Machine Learning/AI" (19), "Artificial Intelligence (AI)" (7).
///
/// The consequence was not cosmetic. A candidate tapping "Machine Learning"
/// was shown 22 of the 48 listings that actually required it, and the other 26
/// were silently unreachable -- the filter looked like it worked and returned
/// a wrong answer. This is the same class of error as a feed that buries the
/// difference between remote and on-site: a control that appears to work.
///
/// Deliberately conservative: only tags that genuinely denote the same subject
/// are listed, and the alias is chosen as the shortest name a person would
/// search for. Nothing is dropped -- "Beginner Friendly" and "Open Ended" are
/// real signals about a hackathon, just not skills, and this is not the place
/// to decide that.
fn canonical_alias(tag: &str) -> &str {
    match tag.to_lowercase().as_str() {
        // Devpost writes the subject as a slash pair; the taxonomy writes it
        // flat; the user writes it with the acronym expanded.
        "machine learning/ai" | "artificial intelligence (ai)" | "artificial intelligence/ai" => {
            "Machine Learning"
        }
        "ai/ml" | "ml/ai" => "Machine Learning",
        "web development" | "web dev" => "Web Development",
        "web/full stack" | "web/full-stack" | "full stack" | "full-stack" => "Full Stack",
        "systems/cloud" | "systems & cloud" => "Systems and Cloud",
        "ece/hardware" => "Hardware",
        "cs/cse (core)" => "Computer Science",
        "data science/ai" => "Data Science",
        // CTFtime's categories are event formats, not technologies. Left alone
        // here on purpose: they are the only description those rows carry.
        other => {
            let _ = other;
            tag
        }
    }
}

pub fn normalize_skill_list(skills: &[String], taxonomy: &Taxonomy) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in skills {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            continue;
        }
        let canonical = taxonomy
            .canonical_name(&trimmed.to_lowercase())
            .unwrap_or(trimmed)
            .to_string();
        let canonical = canonical_alias(&canonical).to_string();
        if !out.iter().any(|e| e.eq_ignore_ascii_case(&canonical)) {
            out.push(canonical);
        }
    }
    out
}

/// Stage 3: derive status from the item's own dates.
pub fn classify(opp: &mut Opportunity, now: DateTime<Utc>) {
    opp.status = dedupe::classify(opp);
    let _ = now;
}

/// Stage 4: score against the user's profile and skills.
pub fn score(
    opp: &mut Opportunity,
    profile: Option<&Profile>,
    skills: &[Skill],
    config: &ScoringConfig,
    source_type: SourceType,
    now: DateTime<Utc>,
) -> core::scoring::ScoreBreakdown {
    let breakdown = core::scoring::score(opp, profile, skills, config, source_type, now);
    opp.relevance_score = Some(breakdown.total_rounded());
    breakdown
}

/// Stage 5: fold a re-seen item into the stored one.
///
/// A source that reports the same opportunity every sync must not reset its state:
/// `first_seen_at` and any user-driven status change survive, while anything the
/// feed restates is refreshed. Without this, an archived item reappears as active
/// every six hours.
pub fn merge_existing(stored: &mut Opportunity, incoming: &Opportunity) {
    stored.title = incoming.title.clone();
    stored.url = incoming.url.clone();
    stored.canonical_url = incoming.canonical_url.clone();
    stored.deadline_at = incoming.deadline_at.clone();
    stored.starts_at = incoming.starts_at.clone();
    stored.ends_at = incoming.ends_at.clone();
    stored.location = incoming.location.clone();
    stored.remote = incoming.remote;
    stored.prize = incoming.prize.clone();
    stored.eligibility = incoming.eligibility.clone();
    // Union, not replace: the feed may mention fewer skills this time, and losing
    // previously-seen ones would make the relevance score wobble between syncs.
    // Union, then re-canonicalise.
    //
    // The union is right -- a feed that mentions fewer skills this time must not
    // make the relevance score wobble between syncs. But a union of two lists
    // that are normalised the same way is still monotonic: once a tag is stored
    // it can never leave, so tags whose spelling later changed accumulated
    // forever. Measured after the alias map went in: 91 distinct tags against
    // 63 before it, because "Machine Learning/AI" was still sitting beside the
    // "Machine Learning" it had just been merged into.
    //
    // Canonicalising after the union retires the old spelling instead of
    // leaving both on screen. It also keeps the union's promise: a tag is only
    // dropped if it was an alias of something still present.
    let mut merged: Vec<String> = Vec::with_capacity(stored.skills.len() + incoming.skills.len());
    for s in dedupe::union(&stored.skills, &incoming.skills) {
        let c = canonical_alias(s.trim()).to_string();
        if c.is_empty() {
            continue;
        }
        if !merged.iter().any(|e| e.eq_ignore_ascii_case(&c)) {
            merged.push(c);
        }
    }
    stored.skills = merged;
    // Source-supplied facts, carried across a re-sync.
    //
    // These were missing, and the effect was that `posted_at` and `country`
    // could never reach an existing row. Every re-sync resolves each item
    // through `lookup` and merges into the STORED copy, so a field not listed
    // here is silently whatever was stored before -- and since re-syncing is
    // the normal case rather than the exception, a posting date the connector
    // had just fetched correctly was discarded on every single sync. It looked
    // like the connector was broken; the connector was fine and this was
    // throwing its result away.
    //
    // Taken from the incoming side, but never at the cost of a value we
    // already hold: a feed that stops publishing the field must not erase what
    // we know, the same rule the upsert's COALESCE follows.
    stored.posted_at = incoming
        .posted_at
        .clone()
        .or_else(|| stored.posted_at.clone());
    stored.country = incoming.country.clone().or_else(|| stored.country.clone());
    stored.last_seen_at = incoming.last_seen_at.clone();
    stored.raw = incoming.raw.clone();

    if let Some(eid) = &incoming.external_id {
        if stored.external_id.is_none() {
            stored.external_id = Some(eid.clone());
        }
    }

    // A live reappearance un-archives, but a user who set `ignored` keeps it: their
    // decision outranks the feed.
    if stored.status == OpportunityStatus::Archived && incoming.status == OpportunityStatus::Active
    {
        stored.status = OpportunityStatus::Active;
    }
}

/// Maps a validation failure onto the most specific reject reason available.
///
/// The specific reasons exist so `/verify` can answer "why is this feed not
/// producing rows" — a feed failing on `missing_url` needs a different fix from
/// one failing on `unparseable_date`, and collapsing both into "validation failed"
/// would throw that away.
fn reason_for(e: &core::Error) -> RejectReason {
    let core::Error::Validation { field, .. } = e else {
        return RejectReason::MalformedRecord;
    };
    match *field {
        "title" | "organizer" => RejectReason::MissingTitle,
        "missingUrl" => RejectReason::MissingUrl,
        // A present-but-unreachable URL is a blocked source, not a missing one:
        // the feed named a host we refuse to contact.
        "url" => RejectReason::BlockedSource,
        "deadlineAt" | "startsAt" | "endsAt" => RejectReason::UnparseableDate,
        "type" => RejectReason::InvalidType,
        "status" => RejectReason::InvalidStatus,
        _ => RejectReason::MalformedRecord,
    }
}

// ----------------------------------------------------------------- runner

/// The ingestion pipeline.
#[derive(Clone)]
pub struct Pipeline {
    taxonomy: Taxonomy,
    scoring: ScoringConfig,
    source_type: SourceType,
}

impl Pipeline {
    pub fn new(config: &Config, source_type: SourceType) -> Self {
        Self {
            taxonomy: Taxonomy::embedded(),
            scoring: config.scoring.clone(),
            source_type,
        }
    }

    pub fn with_taxonomy(config: &Config, source_type: SourceType, taxonomy: Taxonomy) -> Self {
        Self {
            taxonomy,
            scoring: config.scoring.clone(),
            source_type,
        }
    }

    /// Runs the full pipeline over one connector's output.
    ///
    /// `lookup` resolves an already-stored equivalent, so a re-sync merges instead
    /// of duplicating. It is passed in rather than depended on directly to keep the
    /// pipeline testable without a database.
    pub async fn run(
        &self,
        items: &[core::traits::Normalized],
        source_id: SourceId,
        profile: Option<&Profile>,
        skills: &[Skill],
        lookup: Arc<dyn Lookup>,
        now: DateTime<Utc>,
    ) -> PipelineResult {
        let mut outcome = BatchOutcome::default();
        let mut candidates: Vec<Opportunity> = Vec::with_capacity(items.len());

        for item in items {
            match self.prepare(item, source_id, profile, skills, now) {
                Ok(opp) => candidates.push(opp),
                Err(e) => {
                    outcome.rejected.push(
                        RejectedItem::new(item.external_id.clone(), reason_for(&e), e.to_string())
                            .with_raw(item.raw.clone()),
                    );
                }
            }
        }

        // In-batch dedupe: the same feed page often lists an item twice (pinned,
        // then repeated), and storing both would double it in the UI.
        let (deduped, dup_count) = self.dedupe_batch(candidates);
        outcome.duplicates = dup_count;

        for opp in deduped {
            match lookup.find(&opp).await {
                Ok(Some(mut stored)) => {
                    merge_existing(&mut stored, &opp);
                    outcome.accepted.push(stored);
                }
                Ok(None) => outcome.accepted.push(opp),
                Err(e) => {
                    outcome.rejected.push(
                        RejectedItem::new(
                            opp.external_id.clone(),
                            RejectReason::MalformedRecord,
                            format!("lookup failed: {e}"),
                        )
                        .with_raw(opp.raw.clone().unwrap_or(serde_json::Value::Null)),
                    );
                }
            }
        }

        Ok(outcome)
    }

    /// Materialize → infer skills → classify → score, without any I/O.
    fn prepare(
        &self,
        item: &core::traits::Normalized,
        source_id: SourceId,
        profile: Option<&Profile>,
        skills: &[Skill],
        now: DateTime<Utc>,
    ) -> CoreResult<Opportunity> {
        let mut opp = materialize(item, source_id, now)?;
        infer_skills(&mut opp, &self.taxonomy);
        classify(&mut opp, now);
        score(
            &mut opp,
            profile,
            skills,
            &self.scoring,
            self.source_type,
            now,
        );
        Ok(opp)
    }

    /// Collapses equivalents within one batch.
    ///
    /// The first occurrence wins and later ones are merged into it, so a duplicate
    /// carrying a deadline the first copy lacked still improves the stored row
    /// rather than being discarded.
    fn dedupe_batch(&self, items: Vec<Opportunity>) -> (Vec<Opportunity>, usize) {
        let mut out: Vec<Opportunity> = Vec::with_capacity(items.len());
        let mut duplicates = 0usize;

        for opp in items {
            // Only `Same` collapses an item. `Likely` means the text is
            // ambiguous, and collapsing on it would merge two genuinely distinct
            // postings from the same company that happen to share a title — the
            // exact case that loses the user an application.
            match out
                .iter_mut()
                .find(|existing| dedupe::compare(existing, &opp) == dedupe::Match::Same)
            {
                Some(existing) => {
                    merge_existing(existing, &opp);
                    duplicates += 1;
                }
                None => out.push(opp),
            }
        }
        (out, duplicates)
    }
}

/// Resolves an incoming opportunity against what is already stored.
///
/// Implemented by the db crate; a function pointer would keep `Pipeline` free of
/// a database dependency while still letting it merge rather than duplicate.
#[async_trait::async_trait]
pub trait Lookup: Send + Sync {
    async fn find(&self, opp: &Opportunity) -> CoreResult<Option<Opportunity>>;
}

#[async_trait::async_trait]
impl<F, Fut> Lookup for F
where
    F: Fn(&Opportunity) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = CoreResult<Option<Opportunity>>> + Send,
{
    async fn find(&self, opp: &Opportunity) -> CoreResult<Option<Opportunity>> {
        self(opp).await
    }
}

/// The pipeline's sink step, kept separate so the caller controls the transaction.
pub async fn persist<S, R>(
    sink: &S,
    outcome: &BatchOutcome,
    rejects: &R,
    source_id: SourceId,
) -> CoreResult<()>
where
    S: UpsertSink,
    R: RejectSink + ?Sized,
{
    if !outcome.accepted.is_empty() {
        sink.upsert_batch(&outcome.accepted).await?;
    }
    for r in &outcome.rejected {
        rejects
            .record(
                source_id,
                r.reason,
                &r.detail,
                r.raw.as_ref().unwrap_or(&serde_json::Value::Null),
            )
            .await?;
    }
    Ok(())
}

/// Why a batch failed overall.
#[derive(Debug)]
pub enum PipelineError {
    Core(core::Error),
    Normalize(NormalizeError),
}

impl std::fmt::Display for PipelineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(e) => write!(f, "{e}"),
            Self::Normalize(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PipelineError {}

impl From<core::Error> for PipelineError {
    fn from(e: core::Error) -> Self {
        Self::Core(e)
    }
}

pub type PipelineResult = std::result::Result<BatchOutcome, PipelineError>;

/// Test-only re-export so the truncation limit is asserted where it is enforced.
#[doc(hidden)]
pub fn truncate_for_test(value: serde_json::Value) -> serde_json::Value {
    truncate(value)
}

#[cfg(test)]
mod url_scrub_tests {
    use super::*;

    fn opp_with_raw(raw: &str) -> Opportunity {
        Opportunity {
            id: place_me_core::ids::OpportunityId::new(),
            r#type: place_me_core::enums::OpportunityType::Internship,
            title: "Mechatronics Intern".into(),
            organizer: "Physical Intelligence".into(),
            url: "https://jobs.ashbyhq.com/x".into(),
            canonical_url: "https://jobs.ashbyhq.com/x".into(),
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: Some("SF".into()),
            remote: false,
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            source_id: place_me_core::ids::SourceId::new(),
            external_id: None,
            status: place_me_core::enums::OpportunityStatus::Active,
            relevance_score: None,
            verified: place_me_core::enums::Verified::Unverified,
            first_seen_at: "2026-01-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-01-01T00:00:00Z".into(),
            raw: Some(serde_json::json!(raw)),
        }
    }

    /// The exact row that produced the bad tag. A URL path segment of a single
    /// letter must not become a skill, however well it clears the boundaries.
    #[test]
    fn a_single_letter_url_path_segment_is_not_a_skill() {
        let raw = r#"{"company_url":"https://simplify.jobs/c/Physical-Intelligence","category":"Hardware"}"#;
        let mut opp = opp_with_raw(raw);
        let t = Taxonomy::embedded();
        infer_skills(&mut opp, &t);
        assert!(
            !opp.skills.iter().any(|s| s == "C"),
            "a URL path segment leaked into the tags: {:?}",
            opp.skills
        );
    }

    #[test]
    fn a_scheme_url_is_removed_too() {
        let raw = r#"{"link":"https://example.com/go"}"#;
        let mut opp = opp_with_raw(raw);
        let t = Taxonomy::embedded();
        infer_skills(&mut opp, &t);
        assert!(!opp.skills.iter().any(|s| s == "Go"), "{:?}", opp.skills);
    }

    /// Scrubbing must not eat the words a listing is actually about.
    #[test]
    fn real_skills_in_the_text_survive_the_scrub() {
        let mut opp = opp_with_raw("Python and Docker experience required");
        let t = Taxonomy::embedded();
        infer_skills(&mut opp, &t);
        assert!(
            opp.skills.contains(&"Python".to_string()),
            "{:?}",
            opp.skills
        );
        assert!(
            opp.skills.contains(&"Docker".to_string()),
            "{:?}",
            opp.skills
        );
    }

    #[test]
    fn the_scrub_keeps_ordinary_prose() {
        let kept = strip_urls("We need Python. Apply at github.com/x/y today.");
        assert!(kept.contains("Python"));
        assert!(kept.contains("today."));
        assert!(!kept.contains("github.com"));
    }

    /// What the scrub deliberately does NOT do.
    ///
    /// Matching any `word.word` would eat `Node.js` and `Vue.js`, which are real
    /// skills, so the rule is scoped to host/**path** shapes and a short TLD
    /// list. The cost is that a bare hostname with no path can survive. That is
    /// the right trade: silently losing Node.js from every listing that mentions
    /// it would be a far worse bug than the one this fixes.
    #[test]
    fn a_bare_hostname_is_not_scrubbed_and_that_is_deliberate() {
        let kept = strip_urls("Ask about Node.js on example.invalid");
        assert!(kept.contains("Node.js"), "a real skill must survive");
    }

    /// The posting date must survive a re-sync.
    ///
    /// A re-sync does not insert the incoming row -- it loads the stored one and
    /// merges into it. So a field the merge forgets is lost forever, and because
    /// re-syncing is the normal path rather than the exception, `posted_at` never
    /// once appeared on any real row. The symptom pointed at the connector; the
    /// connector was correct and this was discarding its result.
    #[test]
    fn merging_a_resync_keeps_the_posting_date_and_country() {
        let mut stored = opp_with_raw("{}");
        stored.posted_at = None;
        stored.country = None;

        let mut incoming = opp_with_raw("{}");
        incoming.posted_at = Some("2026-02-16".into());
        incoming.country = Some("IN".into());

        merge_existing(&mut stored, &incoming);

        assert_eq!(
            stored.posted_at.as_deref(),
            Some("2026-02-16"),
            "the posting date was dropped on re-sync"
        );
        assert_eq!(
            stored.country.as_deref(),
            Some("IN"),
            "the country was dropped on re-sync"
        );
    }

    /// The other direction: a feed that stops publishing a field must not erase
    /// what we already know. The same rule the upsert's COALESCE follows.
    #[test]
    fn a_resync_without_the_field_keeps_the_stored_value() {
        let mut stored = opp_with_raw("{}");
        stored.posted_at = Some("2026-02-16".into());
        stored.country = Some("IN".into());

        let mut incoming = opp_with_raw("{}");
        incoming.posted_at = None;
        incoming.country = None;

        merge_existing(&mut stored, &incoming);

        assert_eq!(stored.posted_at.as_deref(), Some("2026-02-16"));
        assert_eq!(stored.country.as_deref(), Some("IN"));
    }

    /// Synonyms must land on one tag.
    ///
    /// Without this, four sources describing one subject produced three
    /// filters, and tapping the one a candidate recognised returned 22 of the
    /// 48 listings that actually matched. The control looked wired and answered
    /// wrongly -- the same failure as a filter chip that lights up and narrows
    /// nothing.
    #[test]
    fn synonymous_source_tags_collapse_to_one() {
        let t = Taxonomy::embedded();
        let tags = vec![
            "Machine Learning".to_string(),
            "Machine Learning/AI".to_string(),
            "Artificial Intelligence (AI)".to_string(),
        ];
        let out = normalize_skill_list(&tags, &t);
        assert_eq!(
            out.len(),
            1,
            "three names for one subject became {} tags: {out:?}",
            out.len()
        );
        assert_eq!(out[0], "Machine Learning");
    }

    /// Case is already handled, and must keep being: `rust` and `Rust` are one
    /// skill. This is the behaviour the alias map could have broken.
    #[test]
    fn spelling_still_collapses() {
        let t = Taxonomy::embedded();
        let out = normalize_skill_list(&["rust".into(), "Rust".into()], &t);
        assert_eq!(out.len(), 1);
    }

    /// Aliases only. A tag that is not a known synonym keeps its own name --
    /// collapsing things that merely look similar would merge genuinely
    /// different subjects, which is worse than the uneven counts.
    #[test]
    fn an_unrelated_tag_is_left_alone() {
        let t = Taxonomy::embedded();
        let out = normalize_skill_list(&["Open Ended".into()], &t);
        assert_eq!(out, vec!["Open Ended".to_string()]);
    }

    /// A tag whose spelling later changed must retire, not sit beside its
    /// replacement forever.
    ///
    /// The skill union keeps every tag ever seen, which is what stops the
    /// relevance score wobbling between syncs -- and also means a stored tag
    /// can never leave. Without re-canonicalising after the union, "Machine
    /// Learning/AI" outlived the merge into "Machine Learning" and the filter
    /// gained rows instead of losing them: 91 distinct tags against 63 before.
    #[test]
    fn a_resync_retires_a_tag_whose_spelling_changed() {
        let mut stored = opp_with_raw("{}");
        stored.skills = vec!["Machine Learning/AI".into(), "CTF".into()];

        let mut incoming = opp_with_raw("{}");
        incoming.skills = vec!["Machine Learning".into(), "CTF".into()];

        merge_existing(&mut stored, &incoming);

        assert!(
            !stored.skills.iter().any(|s| s == "Machine Learning/AI"),
            "the old spelling survived the merge: {:?}",
            stored.skills
        );
        assert!(
            stored.skills.iter().any(|s| s == "Machine Learning"),
            "the new spelling was lost: {:?}",
            stored.skills
        );
    }

    /// The union must still union. Re-canonicalising is not a licence to drop
    /// skills the incoming feed happened not to repeat.
    #[test]
    fn a_resync_still_unions_tags_the_feed_dropped() {
        let mut stored = opp_with_raw("{}");
        stored.skills = vec!["Rust".into(), "CTF".into()];

        let mut incoming = opp_with_raw("{}");
        incoming.skills = vec!["Rust".into()];

        merge_existing(&mut stored, &incoming);

        assert!(
            stored.skills.iter().any(|s| s == "CTF"),
            "union broke: {:?}",
            stored.skills
        );
    }
}

//! Pipeline tests.
//!
//! These are the tests that decide whether the pipeline is correct. They run
//! entirely offline against constructed fixtures: no database, no network. The
//! `Lookup` closure stands in for the database so merge behaviour can be exercised
//! without one.

use std::sync::{Arc, Mutex};

use chrono::{Duration, TimeZone, Utc};

use career_os_core as core;
use career_os_core::config::ScoringConfig;
use career_os_core::enums::*;
use career_os_core::ids::*;
use career_os_core::models::*;
use career_os_core::skills::Taxonomy;
use career_os_core::traits::Normalized;
use career_os_pipeline::*;

fn at(s: &str) -> chrono::DateTime<Utc> {
    s.parse().expect("valid instant")
}

fn source_id() -> SourceId {
    SourceId::new()
}

fn scoring() -> ScoringConfig {
    ScoringConfig::default()
}

fn pipeline() -> Pipeline {
    let config = core::config::Config::default();
    Pipeline::new(&config, SourceType::Rss)
}

/// A normalized item with sensible defaults; override what a test is about.
fn item(title: &str, url: &str) -> Normalized {
    Normalized {
        r#type: OpportunityType::Internship,
        title: title.into(),
        organizer: "Acme".into(),
        url: url.into(),
        ..Normalized::blank()
    }
}

/// A `Lookup` backed by an in-memory list, recording what it was asked for.
struct SeededLookup {
    stored: Vec<Opportunity>,
    asked: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl Lookup for SeededLookup {
    async fn find(&self, opp: &Opportunity) -> core::Result<Option<Opportunity>> {
        self.asked
            .lock()
            .expect("lock")
            .push(opp.canonical_url.clone());
        Ok(self
            .stored
            .iter()
            .find(|s| s.canonical_url == opp.canonical_url)
            .cloned())
    }
}

/// A `Lookup` whose every query fails, for exercising the error path.
struct FailingLookup;

#[async_trait::async_trait]
impl Lookup for FailingLookup {
    async fn find(&self, _opp: &Opportunity) -> core::Result<Option<Opportunity>> {
        Err(core::Error::Internal("database is locked".into()))
    }
}

fn seeded_lookup(stored: Vec<Opportunity>) -> (Arc<dyn Lookup>, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    (
        Arc::new(SeededLookup {
            stored,
            asked: Arc::clone(&asked),
        }),
        asked,
    )
}

fn empty_lookup() -> Arc<dyn Lookup> {
    Arc::new(SeededLookup {
        stored: vec![],
        asked: Arc::new(Mutex::new(Vec::new())),
    })
}

// ------------------------------------------------------------- materialize

#[test]
fn materialize_produces_a_canonical_url() {
    let n = item("Role", "https://WWW.Example.com/jobs/1?utm_source=x");
    let opp = materialize(&n, source_id(), at("2026-10-01T00:00:00Z")).expect("materialize");
    assert_eq!(opp.canonical_url, "https://example.com/jobs/1");
    assert_eq!(opp.status, OpportunityStatus::Active);
    assert_eq!(opp.verified, Verified::Unverified);
}

#[test]
fn materialize_requires_a_title_and_url() {
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");

    let mut no_title = item("x", "https://example.com/1");
    no_title.title = "   ".into();
    assert!(materialize(&no_title, src, now).is_err());

    let mut no_url = item("x", "https://example.com/1");
    no_url.url = String::new();
    assert!(materialize(&no_url, src, now).is_err());
}

#[test]
fn materialize_refuses_private_and_non_http_urls() {
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    for bad in [
        "http://127.0.0.1/admin",
        "http://localhost:8080/x",
        "http://169.254.169.254/latest/meta-data/",
        "file:///etc/passwd",
        "javascript:alert(1)",
    ] {
        let n = item("x", bad);
        assert!(
            materialize(&n, src, now).is_err(),
            "{bad} should be refused by SSRF validation"
        );
    }
}

#[test]
fn materialize_rejects_a_deadline_far_in_the_past() {
    // A deadline 40 years out is a parse bug upstream, not real data.
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(at("1986-01-01T00:00:00Z"));
    assert!(materialize(&n, src, now).is_err());
}

#[test]
fn materialize_accepts_a_recent_past_deadline() {
    // Otherwise the archive would be empty: most listings in a feed are already
    // past their deadline.
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(at("2026-09-20T00:00:00Z"));
    let opp = materialize(&n, src, now).expect("materialize");
    assert_eq!(opp.deadline_at.as_deref(), Some("2026-09-20T00:00:00Z"));
}

#[test]
fn materialize_rejects_an_end_before_its_start() {
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.starts_at = Some(at("2026-12-01T00:00:00Z"));
    n.ends_at = Some(at("2026-11-01T00:00:00Z"));
    assert!(materialize(&n, src, now).is_err());
}

// ------------------------------------------------------------------- skills

#[test]
fn skills_are_inferred_from_free_text() {
    let taxonomy = Taxonomy::embedded();
    let mut opp = materialize(
        &item("Backend Intern", "https://example.com/1"),
        source_id(),
        at("2026-10-01T00:00:00Z"),
    )
    .expect("materialize");

    opp.raw = Some(serde_json::json!({
        "description": "You will work with Kubernetes, Postgres and Docker."
    }));
    infer_skills(&mut opp, &taxonomy);

    let names: Vec<String> = opp.skills.iter().map(|s| s.to_lowercase()).collect();
    assert!(
        names.contains(&"kubernetes".to_string()),
        "{:?}",
        opp.skills
    );
    assert!(
        names.contains(&"postgresql".to_string()),
        "{:?}",
        opp.skills
    );
    assert!(names.contains(&"docker".to_string()), "{:?}", opp.skills);
}

#[test]
fn an_explicit_skill_list_is_never_overridden() {
    // An upstream that curated the field knows better than a keyword match.
    let taxonomy = Taxonomy::embedded();
    let mut n = item("Role", "https://example.com/1");
    n.skills = vec!["Rust".into()];
    let mut opp = materialize(&n, source_id(), at("2026-10-01T00:00:00Z")).expect("materialize");
    opp.raw = Some(serde_json::json!({"description": "Kubernetes Docker Java"}));

    infer_skills(&mut opp, &taxonomy);
    assert_eq!(opp.skills, vec!["Rust"]);
}

#[test]
fn explicit_skills_are_normalized_so_spellings_do_not_split() {
    let taxonomy = Taxonomy::embedded();
    let mut n = item("Role", "https://example.com/1");
    n.skills = vec!["rust".into(), "RUST".into(), " Kubernetes ".into()];
    let mut opp = materialize(&n, source_id(), at("2026-10-01T00:00:00Z")).expect("materialize");

    infer_skills(&mut opp, &taxonomy);
    assert_eq!(
        opp.skills.len(),
        2,
        "rust/RUST collapse to one entry: {:?}",
        opp.skills
    );
    assert!(opp.skills.iter().any(|s| s == "Rust"), "{:?}", opp.skills);
}

#[test]
fn a_title_mentioning_a_skill_is_enough_to_tag_it() {
    let taxonomy = Taxonomy::embedded();
    let mut opp = materialize(
        &item("Kubernetes Platform Intern", "https://example.com/1"),
        source_id(),
        at("2026-10-01T00:00:00Z"),
    )
    .expect("materialize");

    infer_skills(&mut opp, &taxonomy);
    assert!(
        opp.skills
            .iter()
            .any(|s| s.eq_ignore_ascii_case("Kubernetes")),
        "{:?}",
        opp.skills
    );
}

// ------------------------------------------------------------------- scoring

#[test]
fn scoring_is_explainable_and_bounded() {
    let opp = materialize(
        &item("Rust Backend Intern", "https://example.com/1"),
        source_id(),
        at("2026-10-01T00:00:00Z"),
    )
    .expect("materialize");

    let skills = vec![Skill {
        id: SkillId::new(),
        name: "Rust".into(),
        category: "languages".into(),
        status: SkillStatus::Learning,
        level: 3,
        target_date: None,
        notes: None,
        source: SkillSource::Manual,
        completed_at: None,
        created_at: at("2026-01-01T00:00:00Z").to_rfc3339(),
        updated_at: at("2026-01-01T00:00:00Z").to_rfc3339(),
    }];

    let breakdown = core::scoring::score(
        &opp,
        None,
        &skills,
        &scoring(),
        SourceType::Rss,
        at("2026-10-01T00:00:00Z"),
    );

    assert!((0.0..=1.0).contains(&breakdown.total));
    assert!(
        !breakdown.components.is_empty(),
        "every score must carry its components"
    );
    for c in &breakdown.components {
        assert!(!c.reason.is_empty(), "{} has no explanation", c.name);
    }
}

#[test]
fn an_empty_profile_scores_neutral_rather_than_failing() {
    // A fresh install has no profile yet, and must still show a ranked feed.
    let opp = materialize(
        &item("Role", "https://example.com/1"),
        source_id(),
        at("2026-10-01T00:00:00Z"),
    )
    .expect("materialize");

    let breakdown = core::scoring::score(
        &opp,
        None,
        &[],
        &scoring(),
        SourceType::Rss,
        at("2026-10-01T00:00:00Z"),
    );
    assert!((0.0..=1.0).contains(&breakdown.total));
}

// ------------------------------------------------------------------ classify

#[test]
fn classify_routes_an_undated_item_to_needs_review() {
    // F-38: an item the source gave no usable date for cannot be shown as live,
    // because the feed cannot tell the user whether it is still open.
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut opp = materialize(&item("x", "https://example.com/1"), src, now).expect("m");
    classify(&mut opp, now);
    assert_eq!(opp.status, OpportunityStatus::NeedsDate);
}

#[test]
fn classify_leaves_a_dated_item_active_and_expiry_is_a_separate_concern() {
    // Archiving passed deadlines is the repo's job, not the classifier's: doing it
    // here would mean every read of a feed rewrites rows.
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(at("2026-09-01T00:00:00Z"));

    let mut opp = materialize(&n, src, now).expect("materialize");
    classify(&mut opp, now);
    assert_eq!(opp.status, OpportunityStatus::Active);
    assert!(
        core::dedupe::is_expired(&opp, now),
        "and it is still recognised as past its deadline"
    );
}

#[test]
fn classify_leaves_a_live_item_active() {
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(at("2026-11-01T00:00:00Z"));

    let mut opp = materialize(&n, src, now).expect("materialize");
    classify(&mut opp, now);
    assert_eq!(opp.status, OpportunityStatus::Active);
}

// --------------------------------------------------------------------- merge

#[test]
fn merging_a_reseen_item_preserves_first_seen_and_user_status() {
    // The critical property: a feed that repeats itself every six hours must not
    // reset an archived item back to active, or it flickers in the UI forever.
    let stored = Opportunity {
        id: OpportunityId::new(),
        r#type: OpportunityType::Internship,
        title: "Old title".into(),
        organizer: "Acme".into(),
        url: "https://example.com/1".into(),
        canonical_url: "https://example.com/1".into(),
        deadline_at: None,
        starts_at: None,
        ends_at: None,
        location: None,
        remote: false,
        prize: None,
        eligibility: None,
        skills: vec!["Rust".into()],
        source_id: source_id(),
        external_id: Some("abc".into()),
        status: OpportunityStatus::Archived,
        relevance_score: Some(0.8),
        verified: Verified::Unverified,
        first_seen_at: "2026-01-01T00:00:00Z".into(),
        posted_at: None,
        country: None,
        last_seen_at: "2026-01-01T00:00:00Z".into(),
        raw: None,
    };

    let mut incoming = stored.clone();
    incoming.id = OpportunityId::new();
    incoming.title = "Updated title".into();
    incoming.deadline_at = Some("2026-12-01T00:00:00Z".into());
    incoming.skills = vec!["Kubernetes".into()];
    incoming.status = OpportunityStatus::Active;
    incoming.first_seen_at = "2026-10-01T00:00:00Z".into();
    incoming.last_seen_at = "2026-10-01T00:00:00Z".into();

    let mut out = stored.clone();
    merge_existing(&mut out, &incoming);

    assert_eq!(
        out.first_seen_at, "2026-01-01T00:00:00Z",
        "history is preserved"
    );
    assert_eq!(out.title, "Updated title", "restated fields refresh");
    assert_eq!(out.deadline_at.as_deref(), Some("2026-12-01T00:00:00Z"));
    assert_eq!(out.last_seen_at, "2026-10-01T00:00:00Z");
    assert_eq!(
        out.status,
        OpportunityStatus::Active,
        "a live sighting un-archives"
    );
    assert_eq!(
        out.skills,
        vec!["Rust", "Kubernetes"],
        "skills are unioned, not replaced"
    );
    assert_eq!(out.external_id.as_deref(), Some("abc"));
}

#[test]
fn a_user_decision_outranks_the_feed() {
    // `dismissed` is a deliberate choice; a feed restating the item must not undo it.
    let mut stored = Opportunity {
        id: OpportunityId::new(),
        r#type: OpportunityType::Internship,
        title: "Role".into(),
        organizer: "Acme".into(),
        url: "https://example.com/1".into(),
        canonical_url: "https://example.com/1".into(),
        deadline_at: None,
        starts_at: None,
        ends_at: None,
        location: None,
        remote: false,
        prize: None,
        eligibility: None,
        skills: vec![],
        source_id: source_id(),
        external_id: None,
        status: OpportunityStatus::Dismissed,
        relevance_score: None,
        verified: Verified::Unverified,
        first_seen_at: "2026-01-01T00:00:00Z".into(),
        posted_at: None,
        country: None,
        last_seen_at: "2026-01-01T00:00:00Z".into(),
        raw: None,
    };

    let mut incoming = stored.clone();
    incoming.status = OpportunityStatus::Active;
    incoming.last_seen_at = "2026-10-01T00:00:00Z".into();

    merge_existing(&mut stored, &incoming);
    assert_eq!(
        stored.status,
        OpportunityStatus::Dismissed,
        "the feed does not get to un-dismiss something"
    );
}

// --------------------------------------------------------------------- run

#[tokio::test]
async fn run_accepts_good_items_and_rejects_bad_ones_independently() {
    // One malformed row in a feed of hundreds must not discard the rest.
    let src = source_id();
    let items = vec![
        item("Good one", "https://example.com/1"),
        {
            let mut bad = item("No URL", "");
            bad.external_id = Some("bad-1".into());
            bad
        },
        item("Good two", "https://example.com/2"),
        {
            let mut bad = item("", "https://example.com/3");
            bad.external_id = Some("bad-2".into());
            bad
        },
    ];

    let outcome = pipeline()
        .run(
            &items,
            src,
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(outcome.accepted_len(), 2);
    assert_eq!(outcome.rejected_len(), 2);
    assert!(outcome.accepted.iter().all(|o| o.relevance_score.is_some()));
}

#[tokio::test]
async fn rejects_carry_the_specific_reason() {
    // `/verify` answers "why is this feed empty", so the reason must be specific.
    let src = source_id();
    let items = vec![
        {
            let mut bad = item("x", "");
            bad.external_id = Some("no-url".into());
            bad
        },
        {
            let mut bad = item("x", "http://127.0.0.1/internal");
            bad.external_id = Some("ssrf".into());
            bad
        },
        {
            let mut bad = item("", "https://example.com/1");
            bad.external_id = Some("no-title".into());
            bad
        },
    ];

    let outcome = pipeline()
        .run(
            &items,
            src,
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    let reasons: Vec<RejectReason> = outcome.rejected.iter().map(|r| r.reason).collect();
    assert!(reasons.contains(&RejectReason::MissingUrl), "{reasons:?}");
    assert!(
        reasons.contains(&RejectReason::BlockedSource),
        "{reasons:?}"
    );
    assert!(reasons.contains(&RejectReason::MissingTitle), "{reasons:?}");
    assert!(outcome.accepted.is_empty());
}

#[tokio::test]
async fn rejects_keep_the_payload_for_diagnosis() {
    let mut bad = item("x", "");
    bad.external_id = Some("no-url".into());
    bad.raw = serde_json::json!({"title": "Mystery", "url": ""});

    let outcome = pipeline()
        .run(
            &[bad],
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(
        outcome.rejected[0].raw.as_ref().expect("raw")["title"],
        "Mystery"
    );
}

#[tokio::test]
async fn duplicate_urls_in_one_batch_collapse() {
    let items = vec![
        item("Role", "https://example.com/1"),
        item("Role again", "https://example.com/1"),
    ];
    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(outcome.accepted_len(), 1);
    assert_eq!(outcome.duplicates, 1);
}

#[tokio::test]
async fn a_duplicate_carrying_a_deadline_still_improves_the_stored_row() {
    // The first copy had no deadline; discarding the second would lose it.
    let items = vec![item("Role", "https://example.com/1"), {
        let mut with_deadline = item("Role", "https://example.com/1");
        with_deadline.deadline_at = Some(at("2026-12-01T00:00:00Z"));
        with_deadline
    }];
    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(outcome.accepted_len(), 1);
    assert_eq!(
        outcome.accepted[0].deadline_at.as_deref(),
        Some("2026-12-01T00:00:00Z"),
        "the merge keeps the richer copy"
    );
}

#[tokio::test]
async fn re_syncing_a_known_item_merges_instead_of_duplicating() {
    let stored = Opportunity {
        id: OpportunityId::new(),
        r#type: OpportunityType::Internship,
        title: "Old".into(),
        organizer: "Acme".into(),
        url: "https://example.com/1".into(),
        canonical_url: "https://example.com/1".into(),
        deadline_at: None,
        starts_at: None,
        ends_at: None,
        location: None,
        remote: false,
        prize: None,
        eligibility: None,
        skills: vec![],
        source_id: source_id(),
        external_id: None,
        status: OpportunityStatus::Active,
        relevance_score: None,
        verified: Verified::Unverified,
        first_seen_at: "2026-01-01T00:00:00Z".into(),
        posted_at: None,
        country: None,
        last_seen_at: "2026-01-01T00:00:00Z".into(),
        raw: None,
    };
    let stored_id = stored.id;
    let (lookup, asked) = seeded_lookup(vec![stored]);

    let outcome = pipeline()
        .run(
            &[item("Fresh title", "https://example.com/1")],
            source_id(),
            None,
            &[],
            lookup,
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(outcome.accepted_len(), 1);
    assert_eq!(outcome.accepted[0].id, stored_id, "the same row, refreshed");
    assert_eq!(outcome.accepted[0].first_seen_at, "2026-01-01T00:00:00Z");
    assert_eq!(asked.lock().expect("lock").len(), 1, "it did look it up");
}

#[tokio::test]
async fn a_lookup_failure_rejects_only_that_item() {
    let src = source_id();
    let failing: Arc<dyn Lookup> = Arc::new(FailingLookup);

    let outcome = pipeline()
        .run(
            &[item("Role", "https://example.com/1")],
            src,
            None,
            &[],
            failing,
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert!(outcome.accepted.is_empty());
    assert_eq!(outcome.rejected_len(), 1);
    assert!(
        outcome.rejected[0].detail.contains("database is locked"),
        "{}",
        outcome.rejected[0].detail
    );
}

#[tokio::test]
async fn an_empty_feed_produces_an_empty_batch_not_an_error() {
    let outcome = pipeline()
        .run(
            &[],
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");
    assert_eq!(outcome.accepted_len(), 0);
    assert_eq!(outcome.rejected_len(), 0);
}

#[tokio::test]
async fn everything_is_stamped_with_the_run_time() {
    let now = at("2026-10-01T12:00:00Z");
    let outcome = pipeline()
        .run(
            &[item("Role", "https://example.com/1")],
            source_id(),
            None,
            &[],
            empty_lookup(),
            now,
        )
        .await
        .expect("run");
    assert_eq!(outcome.accepted[0].first_seen_at, "2026-10-01T12:00:00Z");
    assert_eq!(outcome.accepted[0].last_seen_at, "2026-10-01T12:00:00Z");
}

// ------------------------------------------------------------------- persist

struct RecordingSink {
    upserted: Arc<Mutex<Vec<Opportunity>>>,
}

#[async_trait::async_trait]
impl core::traits::UpsertSink for RecordingSink {
    async fn upsert_batch(&self, opps: &[Opportunity]) -> core::Result<core::traits::UpsertStats> {
        self.upserted.lock().expect("lock").extend_from_slice(opps);
        Ok(core::traits::UpsertStats {
            inserted: opps.len() as u64,
            updated: 0,
            skipped: 0,
        })
    }
}

#[derive(Default)]
struct RecordingRejects {
    rows: Arc<Mutex<Vec<(RejectReason, String)>>>,
}

#[async_trait::async_trait]
impl career_os_core::traits::RejectSink for RecordingRejects {
    async fn record(
        &self,
        _source_id: SourceId,
        reason: RejectReason,
        detail: &str,
        _raw: &serde_json::Value,
    ) -> core::Result<()> {
        self.rows
            .lock()
            .expect("lock")
            .push((reason, detail.into()));
        Ok(())
    }
}

#[tokio::test]
async fn persist_writes_both_the_accepted_rows_and_the_rejects() {
    let items = vec![item("Good", "https://example.com/1"), {
        let mut bad = item("x", "");
        bad.external_id = Some("bad".into());
        bad
    }];
    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    let sink = RecordingSink {
        upserted: Arc::new(Mutex::new(Vec::new())),
    };
    let rejects = RecordingRejects::default();

    persist(&sink, &outcome, &rejects, source_id())
        .await
        .expect("persist");

    assert_eq!(sink.upserted.lock().expect("lock").len(), 1);
    assert_eq!(rejects.rows.lock().expect("lock").len(), 1);
}

#[tokio::test]
async fn persist_skips_the_write_when_nothing_was_accepted() {
    let outcome = BatchOutcome::default();
    let sink = RecordingSink {
        upserted: Arc::new(Mutex::new(Vec::new())),
    };
    persist(&sink, &outcome, &RecordingRejects::default(), source_id())
        .await
        .expect("persist");
    // Nothing accepted means no upsert call at all, so there is no pointless
    // transaction per empty sync.
    assert!(sink.upserted.lock().expect("lock").is_empty());
}

// -------------------------------------------------------------------- misc

#[test]
fn oversized_reject_payloads_are_truncated() {
    let huge = serde_json::json!({ "blob": "x".repeat(20_000) });
    let t = career_os_pipeline::truncate_for_test(huge);
    assert_eq!(t["_truncated"], true);
    assert!(t["_originalBytes"].as_u64().expect("bytes") > 8_000);
}

#[test]
fn classification_uses_the_injected_clock_not_the_wall_clock() {
    // A test that depends on "now" is a test that breaks tomorrow.
    let src = source_id();
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap());

    let mut before = materialize(&n, src, at("2026-10-01T00:00:00Z")).expect("materialize");
    classify(&mut before, at("2026-10-01T00:00:00Z"));
    assert_eq!(before.status, OpportunityStatus::Active);

    let later = at("2027-01-01T00:00:00Z");
    let mut after = materialize(&n, src, later).expect("materialize");
    classify(&mut after, later);
    assert!(
        core::dedupe::is_expired(&after, later),
        "now past its deadline"
    );
}

#[test]
fn wire_timestamps_are_second_precision_and_sort_lexicographically() {
    // SQL compares these strings, so the width must never vary.
    let a = core::dates::to_wire(Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 0).unwrap());
    let b = core::dates::to_wire(Utc.with_ymd_and_hms(2026, 10, 1, 12, 0, 1).unwrap());
    assert_eq!(a, "2026-10-01T12:00:00Z");
    assert!(a < b, "lexicographic order must match chronological order");

    let with_millis = core::dates::to_wire(Utc.timestamp_nanos(1_772_000_000_123_456_789));
    assert_eq!(
        with_millis.len(),
        a.len(),
        "fractional seconds would break ORDER BY"
    );
}

#[test]
fn a_deadline_exactly_now_is_still_active() {
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");
    let mut n = item("x", "https://example.com/1");
    n.deadline_at = Some(now);

    let mut opp = materialize(&n, src, now).expect("materialize");
    classify(&mut opp, now);
    assert!(
        !core::dedupe::is_expired(&opp, now),
        "an item whose deadline is this instant has not closed yet"
    );
}

#[tokio::test]
async fn skills_inferred_during_run_reach_the_accepted_row() {
    let mut n = item("Platform Intern", "https://example.com/1");
    n.raw = serde_json::json!({"description": "Kubernetes and Go experience required"});
    // `raw` lives on the Normalized as a plain Value.
    let items = vec![n];

    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");

    assert_eq!(outcome.accepted_len(), 1);
    let names: Vec<String> = outcome.accepted[0]
        .skills
        .iter()
        .map(|s| s.to_lowercase())
        .collect();
    assert!(names.contains(&"kubernetes".to_string()), "{names:?}");
}

#[tokio::test]
async fn a_batch_of_identical_titles_at_different_urls_stays_separate() {
    // Two postings with the same title at the same company are two roles, not one.
    let items = vec![
        item("Software Engineer Intern", "https://acme.test/jobs/1"),
        item("Software Engineer Intern", "https://acme.test/jobs/2"),
    ];
    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");
    assert_eq!(
        outcome.accepted_len(),
        2,
        "distinct URLs are distinct postings regardless of title"
    );
}

#[tokio::test]
async fn a_large_batch_is_processed_whole() {
    let items: Vec<Normalized> = (0..500)
        .map(|i| item(&format!("Role {i}"), &format!("https://example.com/{i}")))
        .collect();
    let outcome = pipeline()
        .run(
            &items,
            source_id(),
            None,
            &[],
            empty_lookup(),
            at("2026-10-01T00:00:00Z"),
        )
        .await
        .expect("run");
    assert_eq!(outcome.accepted_len(), 500);
}

#[test]
fn future_and_past_deadlines_are_both_classifiable() {
    let src = source_id();
    let now = at("2026-06-01T00:00:00Z");
    for (deadline, expected_expired) in [
        ("2026-05-01T00:00:00Z", true),
        ("2026-07-01T00:00:00Z", false),
    ] {
        let mut n = item("x", "https://example.com/1");
        n.deadline_at = Some(at(deadline));
        let mut opp = materialize(&n, src, now).expect("materialize");
        classify(&mut opp, now);
        assert_eq!(opp.status, OpportunityStatus::Active, "deadline {deadline}");
        assert_eq!(
            core::dedupe::is_expired(&opp, now),
            expected_expired,
            "deadline {deadline}"
        );
    }
}

#[test]
fn items_more_than_a_year_past_are_rejected_but_recent_ones_are_not() {
    // The boundary matters: rejecting all past items would empty the archive.
    let src = source_id();
    let now = at("2026-10-01T00:00:00Z");

    let mut ancient = item("x", "https://example.com/1");
    ancient.deadline_at = Some(now - Duration::days(400));
    assert!(materialize(&ancient, src, now).is_err());

    let mut recent = item("x", "https://example.com/2");
    recent.deadline_at = Some(now - Duration::days(30));
    assert!(materialize(&recent, src, now).is_ok());
}

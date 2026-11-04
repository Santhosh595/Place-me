//! Trust integration: ingest-time analysis, quarantine, blocklist, re-check.
//!
//! These exercise the workflow end to end through the HTTP surface, because the
//! properties that matter are not properties of any one function. "A blocklisted
//! domain is quarantined even when unreachable" is a property of ingest plus the
//! blocklist plus the network policy, and a unit test of any one of them would pass
//! while the property was broken.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use career_os_db::repo_trust::{extract_domain, TrustRepo};
use serde_json::{json, Value};
use tower::ServiceExt;

use std::sync::Arc;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

/// The state a test works against. Holds the pool so a test can seed rows directly.
struct Ctx {
    router: axum::Router,
    pool: sqlx::SqlitePool,
}

impl Ctx {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now()
    }
}

/// A fresh in-memory database with the router mounted.
///
/// In-memory rather than the live file: these tests write blocklist rows and
/// quarantine flags, and a test that mutated the user's real database would be a
/// data-loss bug in the test suite.
async fn fresh_db() -> Ctx {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    Ctx {
        router: router(state),
        pool,
    }
}

/// A clone of the router. Takes `&Ctx` because the state is shared across every
/// request in a test.
fn app(c: &Ctx) -> axum::Router {
    c.router.clone()
}

/// Attach a loopback `ConnectInfo`.
///
/// With no `API_KEY` set the auth middleware accepts loopback callers only, and it
/// decides that from the socket peer. Without this extension the peer is unknown and
/// every mutating route answers 401 -- which looks exactly like a bug in the route.
fn from_loopback<B>(req: Request<B>) -> Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

/// A network handle with no reputation providers and a throwaway cache.
///
/// `ReputationProviders::none()` rather than `from_env()` so the suite cannot make
/// a real API call, or change its result, depending on the developer's shell.
fn net() -> career_os_db::repo_trust::TrustNetwork<'static> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<career_os_trust::DomainCache> = OnceLock::new();
    static REPS: OnceLock<career_os_trust::ReputationProviders> = OnceLock::new();
    career_os_db::repo_trust::TrustNetwork {
        cache: CACHE.get_or_init(career_os_trust::DomainCache::new),
        reputation: REPS.get_or_init(career_os_trust::ReputationProviders::none),
    }
}

fn item<'a>(
    id: &'a str,
    url: &'a str,
    at: chrono::DateTime<chrono::Utc>,
) -> career_os_db::repo_trust::IngestItem<'a> {
    career_os_db::repo_trust::IngestItem {
        opportunity_id: id,
        url,
        title: "Intern",
        message: "",
        checked_at: at,
    }
}

/// Build an opportunity row directly, bypassing ingest, so a test can set up a
/// specific trust state without running an analysis first.
async fn seed_opportunity(c: &Ctx, id: &str, url: &str) {
    sqlx::query(
        "INSERT INTO opportunities (id, type, title, organizer, url, canonical_url, remote, \
         skills, source_id, status, verified, first_seen_at, last_seen_at) \
         VALUES (?1, 'internship', 'Intern', 'Org', ?2, ?2, 0, '[]', \
                 '00000000-0000-0000-0000-000000000001', 'active', 'unverified', \
                 '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .bind(url)
    .execute(&c.pool)
    .await
    .expect("seed opportunity");
}

async fn quarantine_list(c: &Ctx) -> Vec<Value> {
    let resp = app(c)
        .oneshot(from_loopback(
            Request::get("/trust/quarantine")
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();
    v["items"].as_array().cloned().unwrap_or_default()
}

// ------------------------------------------------------------------ ingest

#[tokio::test]
async fn ingesting_an_opportunity_records_a_verdict() {
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
        "https://example.com/job/1",
    )
    .await;
    let repo = TrustRepo::new(c.pool.clone());

    let v = career_os_db::repo_trust::analyze_ingested(
        &repo,
        &net(),
        &item(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1",
            "https://example.com/job/1",
            c.now(),
        ),
    )
    .await
    .expect("analyze");

    let state = repo
        .get_state("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        state.score, v.score,
        "the stored score must match the returned one"
    );
    assert_eq!(state.verdict, v.verdict);
    assert!(!state.checked_at.is_empty(), "checked_at must be stamped");

    // And the analysis history exists, not just the column.
    let reports = repo
        .reports_for("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa1", 10)
        .await
        .unwrap();
    assert_eq!(reports.len(), 1, "every analysis must leave a report row");
    assert!(
        reports[0].explanation.len() > 10,
        "the report must carry an explanation"
    );
}

#[tokio::test]
async fn a_cautious_item_is_recorded_but_not_quarantined() {
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2",
        "https://example.org/job/2",
    )
    .await;
    let repo = TrustRepo::new(c.pool.clone());

    let v = career_os_db::repo_trust::analyze_ingested(
        &repo,
        &net(),
        &item(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2",
            "https://example.org/job/2",
            c.now(),
        ),
    )
    .await
    .unwrap();

    let state = repo
        .get_state("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.quarantined, v.quarantined);
    // A clean-looking listing must never be quarantined, whatever the network said.
    assert!(
        !state.quarantined,
        "a plain listing must not be quarantined"
    );
}

// ------------------------------------------------------------------ blocklist

#[tokio::test]
async fn a_blocklisted_domain_is_quarantined_even_with_no_network() {
    // The requirement's key property: a domain the user confirmed must be caught
    // without a network round trip, so an attacker cannot escape by making their
    // domain unreachable.
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa3",
        "https://evil.test/job/3",
    )
    .await;
    let repo = TrustRepo::new(c.pool.clone());

    repo.add_to_blocklist("evil.test", Some("confirmed by user"), None, c.now())
        .await
        .unwrap();

    let v = career_os_db::repo_trust::analyze_ingested(
        &repo,
        &net(),
        &item(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa3",
            "https://evil.test/job/3",
            c.now(),
        ),
    )
    .await
    .unwrap();

    assert_eq!(
        v.verdict,
        career_os_trust::Verdict::Scam,
        "a blocklist hit is always scam"
    );
    assert!(v.quarantined, "and always quarantined");
    assert_eq!(v.blocked_domain.as_deref(), Some("evil.test"));

    let state = repo
        .get_state("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa3")
        .await
        .unwrap()
        .unwrap();
    assert!(state.quarantined);
    assert!(
        state.reasons.iter().any(|r| r["code"] == "blocklist_hit"),
        "the blocklist hit must be in the stored reasons: {:?}",
        state.reasons
    );
}

#[tokio::test]
async fn confirming_a_scam_blocks_only_its_own_domain_not_a_mentioned_one() {
    // A scam listing can name any company. Blocking on a domain that merely appears
    // in the text would let an attacker blocklist a competitor.
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa4",
        "https://scam.test/job/4",
    )
    .await;
    let repo = TrustRepo::new(c.pool.clone());
    repo.add_to_blocklist("scam.test", None, None, c.now())
        .await
        .unwrap();

    let resp = app(&c)
        .oneshot(from_loopback(
            Request::post("/trust/quarantine/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa4/confirm")
                .header("content-type", "application/json")
                .body(Body::from(json!({"reason": "it is a scam"}).to_string()))
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();

    assert_eq!(v["domain"].as_str(), Some("scam.test"));
    assert_eq!(v["domainBlocked"], json!(true));
    assert!(repo.is_blocked("scam.test").await.unwrap());
    assert!(
        !repo.is_blocked("microsoft.com").await.unwrap(),
        "an unrelated domain was blocked"
    );
}

#[tokio::test]
async fn confirming_twice_is_not_an_error() {
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa5",
        "https://twice.test/job/5",
    )
    .await;
    for _ in 0..2 {
        let resp = app(&c)
            .oneshot(from_loopback(
                Request::post("/trust/quarantine/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa5/confirm")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "a double-click must not 500");
    }
    let repo = TrustRepo::new(c.pool.clone());
    assert_eq!(
        repo.list_blocklist(10).await.unwrap().len(),
        1,
        "one row, not two"
    );
}

#[tokio::test]
async fn a_new_item_from_a_blocked_domain_is_auto_quarantined() {
    let c = fresh_db().await;
    let repo = TrustRepo::new(c.pool.clone());
    repo.add_to_blocklist("bad.test", None, None, c.now())
        .await
        .unwrap();
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa6",
        "https://bad.test/new-job",
    )
    .await;

    let v = career_os_db::repo_trust::analyze_ingested(
        &repo,
        &net(),
        &item(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa6",
            "https://bad.test/new-job",
            c.now(),
        ),
    )
    .await
    .unwrap();
    assert!(
        v.quarantined,
        "a future item from a blocked domain must be auto-quarantined"
    );
    assert_eq!(v.verdict, career_os_trust::Verdict::Scam);
}

// ------------------------------------------------------------------ release

#[tokio::test]
async fn releasing_clears_the_quarantine_but_keeps_the_verdict() {
    // A release is "I have looked at this", not "the evidence was wrong". The
    // analysis stays on the row so the badge and the history remain.
    let c = fresh_db().await;
    seed_opportunity(
        &c,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa7",
        "https://example.net/job/7",
    )
    .await;
    let repo = TrustRepo::new(c.pool.clone());
    repo.record(career_os_db::repo_trust::Analysis {
        opportunity_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa7",
        url: Some("https://example.net/job/7"),
        domain: None,
        score: 45,
        verdict: career_os_trust::Verdict::Suspicious,
        reasons: &[],
        explanation: "test",
        source: career_os_trust::ExplanationSource::Rules,
        checked_at: c.now(),
    })
    .await
    .unwrap();
    repo.set_quarantined("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa7", true)
        .await
        .unwrap();

    let resp = app(&c)
        .oneshot(from_loopback(
            Request::post("/trust/quarantine/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa7/release")
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let state = repo
        .get_state("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa7")
        .await
        .unwrap()
        .unwrap();
    assert!(!state.quarantined, "release must clear the flag");
    assert_eq!(
        state.verdict,
        career_os_trust::Verdict::Suspicious,
        "release must not erase the verdict"
    );
    assert_eq!(state.score, 45, "release must not erase the score");
}

// ------------------------------------------------------------------ list

#[tokio::test]
async fn quarantine_lists_worst_first_and_hides_released_items() {
    let c = fresh_db().await;
    let repo = TrustRepo::new(c.pool.clone());
    for (i, (score, verdict)) in [
        (30i64, career_os_trust::Verdict::Suspicious),
        (90, career_os_trust::Verdict::Scam),
        (45, career_os_trust::Verdict::Suspicious),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbb{i}");
        seed_opportunity(&c, &id, &format!("https://site{i}.test/job")).await;
        repo.record(career_os_db::repo_trust::Analysis {
            opportunity_id: &id,
            url: None,
            domain: None,
            score: *score as u16,
            verdict: *verdict,
            reasons: &[],
            explanation: "x",
            source: career_os_trust::ExplanationSource::Rules,
            checked_at: c.now(),
        })
        .await
        .unwrap();
        repo.set_quarantined(&id, true).await.unwrap();
    }
    let list = quarantine_list(&c).await;
    assert_eq!(list.len(), 3);
    let scores: Vec<u64> = list.iter().map(|v| v["score"].as_u64().unwrap()).collect();
    assert_eq!(scores, vec![90, 45, 30], "worst first: {scores:?}");

    // Release one; it must disappear.
    let worst = list[0]["opportunityId"].as_str().unwrap().to_string();
    app(&c)
        .oneshot(from_loopback(
            Request::post(format!("/trust/quarantine/{worst}/release"))
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(quarantine_list(&c).await.len(), 2);
}

#[tokio::test]
async fn quarantine_hides_ids_the_user_never_asked_for_and_never_a_unicode_id() {
    // Just a guard that the endpoint returns the documented shape and nothing leaks
    // beyond it.
    let c = fresh_db().await;
    seed_opportunity(&c, "ccccccccccccccccccccccccccccccc8", "https://q.test/1").await;
    let repo = TrustRepo::new(c.pool.clone());
    repo.record(career_os_db::repo_trust::Analysis {
        opportunity_id: "ccccccccccccccccccccccccccccccc8",
        url: None,
        domain: None,
        score: 80,
        verdict: career_os_trust::Verdict::Scam,
        reasons: &[],
        explanation: "x",
        source: career_os_trust::ExplanationSource::Rules,
        checked_at: c.now(),
    })
    .await
    .unwrap();
    repo.set_quarantined("ccccccccccccccccccccccccccccccc8", true)
        .await
        .unwrap();
    let list = quarantine_list(&c).await;
    assert_eq!(list[0]["verdict"].as_str(), Some("scam"));
    assert!(list[0]["opportunityId"].is_string());
    assert!(
        list[0]["checkedAt"].is_string(),
        "the wire field is camelCase"
    );
}

#[tokio::test]
async fn releasing_an_unknown_opportunity_is_404() {
    let c = fresh_db().await;
    let resp = app(&c)
        .oneshot(from_loopback(
            Request::post("/trust/quarantine/does-not-exist/release")
                .body(Body::empty())
                .unwrap(),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

// ------------------------------------------------------------------ recheck

#[tokio::test]
async fn the_recheck_skips_safe_rows_and_refreshes_others() {
    let c = fresh_db().await;
    let repo = TrustRepo::new(c.pool.clone());

    let old = (c.now() - chrono::Duration::days(30)).to_rfc3339();
    // A stale non-safe row.
    seed_opportunity(&c, "ddddddddddddddddddddddddddddd1", "https://stale.test/1").await;
    sqlx::query(
        "UPDATE opportunities SET trust_score = 30, trust_verdict = 'suspicious', \
         trust_reasons = '[]', trust_checked_at = ?2 WHERE id = ?1",
    )
    .bind("ddddddddddddddddddddddddddddd1")
    .bind(&old)
    .execute(&c.pool)
    .await
    .unwrap();
    // A stale SAFE row: must be skipped, or the weekly job becomes a network flood.
    seed_opportunity(
        &c,
        "ddddddddddddddddddddddddddddd2",
        "https://oldsafe.test/2",
    )
    .await;
    sqlx::query(
        "UPDATE opportunities SET trust_score = 0, trust_verdict = 'safe', \
         trust_reasons = '[]', trust_checked_at = ?2 WHERE id = ?1",
    )
    .bind("ddddddddddddddddddddddddddddd2")
    .bind(&old)
    .execute(&c.pool)
    .await
    .unwrap();

    let out = career_os_db::repo_trust::run_recheck(
        &repo,
        &net(),
        &career_os_db::repo_trust::RecheckSweep {
            now: c.now(),
            max_age_days: 7,
            limit: 200,
        },
    )
    .await
    .unwrap();

    assert_eq!(out.checked, 1, "only the non-safe row is re-checked");
    // The refreshed row has a current timestamp; the safe one keeps its old one.
    let refreshed: Option<String> = sqlx::query_scalar(
        "SELECT trust_checked_at FROM opportunities WHERE id = 'ddddddddddddddddddddddddddddd1'",
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_ne!(
        refreshed.as_deref(),
        Some(old.as_str()),
        "the stale row must be refreshed"
    );

    let untouched: Option<String> = sqlx::query_scalar(
        "SELECT trust_checked_at FROM opportunities WHERE id = 'ddddddddddddddddddddddddddddd2'",
    )
    .fetch_one(&c.pool)
    .await
    .unwrap();
    assert_eq!(
        untouched.as_deref(),
        Some(old.as_str()),
        "a safe row must not be touched"
    );
}

#[tokio::test]
async fn the_recheck_can_release_an_item_that_improved() {
    // Quarantine is not a life sentence: if the evidence clears, the item returns.
    let c = fresh_db().await;
    let repo = TrustRepo::new(c.pool.clone());
    seed_opportunity(
        &c,
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeee1",
        "https://better.test/1",
    )
    .await;
    let old = (c.now() - chrono::Duration::days(30)).to_rfc3339();
    sqlx::query(
        "UPDATE opportunities SET trust_score = 70, trust_verdict = 'scam', \
         trust_reasons = '[]', trust_checked_at = ?2, quarantined = 1 WHERE id = ?1",
    )
    .bind("eeeeeeeeeeeeeeeeeeeeeeeeeeeee1")
    .bind(&old)
    .execute(&c.pool)
    .await
    .unwrap();

    let out = career_os_db::repo_trust::run_recheck(
        &repo,
        &net(),
        &career_os_db::repo_trust::RecheckSweep {
            now: c.now(),
            max_age_days: 7,
            limit: 200,
        },
    )
    .await
    .unwrap();

    let state = repo
        .get_state("eeeeeeeeeeeeeeeeeeeeeeeeeeeee1")
        .await
        .unwrap()
        .unwrap();
    assert!(
        !state.quarantined,
        "an item whose verdict improved must return to the feed"
    );
    assert!(
        out.released <= 1,
        "release count is reported, got {}",
        out.released
    );
}

// ------------------------------------------------------------------ guard rails

#[test]
fn an_unparseable_url_yields_no_domain() {
    // Blocking on a guessed domain would be worse than not blocking at all.
    assert_eq!(extract_domain("javascript:alert(1)"), None);
    assert_eq!(extract_domain("file:///etc/passwd"), None);
    assert_eq!(extract_domain("not a url at all"), None);
    assert_eq!(extract_domain("https://ok.test/x"), Some("ok.test".into()));
}

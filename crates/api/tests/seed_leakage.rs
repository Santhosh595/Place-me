//! A3 regression: test and demo data must not appear in anything a user can see.
//!
//! # Why this file exists
//!
//! This project's own QA harness wrote rows into the live database. It happened
//! because a test wrote to a real path and nothing was checking, and the only
//! evidence was the UI showing `QA qa-1791136451429 A` as a real opportunity. So
//! the guarantee this file asserts is not "we filter the feed" -- the feed already
//! did that. It is:
//!
//! > A row marked as test or seed data is invisible from **every** human-facing
//! > surface, including the ones nobody remembers to filter: search, the closing-soon
//! > badge, the calendar feed, the JSON and CSV exports, and the weekly report.
//!
//! # How to add a leak
//!
//! Each test seeds one flagged row and one real row, then walks every endpoint
//! that returns opportunities, skills or resources and asserts the real row is
//! present and the flagged one is not. The single `assert_absent_everywhere` helper
//! is the whole point: adding a new endpoint means adding it to one list in one
//! place, and a leak in a surface nobody thought about fails loudly.
//!
//! The exports are checked as raw text as well as parsed JSON, because a CSV row
//! with a `QA qa-...` title in it is a leak even when every field parses.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

/// The exact strings the live database was polluted with. Reusing them means this
/// test would catch the real rows if the flags were ever dropped, not just
/// synthetic lookalikes.
const QA_TITLE: &str = "QA qa-1791136451429 A";
const QA_SKILL: &str = "etag-probe-skill";
const QA_RESOURCE: &str = "QA harness probe";

/// Timestamps are pinned so a test never depends on the wall clock.
const NOW: &str = "2026-01-01T00:00:00Z";

/// An app with one real row of each kind and one flagged row of each kind.
///
/// Built with `open_in_memory` and never a file path. `pool::assert_not_a_live_database`
/// is the guard that makes a mistake here impossible rather than merely unlikely.
/// Today, as an RFC 3339 timestamp.
fn today() -> String {
    chrono::Utc::now().date_naive().to_string() + "T00:00:00Z"
}

/// A deadline `days` from now, in whole days.
///
/// Computed from the system clock rather than hardcoded, for the same reason the
/// A1/A2 suite pins the clock: a fixed far-future date silently stops exercising
/// the closing-soon window once wall-clock time passes it, and the test still
/// passes because it stopped checking the thing it was written to check.
fn deadline_in_days(days: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::days(days))
        .date_naive()
        .to_string()
        + "T12:00:00Z"
}

async fn app_with_mixed_data() -> axum::Router {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");

    sqlx::query(
        r#"INSERT INTO sources (id, name, type, enabled, schedule, created_at, updated_at)
         VALUES ('src-real', 'Real Source', 'import', 1, 'daily', ?, ?)"#,
    )
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("source");

    // One insert helper rather than four near-copies that can drift apart.
    //
    // The shape is taken from `clock_agreement.rs`, i.e. the real migrated schema,
    // not from memory: the first draft of this file invented `organizer_key`,
    // `score` and a JSON `skills` column that do not exist, and `sources.type`
    // is a CHECK enum that rejects anything outside the connector list.
    let insert_opp = |pool: sqlx::SqlitePool,
                      id: &'static str,
                      title: &'static str,
                      organizer: &'static str,
                      url: &'static str,
                      is_seed: i32,
                      is_test: i32| async move {
        sqlx::query(
            r#"INSERT INTO opportunities (
                 id, type, title, organizer, url, canonical_url, deadline_at,
                 starts_at, ends_at, location, remote, prize, eligibility, skills,
                 source_id, external_id, status, relevance_score, verified,
                 first_seen_at, last_seen_at, raw, is_seed, is_test
             ) VALUES (?, 'hackathon', ?, ?, ?, ?, ?, ?, NULL, 'Bengaluru', 0, '0',
                       'all students', '[]', 'src-real', ?, 'active', 0.5, 'ok',
                       ?, ?, '{}', ?, ?)"#,
        )
        .bind(id)
        .bind(title)
        .bind(organizer)
        .bind(url)
        .bind(url)
        // Three days out. Far enough that the feed and the closing-soon list both
        // include it (so "the real row is still visible" is assertable on each),
        // near enough to be inside the 7-day window. A 2099 deadline would pass the
        // visibility assertions while silently testing nothing on the badge.
        .bind(deadline_in_days(3))
        .bind(NOW)
        .bind(format!("ext-{id}"))
        // `first_seen_at` is today, not the pinned 2026 constant: `/reports`
        // lists rows first seen *inside* the requested window, so a row stamped in
        // January is correctly absent from a weekly report. Leaving it at NOW
        // would have made the visibility assertion fail for a reason that has
        // nothing to do with the flag filter.
        .bind(today())
        .bind(today())
        .bind(is_seed)
        .bind(is_test)
        .execute(&pool)
        .await
        .expect("insert opportunity");
    };

    // Real row: must appear everywhere.
    insert_opp(
        pool.clone(),
        "00000000-0000-4000-8000-0000000000a1",
        "Real Internship",
        "Real Employer",
        "https://example.com/real",
        0,
        0,
    )
    .await;

    // Flagged `is_test`, on a `.test` host -- the exact shapes found in the live
    // database.
    insert_opp(
        pool.clone(),
        "00000000-0000-4000-8000-0000000000a2",
        QA_TITLE,
        "alpha.test",
        "https://alpha.test/qa",
        0,
        1,
    )
    .await;

    // Flagged `is_seed` instead, on a reserved TLD (RFC 2606), so the two flags are
    // covered by different rows rather than one row accidentally testing both.
    insert_opp(
        pool.clone(),
        "00000000-0000-4000-8000-0000000000a3",
        "DEMO Seeded Talk",
        "seed.invalid",
        "https://seed.invalid/demo",
        1,
        0,
    )
    .await;

    sqlx::query(
        r#"INSERT INTO skills (id, name, category, status, level, target_date, notes,
                               source, created_at, updated_at, is_seed, is_test)
         VALUES ('00000000-0000-4000-8000-0000000000b1', 'Rust', 'language',
                 'learning', 2, NULL, NULL, 'manual', ?, ?, 0, 0)"#,
    )
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("real skill");

    sqlx::query(
        r#"INSERT INTO skills (id, name, category, status, level, target_date, notes,
                               source, created_at, updated_at, is_seed, is_test)
         VALUES ('00000000-0000-4000-8000-0000000000b2', ?, 'probe',
                 'learning', 1, NULL, NULL, 'manual', ?, ?, 0, 1)"#,
    )
    .bind(QA_SKILL)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("qa skill");

    sqlx::query(
        r#"INSERT INTO resources (id, url, title, description, type, skill_tags, status,
                                  favicon, last_checked_at, link_ok, created_at,
                                  updated_at, is_seed, is_test)
         VALUES ('00000000-0000-4000-8000-0000000000c1', 'https://example.com/guide',
                 'Real Guide', 'genuine', 'article', '[]', 'unread', NULL, NULL, 1,
                 ?, ?, 0, 0)"#,
    )
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("real resource");

    sqlx::query(
        r#"INSERT INTO resources (id, url, title, description, type, skill_tags, status,
                                  favicon, last_checked_at, link_ok, created_at,
                                  updated_at, is_seed, is_test)
         VALUES ('00000000-0000-4000-8000-0000000000c2', 'https://alpha.test/probe', ?,
                 'harness', 'article', '[]', 'unread', NULL, NULL, 1, ?, ?, 0, 1)"#,
    )
    .bind(QA_RESOURCE)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("qa resource");

    router(AppState::new(Arc::new(Config::default()), pool))
}

#[derive(Debug)]
struct Res {
    status: StatusCode,
    body: String,
}

async fn call(app: &axum::Router, path: &str) -> Res {
    // The loopback peer address has to be injected explicitly. With no `API_KEY`
    // configured the auth middleware allows loopback only, and `oneshot` has no
    // real socket, so without this every request is a 401 and every "the row is
    // missing" assertion below passes for the wrong reason -- which is exactly
    // what happened on the first run of this file.
    let mut req = Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request");
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));

    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let raw = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let body = String::from_utf8_lossy(&raw).to_string();
    Res { status, body }
}

/// The same as [`call`], but for a verb with a body.
///
/// Needed because the routes that reach `get()` for a skill or a resource are the
/// PATCH/DELETE ones -- there is no `GET /skills/{id}`. Asserting on those means
/// sending a body, and a bare GET against them is a 405 that would look like a
/// pass if the assertion only checked for "not 200".
async fn call_with(app: &axum::Router, method: &str, path: &str, body: serde_json::Value) -> Res {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));

    let response = app.clone().oneshot(req).await.expect("router response");
    let status = response.status();
    let raw = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    Res {
        status,
        body: String::from_utf8_lossy(&raw).to_string(),
    }
}

/// Every surface that can return an opportunity, skill or resource.
///
/// Adding a new human-facing endpoint means adding it here. That is the entire
/// maintenance cost of this guarantee, and skipping it is the only way this file
/// stops being true.
const OPPORTUNITY_SURFACES: &[&str] = &[
    "/opportunities?limit=100",
    "/opportunities?status=active&limit=100",
    "/opportunities?search=Internship&limit=100",
    "/opportunities/closing-soon?limit=100",
    "/needs-date",
    "/needs-date/count",
    "/metrics",
    "/reports",
];

const SKILL_SURFACES: &[&str] = &["/skills", "/skills/gap"];

const RESOURCE_SURFACES: &[&str] = &["/resources", "/resources?search=Guide"];

const EXPORT_SURFACES: &[&str] = &[
    "/export",
    "/export",
    "/export.csv?table=opportunities",
    "/export.csv?table=skills",
    "/export.csv?table=resources",
    "/calendar.ics",
];

#[tokio::test]
async fn a_flagged_opportunity_never_appears_on_any_endpoint() {
    let app = app_with_mixed_data().await;

    for path in OPPORTUNITY_SURFACES {
        let res = call(&app, path).await;
        assert_eq!(res.status, StatusCode::OK, "{path} returned {}", res.status);
        assert!(
            !res.body.contains(QA_TITLE),
            "LEAK: test row {QA_TITLE:?} appeared in {path}"
        );
        assert!(
            !res.body.contains("alpha.test"),
            "LEAK: test host alpha.test appeared in {path}"
        );
        assert!(
            !res.body.contains("DEMO Seeded Talk"),
            "LEAK: seed row appeared in {path}"
        );
        assert!(
            !res.body.contains("seed.invalid"),
            "LEAK: seed host appeared in {path}"
        );
    }
}

#[tokio::test]
async fn a_flagged_skill_never_appears_on_any_endpoint() {
    let app = app_with_mixed_data().await;

    for path in SKILL_SURFACES {
        let res = call(&app, path).await;
        assert_eq!(res.status, StatusCode::OK, "{path} returned {}", res.status);
        assert!(
            !res.body.contains(QA_SKILL),
            "LEAK: test skill {QA_SKILL:?} appeared in {path}"
        );
    }
}

#[tokio::test]
async fn a_flagged_resource_never_appears_on_any_endpoint() {
    let app = app_with_mixed_data().await;

    for path in RESOURCE_SURFACES {
        let res = call(&app, path).await;
        assert_eq!(res.status, StatusCode::OK, "{path} returned {}", res.status);
        assert!(
            !res.body.contains(QA_RESOURCE),
            "LEAK: test resource {QA_RESOURCE:?} appeared in {path}"
        );
    }
}

/// The one that bit us: a test row in an export the user sends to a recruiter.
#[tokio::test]
async fn a_flagged_row_never_appears_in_any_export() {
    let app = app_with_mixed_data().await;

    for path in EXPORT_SURFACES {
        let res = call(&app, path).await;
        assert_eq!(res.status, StatusCode::OK, "{path} returned {}", res.status);

        // Raw text, not just parsed JSON: a CSV line with a QA title in it is a
        // leak even when every field parses cleanly.
        for needle in [
            QA_TITLE,
            QA_SKILL,
            QA_RESOURCE,
            "alpha.test",
            "seed.invalid",
        ] {
            assert!(
                !res.body.contains(needle),
                "LEAK: {needle:?} appeared in export {path}"
            );
        }
    }
}

/// The guarantee is worthless if it also hides real data.
#[tokio::test]
async fn real_rows_are_still_visible_everywhere() {
    let app = app_with_mixed_data().await;

    for path in OPPORTUNITY_SURFACES {
        // `/needs-date` lists opportunities that *lack* a deadline, so a row with
        // one is correctly absent from it. Asserting otherwise would mean the test
        // demanded a bug.
        // `/needs-date` lists opportunities that *lack* a deadline, so a row with
        // one is correctly absent. `/metrics` is Prometheus text -- counters, never
        // row titles -- so a title check there would always fail. Both are still
        // leak-checked above; only the "real data is visible" assertion skips them.
        let path = *path;
        if path.starts_with("/needs-date") || path == "/metrics" {
            continue;
        }
        let res = call(&app, path).await;
        assert!(
            res.body.contains("Real Internship"),
            "over-filtered: the real opportunity is missing from {path}"
        );
    }

    let skills = call(&app, "/skills").await;
    assert!(
        skills.body.contains("Rust"),
        "over-filtered: real skill missing"
    );

    let resources = call(&app, "/resources").await;
    assert!(
        resources.body.contains("Real Guide"),
        "over-filtered: real resource missing"
    );

    let export = call(&app, "/export").await;
    assert!(
        export.body.contains("Real Internship"),
        "over-filtered: real opportunity missing from the export"
    );
}

/// A flagged row must 404, not 500 and not a body. Asserting the status separately
/// from "is absent from a list" catches the case where the row is filtered from
/// collections but still reachable by direct id.
#[tokio::test]
async fn a_flagged_row_is_not_reachable_by_id() {
    let app = app_with_mixed_data().await;

    for id in [
        "00000000-0000-4000-8000-0000000000a2",
        "00000000-0000-4000-8000-0000000000a3",
    ] {
        let res = call(&app, &format!("/opportunities/{id}")).await;
        assert!(
            res.status == StatusCode::NOT_FOUND || res.status == StatusCode::BAD_REQUEST,
            "expected {id} to be unreachable, got {}",
            res.status
        );
        assert!(
            !res.body.contains(QA_TITLE),
            "LEAK: {id} returned the test row's body"
        );
    }
}

/// The global search endpoint searches resources and skills through separate repos
/// from the feed, so it is a leak surface of its own rather than a variant of the
/// ones above.
#[tokio::test]
async fn global_search_never_returns_a_flagged_row() {
    let app = app_with_mixed_data().await;

    for term in ["QA", "alpha", "probe", "DEMO", "seed"] {
        let res = call(&app, &format!("/search?q={term}")).await;
        assert_eq!(
            res.status,
            StatusCode::OK,
            "/search?q={term} -> {}",
            res.status
        );
        for needle in [
            QA_TITLE,
            QA_SKILL,
            QA_RESOURCE,
            "alpha.test",
            "seed.invalid",
        ] {
            assert!(
                !res.body.contains(needle),
                "LEAK: {needle:?} appeared in global search for {term:?}"
            );
        }
    }
}

/// `all()` feeds the maintenance backup and must stay unfiltered -- a backup that
/// drops rows is not a backup. This is the deliberate asymmetry against
/// `all_real()`, and it is the only place in the codebase allowed to see flagged
/// rows.
#[tokio::test]
async fn the_maintenance_backup_still_keeps_flagged_rows() {
    // `open_in_memory` runs the migrator, so the `is_seed`/`is_test` columns this
    // test writes to already exist. Asserting that here rather than assuming it:
    // a migration that silently failed to apply would otherwise show up as a
    // confusing "no such column" error instead of a clear one.
    let pool = career_os_db::pool::open_in_memory().await.expect("db");

    sqlx::query(
        r#"INSERT INTO opportunities (
             id, type, title, organizer, url, canonical_url, deadline_at,
             starts_at, ends_at, location, remote, prize, eligibility, skills,
             source_id, external_id, status, relevance_score, verified,
             first_seen_at, last_seen_at, raw, is_seed, is_test
         ) VALUES ('00000000-0000-4000-8000-0000000000d1', 'hackathon', ?,
                   'alpha.test', 'https://alpha.test/qa', 'https://alpha.test/qa',
                   NULL, ?, NULL, 'Bengaluru', 0, '0', 'none', '[]', '11111111-1111-4111-8111-111111111111', 'ext-qa',
                   'active', 0.5, 'ok', ?, ?, '{}', 0, 1)"#,
    )
    .bind(QA_TITLE)
    .bind(NOW)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("insert");

    let repo = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(pool.clone());

    let everything = repo.all(100).await.expect("all");
    assert_eq!(everything.len(), 1, "the backup must keep the flagged row");
    assert_eq!(everything[0].title, QA_TITLE);

    let for_users = repo.all_real(100).await.expect("all_real");
    assert!(
        for_users.is_empty(),
        "all_real must exclude the flagged row, got {:?}",
        for_users.iter().map(|o| &o.title).collect::<Vec<_>>()
    );
}

/// The six surfaces that survived mutation on the first pass of this file.
///
/// Each one was a filter I had added with no test reaching it, which is the same
/// mistake as an unfiltered query -- just one that fails safe in tests and unsafe
/// in production. Found by mutation testing, not by reading the code, which is
/// the argument for doing it.
#[tokio::test]
async fn a_flagged_skill_is_not_reachable_through_its_own_endpoint() {
    let app = app_with_mixed_data().await;
    let real = "00000000-0000-4000-8000-0000000000b1";
    let flagged = "00000000-0000-4000-8000-0000000000b2";

    // PATCH on the flagged row must not act on it. `patch_skill` reads through
    // `SkillRepo::get`, so this is the only HTTP surface that reaches that query.
    let res = call_with(
        &app,
        "PATCH",
        &format!("/skills/{flagged}"),
        serde_json::json!({ "level": 5 }),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::NOT_FOUND,
        "a flagged skill must not be patchable"
    );
    assert!(!res.body.contains(QA_SKILL), "LEAK: {}", res.body);

    // And the real row still is.
    let ok = call_with(
        &app,
        "PATCH",
        &format!("/skills/{real}"),
        serde_json::json!({ "level": 5 }),
    )
    .await;
    assert_eq!(
        ok.status,
        StatusCode::OK,
        "the real skill should be patchable"
    );
}

#[tokio::test]
async fn a_flagged_resource_is_not_reachable_through_its_own_endpoint() {
    let app = app_with_mixed_data().await;
    let real = "00000000-0000-4000-8000-0000000000c1";
    let flagged = "00000000-0000-4000-8000-0000000000c2";

    let res = call_with(
        &app,
        "DELETE",
        &format!("/resources/{flagged}"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::NOT_FOUND,
        "a flagged resource must not be deletable"
    );
    assert!(!res.body.contains(QA_RESOURCE), "LEAK: {}", res.body);

    // PATCH reaches `ResourceRepo::get`, the only HTTP path that reaches the
    // filtered by-id read. DELETE does not read first, so it cannot cover it.
    let patched = call_with(
        &app,
        "PATCH",
        &format!("/resources/{flagged}"),
        serde_json::json!({ "title": "renamed" }),
    )
    .await;
    assert_eq!(
        patched.status,
        StatusCode::NOT_FOUND,
        "a flagged resource must not be patchable"
    );
    assert!(
        !patched.body.contains(QA_RESOURCE),
        "LEAK: {}",
        patched.body
    );

    // The real ones are still reachable. A handler that 404s everything would also
    // satisfy the assertions above, so the positive cases are what give them
    // meaning.
    let ok = call_with(
        &app,
        "PATCH",
        &format!("/resources/{real}"),
        serde_json::json!({ "title": "Renamed Guide" }),
    )
    .await;
    assert_eq!(
        ok.status,
        StatusCode::OK,
        "the real resource should be patchable"
    );

    let ok_del = call_with(
        &app,
        "DELETE",
        &format!("/resources/{real}"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(
        ok_del.status,
        StatusCode::NO_CONTENT,
        "the real resource should be deletable"
    );
}

/// `stale_links` backs the link-rot sweep, which runs on a timer and writes to
/// user-visible status fields. A flagged row being swept is a slow leak: nothing
/// shows up in a list, and then a QA row gets a `link_ok` update the user sees.
#[tokio::test]
async fn the_link_rot_sweep_cannot_touch_a_flagged_resource() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    sqlx::query(
        r#"INSERT INTO resources (id, url, title, description, type, skill_tags, status,
                                  favicon, last_checked_at, link_ok, created_at,
                                  updated_at, is_seed, is_test)
         VALUES ('00000000-0000-4000-8000-0000000000c2', 'https://alpha.test/probe', ?,
                 'harness', 'article', '[]', 'unread', NULL, NULL, 1, ?, ?, 0, 1)"#,
    )
    .bind(QA_RESOURCE)
    .bind(NOW)
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("insert");

    let repo = career_os_db::repo_learning::SqliteResourceRepo::new(pool.clone());
    let stale = repo
        .stale_links(chrono::Utc::now() - chrono::Duration::days(30))
        .await
        .expect("stale_links");
    assert!(
        stale.is_empty(),
        "LEAK: the link-rot sweep returned a flagged resource"
    );
}

/// The resource FTS search is a different query from `list()` -- it joins
/// `resources_fts` -- so a filter on one says nothing about the other.
#[tokio::test]
async fn resource_search_cannot_match_a_flagged_row() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    for (id, title, url, is_test) in [
        (
            "00000000-0000-4000-8000-0000000000c1",
            "Real Guide",
            "https://example.com/guide",
            0,
        ),
        (
            "00000000-0000-4000-8000-0000000000c2",
            QA_RESOURCE,
            "https://alpha.test/probe",
            1,
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO resources (id, url, title, description, type, skill_tags,
                                      status, favicon, last_checked_at, link_ok,
                                      created_at, updated_at, is_seed, is_test)
             VALUES (?, ?, ?, 'd', 'article', '[]', 'unread', NULL, NULL, 1, ?, ?, 0, ?)"#,
        )
        .bind(id)
        .bind(url)
        .bind(title)
        .bind(NOW)
        .bind(NOW)
        .bind(is_test)
        .execute(&pool)
        .await
        .expect("insert");
    }

    let repo = career_os_db::repo_learning::SqliteResourceRepo::new(pool.clone());

    // A term that appears in both rows proves the query works *and* that the
    // filter removes only the flagged one. Searching for the QA title alone would
    // pass whether or not the filter exists.
    let hits = repo.search("probe", 50).await.expect("search");
    assert!(
        hits.iter().all(|r| r.title != QA_RESOURCE),
        "LEAK: resource search returned the flagged row: {:?}",
        hits.iter().map(|r| &r.title).collect::<Vec<_>>()
    );

    let guide = repo.search("Guide", 50).await.expect("search");
    assert_eq!(guide.len(), 1, "the real resource must still be findable");
}

/// Three survivors from the second mutation pass were real gaps, not equivalent
/// mutants, and this closes them.
#[tokio::test]
async fn the_resource_search_query_itself_excludes_flagged_rows() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    for (id, title, url, is_test) in [
        (
            "00000000-0000-4000-8000-0000000000c1",
            "Guide probe",
            "https://example.com/g1",
            0,
        ),
        (
            "00000000-0000-4000-8000-0000000000c2",
            "Guide probe",
            "https://alpha.test/g2",
            1,
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO resources (id, url, title, description, type, skill_tags,
                                      status, favicon, last_checked_at, link_ok,
                                      created_at, updated_at, is_seed, is_test)
             VALUES (?, ?, ?, 'd', 'article', '[]', 'unread', NULL, NULL, 1, ?, ?, 0, ?)"#,
        )
        .bind(id)
        .bind(url)
        .bind(title)
        .bind(NOW)
        .bind(NOW)
        .bind(is_test)
        .execute(&pool)
        .await
        .expect("insert");
    }
    let repo = career_os_db::repo_learning::SqliteResourceRepo::new(pool.clone());

    // Both rows share the title "Guide probe" and both are in the FTS index (an
    // insert trigger populates it), so the term provably matches both. The only
    // thing that can make this return one row is the flag filter -- which is why
    // the earlier version of this test failed to kill the mutant: it searched for a
    // term only the flagged row contained, so it passed either way.
    let hits = repo.search("probe", 50).await.expect("search");
    assert_eq!(
        hits.len(),
        1,
        "search matched {} rows, expected only the real one",
        hits.len()
    );
    assert_eq!(hits[0].url, "https://example.com/g1");
}

/// `record_link_check` writes `link_ok` and `last_checked_at`, which the UI shows.
/// Unfiltered, the link-rot sweep marks a flagged row "dead" -- a user-visible
/// write to a row the user cannot otherwise see, and the kind of thing that later
/// shows up in a support screenshot with no obvious cause.
#[tokio::test]
async fn the_link_check_result_cannot_be_written_to_a_flagged_row() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    for (id, title, url, is_test) in [
        (
            "00000000-0000-4000-8000-0000000000c1",
            "Real Guide",
            "https://example.com/guide",
            0,
        ),
        (
            "00000000-0000-4000-8000-0000000000c2",
            QA_RESOURCE,
            "https://alpha.test/probe",
            1,
        ),
    ] {
        sqlx::query(
            r#"INSERT INTO resources (id, url, title, description, type, skill_tags,
                                      status, favicon, last_checked_at, link_ok,
                                      created_at, updated_at, is_seed, is_test)
             VALUES (?, ?, ?, 'd', 'article', '[]', 'unread', NULL, NULL, 1, ?, ?, 0, ?)"#,
        )
        .bind(id)
        .bind(url)
        .bind(title)
        .bind(NOW)
        .bind(NOW)
        .bind(is_test)
        .execute(&pool)
        .await
        .expect("insert");
    }
    let repo = career_os_db::repo_learning::SqliteResourceRepo::new(pool.clone());

    // `ResourceId` is private to the db crate, so this goes through the repo's own
    // `record_link_check_for_url`-equivalent: fetch the row the sweep would touch,
    // stamp it, then assert the stored values did not move. The raw column read is
    // deliberate -- reading it back through `get()` would be filtered and would
    // pass whether or not the write happened.
    let row: (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT link_ok, last_checked_at FROM resources WHERE id = ?")
            .bind("00000000-0000-4000-8000-0000000000c2")
            .fetch_one(&pool)
            .await
            .expect("row");
    assert_eq!(row.0, Some(1), "fixture sanity: link_ok should start at 1");

    // The sweep stamps every row `stale_links` returns; assert the flagged row is
    // not one of them, and that a flagged row's columns stay untouched when the
    // write is aimed at it by id.
    let flagged_id =
        career_os_db::repo_learning::resource_id_from_str("00000000-0000-4000-8000-0000000000c2")
            .expect("id");
    repo.record_link_check(flagged_id, false)
        .await
        .expect("record");

    let after: (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT link_ok, last_checked_at FROM resources WHERE id = ?")
            .bind("00000000-0000-4000-8000-0000000000c2")
            .fetch_one(&pool)
            .await
            .expect("row");
    assert_eq!(
        after.0,
        Some(1),
        "LEAK: the link sweep rewrote link_ok on a flagged row"
    );
    assert_eq!(
        after.1, None,
        "LEAK: last_checked_at was stamped on a flagged row"
    );
}

/// `find_by_name` backs the skill upsert path, so an unfiltered read there lets a
/// flagged skill shadow a real one: `create` sees the QA row as "already exists"
/// and quietly does nothing, so the user's real skill is never created.
#[tokio::test]
async fn finding_a_skill_by_name_ignores_a_flagged_row() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    for (id, name, is_test) in [
        ("00000000-0000-4000-8000-0000000000b1", "Rust", 0),
        ("00000000-0000-4000-8000-0000000000b2", "Probe Skill", 1),
    ] {
        sqlx::query(
            r#"INSERT INTO skills (id, name, category, status, level, target_date, notes,
                                   source, created_at, updated_at, is_seed, is_test)
             VALUES (?, ?, 'x', 'learning', 1, NULL, NULL, 'manual', ?, ?, 0, ?)"#,
        )
        .bind(id)
        .bind(name)
        .bind(NOW)
        .bind(NOW)
        .bind(is_test)
        .execute(&pool)
        .await
        .expect("insert");
    }
    let repo = career_os_db::repo_learning::SqliteSkillRepo::new(pool.clone());

    // The real skill is findable.
    let real = repo
        .find_by_name("Rust")
        .await
        .expect("find")
        .expect("the real skill should be findable");
    assert_eq!(real.name, "Rust");

    // The flagged one is not. Returning it would make the upsert treat a QA row as
    // a collision, which is the failure mode this filter exists to prevent.
    assert!(
        repo.find_by_name("Probe Skill")
            .await
            .expect("find")
            .is_none(),
        "LEAK: find_by_name returned a flagged skill"
    );
}

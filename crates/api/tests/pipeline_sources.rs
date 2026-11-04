//! End-to-end tests for the Pipeline screen's data source.
//!
//! These go through HTTP against a real (in-memory) database rather than calling
//! handlers directly, because the properties being tested are exactly the ones a unit
//! test cannot see: that the counters are derived from the same rows they summarise,
//! and that a source's reported last-OK reflects what was actually recorded.
//!
//! Sources are seeded explicitly rather than relying on the demo seeder, so each
//! test states the exact state it is asserting against.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use career_os_db::repo_ops::SqliteSourceRepo;
use serde_json::Value;
use tower::ServiceExt;

use std::sync::Arc;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

struct Ctx {
    router: axum::Router,
    pool: sqlx::SqlitePool,
}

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

fn from_loopback<B>(req: Request<B>) -> Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

async fn get(c: &Ctx, path: &str) -> (StatusCode, Value) {
    let req = from_loopback(
        Request::builder()
            .uri(path)
            .body(Body::empty())
            .expect("request"),
    );
    let resp = c.router.clone().oneshot(req).await.expect("response");
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .expect("body");
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

/// Inserts a source row directly, so a test states the exact starting state.
async fn seed_source(pool: &sqlx::SqlitePool, name: &str, enabled: bool, schedule: &str) {
    // The id column holds a UUID: `record_run` takes a `SourceId` newtype, so a
    // readable name cannot be reused as one. The name stays the lookup key.
    sqlx::query(
        "INSERT INTO sources (id, type, name, enabled, schedule, config, created_at, updated_at)
         VALUES (?1, 'scrape', ?2, ?3, ?4, '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(career_os_core::ids::SourceId::new().0.to_string())
    .bind(name)
    .bind(i64::from(enabled))
    .bind(schedule)
    .execute(pool)
    .await
    .expect("seed source");
}

/// Looks up a seeded source's id.
///
/// Read back through the repository rather than parsed from the name: `SourceId` is a
/// UUID newtype, so a readable test fixture name is not itself a valid id.
async fn source_id(repo: &SqliteSourceRepo, name: &str) -> career_os_core::ids::SourceId {
    repo.list()
        .await
        .expect("list sources")
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("seeded source {name} missing"))
        .id
}

fn find<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("source {name} missing from {body}"))
}

#[tokio::test]
async fn a_source_that_has_never_synced_reports_no_last_ok() {
    let c = fresh_db().await;
    seed_source(&c.pool, "never-run", true, "0 */6 * * *").await;

    let (status, body) = get(&c, "/api/pipeline/sources").await;
    assert_eq!(status, StatusCode::OK);

    let row = find(&body, "never-run");
    assert_eq!(
        row["lastOkAt"], Value::Null,
        "claiming a last-OK before any sync succeeded is the most misleading thing this endpoint could do"
    );
    assert_eq!(row["collected"], 0);
    assert_eq!(row["lastError"], Value::Null);
    assert_eq!(row["hasData"], false);
}

#[tokio::test]
async fn a_recorded_failure_stores_the_error_and_does_not_advance_last_ok() {
    let c = fresh_db().await;
    seed_source(&c.pool, "flaky", true, "0 */6 * * *").await;
    let repo = SqliteSourceRepo::new(c.pool.clone());
    let id = source_id(&repo, "flaky").await;

    repo.record_run(id, Err("connection reset by peer".to_string()))
        .await
        .expect("record failure");

    let (_, body) = get(&c, "/api/pipeline/sources").await;
    let row = find(&body, "flaky");
    assert_eq!(
        row["lastOkAt"],
        Value::Null,
        "a failure must never move last-OK forward"
    );
    assert_eq!(
        row["lastError"], "connection reset by peer",
        "the actual error text must be visible, not a generic message"
    );
    assert_eq!(row["consecutiveFailures"], 1);
}

#[tokio::test]
async fn a_recorded_success_sets_last_ok_and_clears_the_stored_error() {
    let c = fresh_db().await;
    seed_source(&c.pool, "flaky", true, "0 */6 * * *").await;
    let repo = SqliteSourceRepo::new(c.pool.clone());
    let id = source_id(&repo, "flaky").await;

    repo.record_run(id, Err("timed out".to_string()))
        .await
        .unwrap();
    repo.record_run(id, Ok(())).await.unwrap();

    let (_, body) = get(&c, "/api/pipeline/sources").await;
    let row = find(&body, "flaky");
    assert_ne!(row["lastOkAt"], Value::Null, "a success must set last-OK");
    assert_eq!(
        row["lastError"],
        Value::Null,
        "a success must clear the error"
    );
    assert_eq!(
        row["consecutiveFailures"], 0,
        "the streak resets on success rather than accumulating forever"
    );
}

#[tokio::test]
async fn counters_agree_with_the_rows_they_summarise() {
    let c = fresh_db().await;
    seed_source(&c.pool, "on-a", true, "*/30 * * * *").await;
    seed_source(&c.pool, "on-b", true, "0 */6 * * *").await;
    seed_source(&c.pool, "off", false, "0 */6 * * *").await;
    let repo = SqliteSourceRepo::new(c.pool.clone());
    // Make one row failing so that counter has something real to count.
    let off = source_id(&repo, "off").await;
    for _ in 0..4 {
        let _ = repo.record_run(off, Err("nope".into())).await;
    }

    let (status, body) = get(&c, "/api/pipeline/sources").await;
    assert_eq!(status, StatusCode::OK);
    let rows = body["sources"].as_array().unwrap();
    let counters = &body["counters"];

    assert_eq!(
        counters["total"],
        rows.len(),
        "total must equal the row count"
    );
    assert_eq!(
        counters["enabled"],
        Value::from(rows.iter().filter(|s| s["enabled"] == true).count()),
        "enabled must equal the enabled rows"
    );
    assert_eq!(
        counters["failing"],
        Value::from(rows.iter().filter(|s| s["health"] == "failing").count()),
        "failing must equal the failing rows"
    );
    let sum: i64 = rows
        .iter()
        .map(|s| s["collected"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(
        counters["collected"],
        Value::from(sum),
        "collected must be the sum of the rows, counted once"
    );
    assert_eq!(counters["enabled"], 2);
    // Absolute. The previous version compared this to a recount of the same rows it
    // was derived from, so hardcoding the counter to 0 passed whenever no source was
    // failing -- which is exactly the case that was never exercised.
    assert_eq!(
        counters["failing"], 1,
        "the auto-disabled source must be counted as failing, got {}",
        counters["failing"]
    );
    assert_eq!(
        counters["enabled"], 2,
        "auto-disable must not hide from enabled"
    );
    assert_eq!(
        find(&body, "off")["health"],
        "failing",
        "an auto-disabled source must still report the fault, not a bland 'disabled'"
    );
    assert_eq!(
        find(&body, "off")["enabled"],
        false,
        "auto-disable must still take effect"
    );
}

#[tokio::test]
async fn a_disabled_source_reports_no_next_run_and_an_enabled_one_does() {
    let c = fresh_db().await;
    seed_source(&c.pool, "on", true, "*/30 * * * *").await;
    seed_source(&c.pool, "off", false, "*/30 * * * *").await;

    let (_, body) = get(&c, "/api/pipeline/sources").await;
    assert_eq!(
        find(&body, "off")["nextRunAt"],
        Value::Null,
        "a disabled source must not promise a run that cannot happen"
    );
    let next = find(&body, "on")["nextRunAt"]
        .as_str()
        .expect("an enabled source must show its next run")
        .to_string();
    let when: chrono::DateTime<chrono::Utc> = next.parse().expect("rfc3339");
    assert!(
        when > chrono::Utc::now(),
        "next run must be in the future, got {next}"
    );
}

#[tokio::test]
async fn collected_counts_only_rows_carrying_that_source_id() {
    let c = fresh_db().await;
    seed_source(&c.pool, "counted", true, "0 * * * *").await;
    seed_source(&c.pool, "other", true, "0 * * * *").await;
    let repo = SqliteSourceRepo::new(c.pool.clone());

    // A row with NO source_id at all. The count query filters these out; a mutant
    // that drops the filter would fold this row into the total, which the previous
    // version of this test could not see because every row it made had a source.
    sqlx::query(
        "INSERT INTO opportunities
         (id, type, title, organizer, url, canonical_url, source_id,
          first_seen_at, last_seen_at)
         VALUES ('orphan', 'internship', 'no source', '', 'https://example.com/orphan',
                 'https://example.com/orphan', '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&c.pool)
    .await
    .expect("insert source-less opportunity");

    let counted = source_id(&repo, "counted").await;
    let other = source_id(&repo, "other").await;
    for (i, src) in [counted, counted, other].iter().enumerate() {
        sqlx::query(
            "INSERT INTO opportunities
             (id, type, title, organizer, url, canonical_url, source_id,
              first_seen_at, last_seen_at)
             VALUES (?1, 'internship', ?2, '', ?3, ?3, ?4,
                     '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(format!("opp-{i}"))
        .bind(format!("row {i}"))
        .bind(format!("https://example.com/x/{i}"))
        .bind(src.0.to_string())
        .execute(&c.pool)
        .await
        .expect("insert opportunity");
    }

    let (_, body) = get(&c, "/api/pipeline/sources").await;
    assert_eq!(
        find(&body, "counted")["collected"],
        2,
        "must count this source's rows, not rows in general"
    );
    assert_eq!(find(&body, "other")["collected"], 1);
}

#[tokio::test]
async fn an_unparseable_schedule_reports_no_next_run_instead_of_failing() {
    let c = fresh_db().await;
    seed_source(&c.pool, "bad-cron", true, "every other tuesday").await;

    let (status, body) = get(&c, "/api/pipeline/sources").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "one malformed schedule must not break the whole screen"
    );
    assert_eq!(find(&body, "bad-cron")["nextRunAt"], Value::Null);
}

#[tokio::test]
async fn the_bare_path_works_too_like_every_other_route_here() {
    let c = fresh_db().await;
    seed_source(&c.pool, "x", true, "0 * * * *").await;
    assert_eq!(get(&c, "/api/pipeline/sources").await.0, StatusCode::OK);
    assert_eq!(
        get(&c, "/pipeline/sources").await.0,
        StatusCode::OK,
        "the unprefixed route must exist as well"
    );
}

/// A source switched off while healthy must report `disabled`.
///
/// This is the other half of the health fix and it was uncovered: the mutation that
/// removed the enabled check survived, because every disabled source in the suite was
/// also a *failing* one. A user disabling a working source is the ordinary case and
/// has no coverage at all.
#[tokio::test]
async fn a_source_disabled_while_healthy_reports_disabled_not_ok() {
    let c = fresh_db().await;
    seed_source(&c.pool, "switched-off", false, "0 * * * *").await;
    let repo = SqliteSourceRepo::new(c.pool.clone());
    let id = source_id(&repo, "switched-off").await;

    // One successful run, so the source is genuinely healthy -- then the user turns
    // it off. Without the enabled check this reports "ok".
    repo.record_run(id, Ok(())).await.unwrap();
    sqlx::query("UPDATE sources SET enabled = 0 WHERE id = ?")
        .bind(id.0.to_string())
        .execute(&c.pool)
        .await
        .unwrap();

    let (_, body) = get(&c, "/api/pipeline/sources").await;
    let row = find(&body, "switched-off");
    assert_eq!(
        row["health"], "disabled",
        "a deliberately switched-off source is disabled, not ok"
    );
    // Its last-OK history is still real and must survive being switched off.
    assert_ne!(
        row["lastOkAt"],
        Value::Null,
        "switching a source off must not erase when it last worked"
    );
    assert_eq!(row["nextRunAt"], Value::Null, "and it has no next run");
}

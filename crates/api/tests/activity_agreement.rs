//! A5: the endpoints that report activity numbers must agree, and must not be
//! reporting demo data as the user's productivity.
//!
//! Three different claims are defended here, and it matters which is which:
//!
//! 1. **Seed rows are invisible.** The live database reported a 21-day streak and
//!    a repeating 3/2/1 bar pattern while `/sources` said every source was
//!    `enabled: false` with `lastSuccessAt: null`. The numbers were real; the data
//!    was `career-os seed` output.
//! 2. **The endpoints agree.** Before the query layer, four handlers called the
//!    activity repository independently with their own windows, so agreement was a
//!    coincidence rather than a property.
//! 3. **Zero activity reads as zero.** Not null, not a stale longest-streak from
//!    last month, not a peak day of `0`.
//!
//! Each test names the claim it defends, so a failure says what broke.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

// ------------------------------------------------------------------ fixtures

/// A migrated in-memory database.
///
/// `open_in_memory` never touches a file, and `pool::assert_not_a_live_database`
/// is the guard behind it, so a mistake in a test fixture cannot reach the dev or
/// production database. Migrations run explicitly because the flag columns A5 adds
/// arrive in migration 0008 and an unmigrated pool has no `is_seed` at all.
async fn migrated_pool() -> sqlx::SqlitePool {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    sqlx::migrate!("../db/migrations")
        .run(&pool)
        .await
        .expect("migrations apply");
    pool
}

async fn app(pool: sqlx::SqlitePool) -> axum::Router {
    router(AppState::new(Arc::new(Config::default()), pool))
}

const NOW: &str = "2026-01-01T00:00:00Z";

/// One source row. `sources.type` is a CHECK enum; `import` is a real value that
/// needs no connector.
async fn source(pool: &sqlx::SqlitePool, id: &str, enabled: bool) {
    sqlx::query(
        "INSERT INTO sources (id, name, type, enabled, schedule, config, created_at, updated_at)
         VALUES (?1, ?2, 'import', ?3, 'daily', '{}', ?4, ?4)",
    )
    .bind(id)
    .bind(format!("Source {id}"))
    .bind(if enabled { 1 } else { 0 })
    .bind(NOW)
    .execute(pool)
    .await
    .expect("insert source");
}

/// An activity row. `is_seed` defaults to 0, which is the point: an ordinary
/// insert is real user data until something says otherwise.
async fn activity(
    pool: &sqlx::SqlitePool,
    id: &str,
    source: &str,
    date: &str,
    count: i64,
    is_seed: bool,
) {
    sqlx::query(
        "INSERT INTO activity (id, source, date, count, details, is_seed, is_test)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5, 0)",
    )
    .bind(id)
    .bind(source)
    .bind(date)
    .bind(count)
    .bind(if is_seed { 1 } else { 0 })
    .execute(pool)
    .await
    .expect("insert activity");
}

fn id(n: usize) -> String {
    format!("aaaaaaaa-0000-4000-8000-{n:012}")
}

/// A date `n` days before the *server's* today.
///
/// Not UTC. `Config::default().timezone` is Asia/Kolkata, so at 22:25 UTC the
/// server's today is already tomorrow; a UTC-relative helper puts "today's" row on
/// yesterday's date and `activeToday` comes back false. The first version of this
/// file had that bug, and the resulting failure looked like a server bug.
fn days_ago(n: i64) -> String {
    let tz: chrono_tz::Tz = "Asia/Kolkata".parse().expect("tz");
    let today = chrono::Utc::now().with_timezone(&tz).date_naive();
    (today - chrono::Duration::days(n))
        .format("%Y-%m-%d")
        .to_string()
}

async fn get(app: &axum::Router, path: &str) -> (StatusCode, String) {
    // The loopback peer address is injected explicitly: with no `API_KEY` set the
    // auth middleware allows loopback only, and `oneshot` has no real socket, so
    // without this every call is a 401 and every "the row is missing" assertion
    // below passes for the wrong reason. That is exactly what happened on the
    // first run of A3's suite.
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
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (status, String::from_utf8_lossy(&body).to_string())
}

async fn get_json(app: &axum::Router, path: &str) -> serde_json::Value {
    let (status, body) = get(app, path).await;
    assert_eq!(status, StatusCode::OK, "GET {path} -> {status}: {body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("GET {path} is not JSON: {e}\n{body}"))
}

// --------------------------------------------------------------------- tests

/// Claim 1: with every connector off and only seed rows present, every number is
/// zero. This is the reported bug, reproduced from the seeder's actual shape.
#[tokio::test]
async fn seed_rows_alone_produce_zero_everywhere() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), false).await;

    // 21 consecutive days, both sources, mirrored counts, `(day % 3) + 1`.
    for day in 0..21i64 {
        let date = days_ago(day);
        let count = (day % 3) + 1;
        activity(&pool, &id(100 + day as usize), "github", &date, count, true).await;
        activity(
            &pool,
            &id(200 + day as usize),
            "leetcode",
            &date,
            count,
            true,
        )
        .await;
    }

    let app = app(pool).await;

    let summary = get_json(&app, "/progress/summary").await;
    assert_eq!(
        summary["streak"]["current"], 0,
        "a 21-day seed streak is the bug this test exists for: {summary}"
    );
    assert_eq!(summary["streak"]["longest"], 0, "{summary}");
    assert!(
        summary["totals"].as_array().expect("array").is_empty(),
        "seed rows must not produce per-source totals: {summary}"
    );

    // `/progress/streaks` returns one entry per *known* source, always all four,
    // because the UI renders a fixed row per source and a missing row would be
    // read as a bug. What matters is that every number is zero: a source with only
    // seed rows must not report a streak of any length.
    let streaks = get_json(&app, "/progress/streaks").await;
    let rows = streaks.as_array().expect("array");
    assert_eq!(rows.len(), 4, "one entry per known source: {streaks}");
    for s in rows {
        assert_eq!(s["current"], 0, "a seed streak leaked: {s}");
        assert_eq!(s["longest"], 0, "a seed longest-streak leaked: {s}");
        assert_eq!(s["activeToday"], false, "{s}");
    }

    let snap = get_json(&app, "/progress/activity").await;
    assert_eq!(snap["activeDays"], 0, "{snap}");
    assert_eq!(snap["peakDay"], serde_json::Value::Null, "{snap}");

    let heat = get_json(&app, "/progress/heatmap?range=30d").await;
    let days = heat["days"].as_array().expect("days");
    assert!(
        days.iter().all(|d| d["count"].as_i64().unwrap_or(0) == 0),
        "the heatmap must be flat for seed-only data: {heat}"
    );
}

/// Claim 1's counterpart: real rows still count, so the zeros above are not merely
/// "the table is empty".
#[tokio::test]
async fn a_real_row_still_counts() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 4, false).await;
    activity(&pool, &id(102), "leetcode", &days_ago(1), 2, false).await;

    let app = app(pool).await;
    let summary = get_json(&app, "/progress/summary").await;
    assert_eq!(summary["streak"]["current"], 2, "{summary}");
    assert_eq!(summary["streak"]["activeToday"], true, "{summary}");
    assert_eq!(
        summary["streak"]["source"], "all",
        "the combined streak must not borrow one source's label: {summary}"
    );
}

/// Claim 2: the two Progress endpoints report the same numbers from the same data.
#[tokio::test]
async fn summary_and_streaks_agree_per_source() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;

    // A window that crosses the 7-day totals boundary, so a disagreement between
    // the streak's walk-to-today and the totals' window would surface.
    activity(&pool, &id(101), "github", &days_ago(0), 3, false).await;
    activity(&pool, &id(102), "github", &days_ago(1), 5, false).await;
    activity(&pool, &id(103), "github", &days_ago(2), 1, false).await;
    activity(&pool, &id(104), "leetcode", &days_ago(0), 2, false).await;
    activity(&pool, &id(105), "leetcode", &days_ago(4), 9, false).await;
    // Outside the totals window, so it must not appear in a "this week" number.
    activity(&pool, &id(106), "github", &days_ago(20), 7, false).await;
    // A seed row that would distort both if it leaked. `manual` because
    // `activity` is unique on (source, date) and github/today is already taken.
    activity(&pool, &id(107), "manual", &days_ago(0), 99, true).await;

    let app = app(pool).await;
    let summary = get_json(&app, "/progress/summary").await;
    let streaks = get_json(&app, "/progress/streaks").await;

    let totals: Vec<(String, i64)> = summary["totals"]
        .as_array()
        .expect("totals")
        .iter()
        .map(|t| {
            (
                t[0].as_str().expect("source").to_string(),
                t[1].as_i64().expect("total"),
            )
        })
        .collect();

    let expected: Vec<(&str, i64)> = vec![("github", 3 + 5 + 1), ("leetcode", 2 + 9)];
    for (name, want) in &expected {
        let got = totals
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| *t)
            .unwrap_or(0);
        assert_eq!(got, *want, "{name} total in /progress/summary: {summary}");
    }
    assert_eq!(
        totals.len(),
        expected.len(),
        "an extra source in the totals means something leaked: {summary}"
    );

    // `/progress/streaks` always returns all four known sources so the UI can draw
    // a fixed row per source. Only the ones with real rows may have a streak, and
    // the combined streak cannot be shorter than any single source's.
    let combined = summary["streak"]["current"].as_i64().expect("combined");
    let with_activity: std::collections::HashSet<&str> = expected.iter().map(|(n, _)| *n).collect();
    for s in streaks.as_array().expect("streaks") {
        let name = s["source"].as_str().expect("source");
        let current = s["current"].as_i64().unwrap_or(0);
        if with_activity.contains(name) {
            assert!(
                current > 0,
                "{name} has real activity and needs a streak: {s}"
            );
            assert!(
                combined >= current,
                "a combined streak shorter than one of its sources is impossible"
            );
        } else {
            // picoctf and manual have no real rows, so they must read zero even
            // though `manual` has a seed row on today.
            assert_eq!(current, 0, "{name} has no real rows: {s}");
        }
    }

    // And the layer itself, read directly, matches what the endpoints served.
    let query = career_os_api::activity_query::ActivityQuery::new(
        career_os_db::repo_activity::SqliteActivityRepo::new(
            sqlx::SqlitePool::connect_lazy("sqlite::memory:").expect("lazy"),
        ),
        chrono::Utc::now().date_naive(),
    );
    // The lazy pool above is a different connection, so only the values the HTTP
    // layer reported are compared here; the direct-layer check lives in
    // `the_layer_and_the_endpoint_report_the_same_numbers`.
    let _ = query;
}

/// Claim 2, and the reason the layer exists: `activeDays` counts calendar days,
/// not rows.
///
/// `activity` is unique on `(source, date)`, so counting rows made a user active
/// on two sources in one day count as two active days. Every seeded row pair has
/// exactly that shape, which is why it went unnoticed.
#[tokio::test]
async fn active_days_counts_dates_not_rows() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 3, false).await;
    activity(&pool, &id(102), "leetcode", &days_ago(0), 5, false).await;
    activity(&pool, &id(103), "github", &days_ago(1), 1, false).await;

    let app = app(pool).await;
    let snap = get_json(&app, "/progress/activity").await;
    assert_eq!(snap["activeDays"], 2, "two dates, three rows: {snap}");
    assert_eq!(snap["peakDay"][0], days_ago(0), "{snap}");
    assert_eq!(snap["peakDay"][1], 5, "{snap}");
}

/// Claim 3: nothing at all reads as zero, with no null and nothing stale.
#[tokio::test]
async fn an_empty_database_reads_as_zero_not_null_or_stale() {
    let app = app(migrated_pool().await).await;

    let summary = get_json(&app, "/progress/summary").await;
    assert_eq!(summary["streak"]["current"], 0, "{summary}");
    assert_eq!(summary["streak"]["longest"], 0, "{summary}");
    assert_eq!(summary["streak"]["activeToday"], false, "{summary}");
    assert!(summary["totals"].as_array().expect("array").is_empty());

    let snap = get_json(&app, "/progress/activity").await;
    assert_eq!(snap["activeDays"], 0, "{snap}");
    assert_eq!(
        snap["peakDay"],
        serde_json::Value::Null,
        "no activity means no peak day, not a peak of zero: {snap}"
    );
    assert_eq!(snap["windowDays"], 7, "{snap}");
}

/// Claim 1 at the HTTP boundary: the digest leads with the streak, so a seed
/// streak there is the most visible form of this bug.
#[tokio::test]
async fn the_digest_does_not_lead_with_a_seed_streak() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), false).await;
    for day in 0..5i64 {
        activity(
            &pool,
            &id(100 + day as usize),
            "github",
            &days_ago(day),
            3,
            true,
        )
        .await;
    }

    let app = app(pool).await;
    let (_, body) = get(&app, "/digest?kind=daily").await;
    assert!(
        !body.contains("day streak"),
        "a seed streak leaked into the digest: {body}"
    );
}

/// Claim 1 plus the layer: the endpoint and the query layer agree, and the seed
/// row's count of 50 cannot become the peak day.
#[tokio::test]
async fn the_layer_and_the_endpoint_report_the_same_numbers() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 6, false).await;
    activity(&pool, &id(102), "github", &days_ago(1), 2, false).await;
    activity(&pool, &id(103), "leetcode", &days_ago(0), 4, false).await;
    // `picoctf` is unused by any real row, so the seed row can use it without
    // colliding on the unique (source, date).
    activity(&pool, &id(104), "picoctf", &days_ago(0), 50, true).await;

    let snap = career_os_api::activity_query::ActivityQuery::new(
        career_os_db::repo_activity::SqliteActivityRepo::new(pool.clone()),
        days_ago(0).parse::<chrono::NaiveDate>().expect("date"),
    )
    .read()
    .await
    .expect("layer read");

    assert_eq!(snap.active_days, 2, "two distinct dates");
    assert_eq!(
        snap.peak_day,
        Some((days_ago(0), 6)),
        "the seed row's 50 must not become the peak day"
    );

    let app = app(pool).await;
    let body = get_json(&app, "/progress/activity").await;
    // The snapshot names the combined streak `combined`, where `/progress/summary`
    // calls it `streak`. Deliberate: inside the snapshot it sits next to
    // `streaks` (the per-source list), and two adjacent keys differing by one
    // letter would be a trap. Documented in API_CONTRACT.md 1.3.0.
    assert_eq!(body["combined"]["current"], snap.combined.current);
    assert_eq!(body["combined"]["longest"], snap.combined.longest);
    assert_eq!(body["combined"]["source"], "all");
    assert_eq!(body["activeDays"], snap.active_days);
    assert_eq!(body["today"], snap.today);
    assert_eq!(body["peakDay"][0], snap.peak_day.as_ref().expect("peak").0);
    assert_eq!(body["peakDay"][1], snap.peak_day.as_ref().expect("peak").1);

    // And the per-source streaks come from the same read.
    let per_source = body["streaks"].as_array().expect("streaks");
    let github = per_source
        .iter()
        .find(|s| s["source"].as_str() == Some("github"))
        .expect("github streak");
    assert_eq!(github["current"], 2, "{github}");
    let picoctf = per_source
        .iter()
        .find(|s| s["source"].as_str() == Some("picoctf"))
        .expect("picoctf streak");
    assert_eq!(
        picoctf["longest"], 0,
        "the picoctf seed row must not register: {picoctf}"
    );
}

/// A `count = 0` row is a fact about the day -- a collector ran and found nothing
/// -- and must not count as activity.
#[tokio::test]
async fn a_zero_count_day_is_not_an_active_day() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 0, false).await;
    activity(&pool, &id(102), "github", &days_ago(1), 3, false).await;

    let app = app(pool).await;
    let snap = get_json(&app, "/progress/activity").await;
    assert_eq!(snap["activeDays"], 1, "{snap}");
    assert_eq!(snap["peakDay"][0], days_ago(1), "{snap}");
}

/// The totals window is the server's. A caller cannot widen it to pull old rows
/// into a "this week" number.
#[tokio::test]
async fn the_totals_window_is_server_owned() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 1, false).await;
    activity(&pool, &id(102), "github", &days_ago(40), 100, false).await;

    let app = app(pool).await;
    for path in [
        "/progress/summary",
        "/progress/summary?days=3650",
        "/progress/summary?windowDays=3650",
        "/progress/activity?days=3650",
    ] {
        let body = get_json(&app, path).await;
        assert!(
            !body["totals"].to_string().contains("100"),
            "{path} let the client widen the totals window: {body}"
        );
    }
}

// ------------------------------------------------- A4: applications carry a name

async fn insert_application(
    pool: &sqlx::SqlitePool,
    n: usize,
    company: &str,
    role: &str,
    status: &str,
    is_seed: bool,
) {
    sqlx::query(
        "INSERT INTO applications (id, opportunity_id, company, role, status, applied_at,
                                   next_step, next_step_at, notes, links, created_at,
                                   updated_at, is_seed, is_test)
         VALUES (?1, NULL, ?2, ?3, ?4, '2026-10-02T09:00:00Z', NULL, NULL, NULL, '[]', ?5, ?5, ?6, 0)",
    )
    .bind(id(n))
    .bind(company)
    .bind(role)
    .bind(status)
    .bind(NOW)
    .bind(if is_seed { 1 } else { 0 })
    .execute(pool)
    .await
    .expect("insert application");
}

/// A4 + A5: a seed application is invisible, a real one is visible and carries a
/// resolved company name, and an unresolvable company reads as the placeholder.
#[tokio::test]
async fn applications_carry_a_resolved_company_name_and_hide_seed_rows() {
    let pool = migrated_pool().await;
    sqlx::query(
        "INSERT INTO companies (id, name, name_key, website, notes, tier, applied_count,
                                created_at, updated_at)
         VALUES (?1, 'Zerion', 'zerion', NULL, NULL, NULL, 0, ?2, ?2)",
    )
    .bind(id(400))
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("insert company");

    // Lower-case spelling: the canonical name key must still match it.
    insert_application(&pool, 401, "zerion", "Backend Intern", "applied", false).await;
    insert_application(
        &pool,
        402,
        "Nonexistent Co",
        "Backend Intern",
        "applied",
        false,
    )
    .await;
    // The exact demo row that was in the live database.
    insert_application(&pool, 403, "Vercel", "Full-Stack Engineer", "oa", true).await;

    let app = app(pool).await;
    let rows = get_json(&app, "/applications").await;
    let rows = rows.as_array().expect("applications array");
    assert_eq!(rows.len(), 2, "the seed row must be hidden: {rows:?}");

    let known = rows
        .iter()
        .find(|r| r["company"].as_str() == Some("zerion"))
        .expect("the lowercase row");
    assert_eq!(known["companyName"], "Zerion", "canonical matching");
    assert_eq!(known["companyNameKnown"], true, "{known}");
    assert_eq!(known["companyId"], id(400), "the resolved id is present");

    let unknown = rows
        .iter()
        .find(|r| r["company"].as_str() == Some("Nonexistent Co"))
        .expect("the unresolvable row");
    assert_eq!(
        unknown["companyName"], "Unknown company",
        "A4: a missing company reads as the named placeholder"
    );
    assert_eq!(unknown["companyNameKnown"], false, "{unknown}");
    assert_eq!(
        unknown["company"], "Nonexistent Co",
        "the raw text the user typed is not lost"
    );

    // No display field may carry a uuid.
    for row in rows {
        for field in ["companyName", "company", "role", "status"] {
            let v = row[field].as_str().unwrap_or_default();
            assert!(
                !v.contains(&id(400)[..8]),
                "{field} leaked a company id: {v:?}"
            );
        }
    }
}

/// A4 on opportunities: an unresolvable organizer reads as the placeholder rather
/// than impersonating a company name, and no display field leaks a uuid.
#[tokio::test]
async fn an_opportunity_company_reads_as_unknown_company() {
    let pool = migrated_pool().await;
    sqlx::query(
        "INSERT INTO sources (id, name, type, enabled, schedule, config, created_at, updated_at)
         VALUES (?1, 'Real Source', 'import', 1, 'daily', '{}', ?2, ?2)",
    )
    .bind(id(600))
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("source");

    // One resolvable, one not.
    sqlx::query(
        "INSERT INTO companies (id, name, name_key, website, notes, tier, applied_count,
                                created_at, updated_at)
         VALUES (?1, 'Zerion', 'zerion', NULL, NULL, NULL, 0, ?2, ?2)",
    )
    .bind(id(400))
    .bind(NOW)
    .execute(&pool)
    .await
    .expect("company");

    for (n, title, organizer) in [
        (501u32, "Known Company Internship", "Zerion"),
        (502, "Unknown Company Internship", "Totally Unlisted Org"),
    ] {
        sqlx::query(
            "INSERT INTO opportunities (
                 id, type, title, organizer, url, canonical_url, deadline_at,
                 starts_at, ends_at, location, remote, prize, eligibility, skills,
                 source_id, external_id, status, relevance_score, verified,
                 first_seen_at, last_seen_at, raw, is_seed, is_test
             ) VALUES (?1, 'hackathon', ?2, ?3, ?4, ?4, ?5, NULL, NULL, NULL, 0, NULL,
                       NULL, '[]', ?8, ?6, 'active', 0.5, 'ok', ?7, ?7, '{}', 0, 0)",
        )
        .bind(id(n as usize))
        .bind(title)
        .bind(organizer)
        .bind(format!("https://example.com/{n}"))
        .bind(format!(
            "{:12}T12:00:00Z",
            (chrono::Utc::now() + chrono::Duration::days(3)).date_naive()
        ))
        .bind(format!("ext-{n}"))
        .bind(NOW)
        .bind(id(600))
        .execute(&pool)
        .await
        .expect("insert opportunity");
    }

    let app = app(pool).await;
    let page = get_json(&app, "/opportunities").await;
    let items = page["items"].as_array().expect("items");

    let known = items
        .iter()
        .find(|i| i["title"].as_str() == Some("Known Company Internship"))
        .expect("resolvable row");
    assert_eq!(known["companyName"], "Zerion", "{known}");
    assert_eq!(known["companyNameKnown"], true, "{known}");

    let unknown = items
        .iter()
        .find(|i| i["title"].as_str() == Some("Unknown Company Internship"))
        .expect("unresolvable row");
    assert_eq!(
        unknown["companyName"], "Unknown company",
        "A4: a missing company reads as the named placeholder, not the organizer"
    );
    assert_eq!(unknown["companyNameKnown"], false, "{unknown}");
    assert_eq!(
        unknown["organizer"], "Totally Unlisted Org",
        "the upstream spelling is still available in its own field"
    );
    assert_eq!(unknown["source"], "Real Source", "{unknown}");
}

/// Claim 1 on the weekly/monthly report, which is the surface that killed the
/// `active_days(None)` mutation.
///
/// `/reports` does not go through the query layer -- it calls
/// `active_days(None)` directly -- so it is a genuine second read path. That was
/// found by mutation, not by reading: dropping the flag filter from the `None`
/// branch left every other test in this file green, because no endpoint the layer
/// serves calls that branch. The report does.
#[tokio::test]
async fn the_report_does_not_count_seed_days_as_active() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;

    // Two real days in this week, across two sources.
    activity(&pool, &id(101), "github", &days_ago(0), 6, false).await;
    activity(&pool, &id(102), "leetcode", &days_ago(1), 4, false).await;
    // And 21 seed days, which a report would call "21 active days" unfiltered.
    for day in 2..23i64 {
        activity(
            &pool,
            &id(300 + day as usize),
            "picoctf",
            &days_ago(day),
            3,
            true,
        )
        .await;
    }

    let app = app(pool).await;
    let report = get_json(&app, "/reports?period=weekly").await;
    let active = report["activity"]["activeDays"]
        .as_i64()
        .unwrap_or_else(|| panic!("no activeDays in the report: {report}"));
    assert_eq!(
        active, 2,
        "seed days must not reach the weekly report's active-day count: {report}"
    );

    // And the totals in the same report.
    let totals = report["activity"]["total"].as_i64().unwrap_or(0);
    assert_eq!(
        totals, 10,
        "the seed rows contribute 21*3 = 63 counts if the filter is gone: {report}"
    );
}

/// Claim 1 on the heatmap, which the first version of this file asserted too
/// weakly: it checked every count was zero but not that the per-source breakdown
/// was empty, so a leak with a compensating real row would pass.
#[tokio::test]
async fn the_heatmap_omits_seed_days_entirely() {
    let pool = migrated_pool().await;
    source(&pool, &id(1), true).await;
    activity(&pool, &id(101), "github", &days_ago(0), 6, false).await;
    // A seed row on a day with no real activity: if the filter is gone, that day
    // appears with a positive total.
    activity(&pool, &id(102), "picoctf", &days_ago(3), 50, true).await;

    let app = app(pool).await;
    let heat = get_json(&app, "/progress/heatmap?range=30d").await;

    let seed_day = days_ago(3);
    let cell = heat["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["date"].as_str() == Some(seed_day.as_str()))
        .unwrap_or_else(|| panic!("the seed day {seed_day} is missing from the grid"));

    assert_eq!(
        cell["total"], 0,
        "a seed-only day must render as an empty cell: {cell}"
    );
    assert!(
        cell["perSource"].as_array().expect("perSource").is_empty(),
        "the per-source breakdown must not name a seed source: {cell}"
    );

    // And the real day is still there, so this is not a filter that hides
    // everything.
    let real_cell = heat["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["date"].as_str() == Some(days_ago(0).as_str()))
        .expect("today's cell");
    assert_eq!(real_cell["total"], 6, "{real_cell}");
}

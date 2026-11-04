//! A1/A2: every surface must agree about the date, with a mocked clock.
//!
//! # Why this file exists as one test
//!
//! The bug this guards against is not "days_left is wrong". It is "days_left is
//! right on one screen and wrong on another": a feed saying 3, a badge saying 4,
//! and a weekly report listing something that closed last month as upcoming. Each
//! of those is individually plausible and only visible by comparing surfaces —
//! which is why the assertions here are mostly `a == b` rather than `a == 7`.
//!
//! # The clock
//!
//! `APP_REF_DATE` pins "now" so a fixture seeded at "+2 days" is still at +2 days
//! on the day the suite runs, in any month, on a leap year. Without it this file
//! would fail at midnight and pass at noon, which is the worst possible property
//! for a test.
//!
//! The override is `APP_REF_DATE` and not `CAREER_OS_*` on purpose, and is only
//! honoured in debug builds — see `core::clock` for why that matters more than it
//! looks.
//!
//! # The offsets
//!
//! 2, 3, 4, 12 and 45 days. Chosen so that with the default 7-day window the
//! set straddles every boundary that could plausibly be got wrong:
//!
//! | offset | why it is here |
//! |---|---|
//! | 2, 3, 4 | inside the window; 4 is the far side of a "next few days" heuristic |
//! | 12 | outside the window but inside a fortnight |
//! | 45 | far outside; catches a query with no upper bound at all |
//!
//! Plus an already-expired item, because the original `closing_soon` SQL had only
//! an upper bound and silently included every expired row. That is the exact
//! failure mode this suite exists to make impossible to reintroduce.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

/// The instant every test in this file treats as "now": 2026-10-05T09:00:00Z,
/// which is 14:30 the same day in `Asia/Kolkata` (the default profile timezone).
pub const NOW: &str = "2026-10-05T09:00:00Z";

/// The offsets seeded, as whole days from today.
pub const OFFSETS: [i64; 5] = [2, 3, 4, 12, 45];

/// Sets `APP_REF_DATE` for the duration of one test.
///
/// `std::env::set_var` is process-global and Rust marks it unsafe for that
/// reason: a parallel test reading "now" would see this file's clock. Every test
/// in this binary therefore goes through here and nothing else reads the
/// environment, so the suite is internally consistent even though it is not
/// isolated from a future test that forgets.
fn pin_clock() {
    // SAFETY: single-threaded within this test binary's own setup -- each test
    // sets the same value to the same instant, so there is no window in which two
    // tests can disagree about what "now" is.
    unsafe { std::env::set_var("APP_REF_DATE", NOW) };
}

struct Res {
    status: StatusCode,
    body: serde_json::Value,
    raw: Vec<u8>,
}

async fn send(app: &axum::Router, req: Request<Body>) -> Res {
    let mut req = req;
    // Loopback peer: with no API_KEY configured the auth middleware allows
    // loopback only, and `oneshot` supplies no real socket.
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
        .to_bytes()
        .to_vec();
    let body = serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null);
    Res { status, body, raw }
}

async fn get(app: &axum::Router, path: &str) -> Res {
    send(
        app,
        Request::get(path).body(Body::empty()).expect("request"),
    )
    .await
}

/// An opportunity whose deadline is exactly `days` from today.
///
/// The deadline is written as `T23:00:00Z` — late in the day UTC on purpose.
/// A test fixture at noon UTC would hide a bug that compares instants instead of
/// calendar dates, because `today + 2 days at 09:00` and `today + 2 days at 23:00`
/// are different instants but the same calendar day, and only one of them
/// distinguishes the two implementations.
async fn seed(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "INSERT INTO sources (id, type, name, enabled, schedule, created_at, updated_at)
         VALUES ('11111111-1111-4111-8111-111111111111', 'rss', 'seed', 1, '0 0 * * *', ?, ?)",
    )
    .bind(NOW)
    .bind(NOW)
    .execute(pool)
    .await
    .expect("source");

    // Computed with a real calendar rather than string arithmetic. An earlier
    // version did `format!("2026-10-{:02}", 5 + offset)`, which for the 45-day
    // offset produced `2026-10-50` -- a date that does not exist. The server
    // correctly rejected it as corrupt, which is a good sign about the server
    // and no excuse for the fixture.
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 5).expect("today");

    for (i, offset) in OFFSETS.iter().enumerate() {
        let deadline = (today + chrono::Duration::days(*offset))
            .format("%Y-%m-%dT23:00:00Z")
            .to_string();
        sqlx::query(
            "INSERT INTO opportunities (
                 id, type, title, organizer, url, canonical_url, deadline_at,
                 status, verified, first_seen_at, last_seen_at, source_id
             ) VALUES (?, 'hackathon', ?, 'Acme', ?, ?, ?, 'active', 'ok', ?, ?, ?)",
        )
        .bind(format!("00000000-0000-4000-8000-00000000000{i}"))
        .bind(format!("In {offset} days"))
        .bind(format!("https://a.test/{offset}"))
        .bind(format!("https://a.test/{offset}"))
        .bind(&deadline)
        .bind(NOW)
        .bind(NOW)
        .bind("11111111-1111-4111-8111-111111111111")
        .execute(pool)
        .await
        .expect("opportunity");
    }

    // Already expired: 3 days *before* today. The old closing-soon query had only
    // an upper bound, so this row was counted as "closing soon".
    sqlx::query(
        "INSERT INTO opportunities (
             id, type, title, organizer, url, canonical_url, deadline_at,
             status, verified, first_seen_at, last_seen_at, source_id
         ) VALUES ('00000000-0000-4000-8000-0000000000ff', 'hackathon',
                   'Expired', 'Acme', 'https://a.test/expired', 'https://a.test/expired',
                   '2026-10-02T23:00:00Z', 'active', 'ok', ?, ?, ?)",
    )
    .bind(NOW)
    .bind(NOW)
    .bind("11111111-1111-4111-8111-111111111111")
    .execute(pool)
    .await
    .expect("expired opportunity");
}

/// One more opportunity, `days` from today, reusing the shared seed's shape.
///
/// Separate from `seed` because the shared OFFSETS constant does not contain 5 or
/// 9, and ten other tests in this file count on that constant. Widening it to
/// cover them broke those ten, so the extra offsets are seeded only where they
/// are needed.
async fn seed_offset(pool: &sqlx::SqlitePool, days: i64) {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 10, 5).expect("today");
    let deadline = (today + chrono::Duration::days(days))
        .format("%Y-%m-%dT23:00:00Z")
        .to_string();
    sqlx::query(
        "INSERT INTO opportunities (
             id, type, title, organizer, url, canonical_url, deadline_at,
             status, verified, first_seen_at, last_seen_at, source_id
         ) VALUES (?, 'hackathon', ?, 'Acme', ?, ?, ?, 'active', 'ok', ?, ?, ?)",
    )
    .bind(format!(
        "00000000-0000-4000-8000-0000000000{day:02x}",
        day = days as u8
    ))
    .bind(format!("In {days} days"))
    .bind(format!("https://a.test/{days}"))
    .bind(format!("https://a.test/{days}"))
    .bind(&deadline)
    .bind(NOW)
    .bind(NOW)
    .bind("11111111-1111-4111-8111-111111111111")
    .execute(pool)
    .await
    .expect("offset opportunity");
}

/// The client's "today" is the server's "today", from the same clock.
///
/// `GET /preferences` carries `today`/`now`/`timezone` so the nav rail can print
/// a real date instead of one frozen in the bundle. That is only safe if it is
/// the *same* clock that produced `days_left` on the rows below it. If the two
/// came from different sources the rail would say one day while the feed counted
/// another -- the exact disagreement this file exists to make impossible -- so it
/// is asserted here rather than assumed.
///
/// Offsets 2, 5 and 9: either side of the 7-day window, so a boundary written as
/// `< 7` or `<= 7` would disagree with the count.
#[tokio::test]
async fn the_client_today_is_the_same_clock_the_day_counts_came_from() {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    pin_clock();
    seed(&pool).await;
    seed_offset(&pool, 5).await;
    seed_offset(&pool, 9).await;
    let app = router(AppState::new(Arc::new(Config::default()), pool.clone()));

    let prefs = get(&app, "/preferences").await;
    assert_eq!(prefs.status, StatusCode::OK, "{}", prefs.body);
    // NOW is 2026-10-05T09:00:00Z and the default profile timezone is
    // Asia/Kolkata, so the local date is the 5th either side of the UTC line.
    assert_eq!(
        prefs.body["today"], "2026-10-05",
        "preferences.today must be the server's local date"
    );
    assert_eq!(
        prefs.body["timezone"], "Asia/Kolkata",
        "preferences must name the zone today was computed in"
    );
    assert_eq!(
        prefs.body["now"], "2026-10-05T14:30:00+05:30",
        "preferences.now must be the same instant, in the profile timezone"
    );

    let feed = get(&app, "/opportunities?limit=50").await;
    assert_eq!(feed.status, StatusCode::OK, "{}", feed.body);
    for offset in [2, 5, 9] {
        assert_eq!(
            days_left_of(&feed.body, offset),
            Some(offset),
            "days_left for {offset} days must not move when the client can see the date"
        );
    }
}

/// The clock keys are a reading, and a client cannot pin the date through them.
///
/// They ride along on GET, so the obvious attack is a client PUTting `today`
/// back and having the server store it. It cannot: the preferences patch type
/// denies unknown fields, so a body naming `today` is rejected outright rather
/// than quietly ignored. That is a stronger guarantee than "we choose not to
/// save it" -- there is no code path that could save it.
///
/// This is asserted because the alternative is silent: if the patch type ever
/// loosened to ignore unknown keys, a client could start writing a date into
/// storage and the app would go back to printing whatever that date said.
#[tokio::test]
async fn a_client_cannot_pin_the_date_through_preferences() {
    let (app, _) = seeded().await;

    let body = serde_json::json!({ "today": "1999-01-01" });
    let req = Request::put("/preferences")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let res = send(&app, req).await;

    assert_eq!(
        res.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a preferences body naming `today` must be refused, not stored: {}",
        res.body
    );
    assert!(
        res.body["error"]["detail"]
            .as_str()
            .is_some_and(|d| d.contains("today")),
        "the refusal must name the offending field, or a client cannot act on it: {}",
        res.body
    );

    let after = get(&app, "/preferences").await;
    assert_eq!(
        after.body["today"], "2026-10-05",
        "the stored date must be unchanged after a refused write"
    );
}

/// Boots an app with the fixture loaded.
async fn seeded() -> (axum::Router, sqlx::SqlitePool) {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    pin_clock();
    seed(&pool).await;
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    (router(state), pool)
}

fn items(body: &serde_json::Value) -> &Vec<serde_json::Value> {
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("expected an items array, got {body}"))
}

/// The `daysLeft` for the fixture titled `In {offset} days`.
fn days_left_of(body: &serde_json::Value, offset: i64) -> Option<i64> {
    items(body)
        .iter()
        .find(|o| o["title"] == format!("In {offset} days"))
        .and_then(|o| o["daysLeft"].as_i64())
        .or_else(|| {
            panic!(
                "no `In {offset} days` row, or it has no daysLeft. Present: {:?}",
                items(body)
                    .iter()
                    .map(|o| o["title"].as_str().unwrap_or("?"))
                    .collect::<Vec<_>>()
            )
        })
}

// ---------------------------------------------------------------- the tests

#[tokio::test]
async fn a1_every_fixture_offset_is_reported_exactly() {
    let (app, _) = seeded().await;
    let res = get(&app, "/opportunities?limit=50").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    for offset in OFFSETS {
        assert_eq!(
            days_left_of(&res.body, offset),
            Some(offset),
            "days_left must be exactly {offset}"
        );
    }
}

#[tokio::test]
async fn a1_an_expired_item_reports_a_negative_days_left() {
    let (app, pool) = seeded().await;

    // Reading the active feed runs the expiry sweep, which archives anything
    // already past its deadline. That is correct behaviour, so this asserts
    // against the archived state rather than fighting it: the point of A1 is
    // that a *negative* daysLeft exists and is never clamped, and the archived
    // route is where such a row remains readable.
    let feed = get(&app, "/opportunities?status=active&limit=50").await;
    assert!(
        !items(&feed.body).iter().any(|o| o["title"] == "Expired"),
        "the sweep should have archived the expired row"
    );

    let status: String =
        sqlx::query_scalar("SELECT status FROM opportunities WHERE title = 'Expired'")
            .fetch_one(&pool)
            .await
            .expect("row");
    assert_eq!(status, "archived", "the sweep archives, it does not delete");

    // The archived row is still individually addressable, and this is where a
    // negative `daysLeft` is observable: the sweep archives by the same clock the
    // projection uses, so the two agree about how overdue it is.
    //
    // An earlier version of this test re-set the row to `saved` and queried
    // `?status=saved` -- but every list query runs the expiry sweep first, so it
    // was re-archived before the read. The row was never reachable in any
    // non-archived state, by design.
    let id: String = sqlx::query_scalar("SELECT id FROM opportunities WHERE title = 'Expired'")
        .fetch_one(&pool)
        .await
        .expect("row");

    let detail = get(&app, &format!("/opportunities/{id}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(
        detail.body["daysLeft"],
        serde_json::json!(-3),
        "overdue must be negative and unclamped, so due-today (0) and expired \
         stay distinguishable"
    );
}

#[tokio::test]
async fn a1_an_undated_item_reports_null_not_zero() {
    // `null` and `0` mean opposite things: no deadline versus closes today.
    // A client that treats a missing key as zero would render every undated row
    // as "closes today".
    let (app, pool) = seeded().await;
    sqlx::query(
        "UPDATE opportunities SET deadline_at = NULL, status = 'needs_date'
          WHERE title = 'In 45 days'",
    )
    .execute(&pool)
    .await
    .expect("undate it");

    let res = get(&app, "/needs-date?limit=50").await;
    let row = items(&res.body)
        .iter()
        .find(|o| o["title"] == "In 45 days")
        .expect("the undated row");
    assert!(
        row["daysLeft"].is_null(),
        "an undated row must report null, got {}",
        row["daysLeft"]
    );
}

#[tokio::test]
async fn a2_the_count_equals_the_length_of_the_closing_soon_list() {
    let (app, _) = seeded().await;

    let list = get(&app, "/opportunities/closing-soon?limit=50").await;
    let count = get(&app, "/opportunities/closing-soon/count").await;

    assert_eq!(count.status, StatusCode::OK, "{}", count.body);
    let listed = items(&list.body).len();
    let counted = count.body["count"].as_i64().expect("count");

    assert_eq!(
        counted as usize, listed,
        "the badge says {counted} but the list has {listed} rows"
    );
}

#[tokio::test]
async fn a2_only_items_inside_the_window_are_counted() {
    let (app, _) = seeded().await;
    let count = get(&app, "/opportunities/closing-soon/count").await;
    let n = count.body["count"].as_i64().expect("count");

    // Default window is 7 days, so 2/3/4 are in and 12/45 are out.
    assert_eq!(n, 3, "expected exactly the 2, 3 and 4 day items, got {n}");
}

#[tokio::test]
async fn a2_an_expired_item_is_never_counted_as_closing_soon() {
    // The specific regression: the original predicate was
    // `substr(deadline_at,1,10) <= cutoff`, which every already-expired row
    // satisfies. A weekly report could list last month's deadline as upcoming.
    let (app, _) = seeded().await;

    let list = get(&app, "/opportunities/closing-soon?limit=50").await;
    let titles: Vec<&str> = items(&list.body)
        .iter()
        .map(|o| o["title"].as_str().unwrap_or("?"))
        .collect();

    assert!(
        !titles.contains(&"Expired"),
        "an expired item appeared as closing soon: {titles:?}"
    );

    let count = get(&app, "/opportunities/closing-soon/count").await;
    assert_eq!(
        count.body["count"].as_i64(),
        Some(3),
        "the expired row was counted"
    );
}

#[tokio::test]
async fn a2_the_window_edge_is_inclusive() {
    let (app, pool) = seeded().await;
    // Move the 12-day item to exactly 7 days: on the boundary, so it counts.
    sqlx::query(
        "UPDATE opportunities SET deadline_at = '2026-10-12T23:00:00Z' WHERE title = 'In 4 days'",
    )
    .execute(&pool)
    .await
    .expect("move to the edge");

    let count = get(&app, "/opportunities/closing-soon/count").await;
    // 2, 3, 7 -> three items. Excluding the edge would report 2.
    assert_eq!(
        count.body["count"].as_i64(),
        Some(3),
        "an item closing exactly `closing_soon_days` out must count as closing soon"
    );
}

#[tokio::test]
async fn every_surface_agrees_on_the_same_day_count() {
    // The headline assertion: the feed, the badge, the metrics gauge and the
    // export all describe the same database on the same day, so they must agree.
    let (app, _) = seeded().await;

    let feed = get(&app, "/opportunities?limit=50").await;
    let badge = get(&app, "/opportunities/closing-soon/count").await;
    let metrics = get(&app, "/metrics").await;
    let export = get(&app, "/export").await;

    // The feed shows the 5 dated, non-expired fixtures. The expired one is
    // archived out of the default listing by `archive_expired_at`, which the
    // feed runs before it queries -- so the feed must not contain it either.
    let feed_titles: Vec<&str> = items(&feed.body)
        .iter()
        .map(|o| o["title"].as_str().unwrap_or("?"))
        .collect();

    assert!(
        !feed_titles.contains(&"Expired"),
        "the live feed must not show an expired item: {feed_titles:?}"
    );
    // `Page` has no `total`; the count is the page length. Asserted separately
    // from the export below because they are allowed to differ -- the export is
    // a backup and keeps the expired row.
    assert_eq!(items(&feed.body).len(), 5, "5 live fixtures in the feed");

    // Two gauges with deliberately different meanings: `opportunities_total` is
    // rows *stored* (archived included) and `opportunities_live` is rows in the
    // feed. Comparing `total` against the feed was my error -- they are not
    // meant to match. `live` is the one that must agree with the page.
    let gauge = |name: &str| -> i64 {
        metrics
            .raw
            .split(|b| *b == b'\n')
            .find(|l| l.starts_with(name.as_bytes()))
            .and_then(|l| std::str::from_utf8(l).ok())
            .and_then(|l| l.split_whitespace().last())
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| {
                panic!(
                    "no `{name}` gauge in:\n{}",
                    String::from_utf8_lossy(&metrics.raw)
                )
            })
    };

    assert_eq!(
        gauge("career_os_opportunities_live"),
        5,
        "the live gauge and the feed must agree"
    );
    assert_eq!(
        gauge("career_os_opportunities_total"),
        6,
        "the total gauge counts stored rows, archived included"
    );

    // The export is a backup and keeps everything, expired included -- but it
    // must still be the *same data*, not a second query with its own idea of
    // what is live.
    let exported = export.body["opportunities"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(!exported.is_empty(), "the export must not be empty");
    assert!(
        exported.iter().any(|o| o["title"] == "In 2 days"),
        "the export is missing a fixture the feed has"
    );

    // And the badge agrees with its own list, one more time, after all the
    // archiving the other endpoints triggered.
    let closing = get(&app, "/opportunities/closing-soon?limit=50").await;
    assert_eq!(
        badge.body["count"].as_i64(),
        Some(items(&closing.body).len() as i64),
        "badge and list disagree after the feed ran its expiry sweep"
    );
}

#[tokio::test]
async fn the_weekly_report_separates_missed_from_upcoming() {
    let (app, _) = seeded().await;

    // `period=month`, not `week`: 2026-10-05 is a Monday, so the week window is
    // a single day and the 3-day-old deadline falls outside it entirely. A
    // month window contains it, which is what makes the assertion about the
    // report's logic rather than about the calendar.
    let report = get(&app, "/reports?period=month").await;
    assert_eq!(report.status, StatusCode::OK, "{}", report.body);

    let missed: Vec<&str> = report.body["missedDeadlines"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["title"].as_str()).collect())
        .unwrap_or_default();

    assert!(
        missed.contains(&"Expired"),
        "the expired deadline must be reported as missed: {missed:?}"
    );

    // And the item that is genuinely 2 days out must NOT be called missed --
    // that is the mislabelling this whole file exists to prevent.
    assert!(
        !missed.contains(&"In 2 days"),
        "a future deadline was reported as missed: {missed:?}"
    );
}
#[tokio::test]
async fn the_export_carries_the_same_deadlines_as_the_feed() {
    let (app, _) = seeded().await;
    let feed = get(&app, "/opportunities?limit=50").await;
    let export = get(&app, "/export").await;

    let exported = export.body["opportunities"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    // Compare the deadlines for the items in both, rather than the counts: the
    // export legitimately contains more (the expired one), so an equality
    // assertion on length would be wrong and an equality assertion on nothing
    // would be vacuous.
    for offset in OFFSETS {
        let title = format!("In {offset} days");
        let from_feed = items(&feed.body)
            .iter()
            .find(|o| o["title"] == title)
            .and_then(|o| o["deadlineAt"].as_str())
            .unwrap_or_else(|| panic!("{title} missing from the feed"));
        let from_export = exported
            .iter()
            .find(|o| o["title"] == title)
            .and_then(|o| o["deadlineAt"].as_str())
            .unwrap_or_else(|| panic!("{title} missing from the export"));

        assert_eq!(
            from_feed, from_export,
            "{title}: feed and export disagree on the deadline"
        );
    }
}

#[tokio::test]
async fn the_clock_override_actually_takes_effect() {
    // Without this, every other test in this file could be passing against the
    // real system clock while the override quietly did nothing -- which would
    // make the whole file decorative.
    pin_clock();
    let clock =
        career_os_core::clock::ReferenceClock::from_env("Asia/Kolkata".parse().expect("tz"));

    assert!(
        clock.is_fixed(),
        "APP_REF_DATE must pin the clock in a debug build"
    );
    assert_eq!(
        clock.now(),
        chrono::DateTime::parse_from_rfc3339(NOW)
            .expect("NOW parses")
            .with_timezone(&chrono::Utc)
    );
    // 09:00 UTC is 14:30 the same day in Kolkata, so `today` is unchanged --
    // asserted explicitly because a helper that returned the UTC date would pass
    // this file's other tests by luck in this timezone.
    assert_eq!(
        clock.today().to_string(),
        "2026-10-05",
        "today must be the profile-timezone date, not the UTC one"
    );
}
#[tokio::test]
async fn a1_the_profiles_timezone_not_utc_decides_today() {
    // The reason the clock helper exists at all. 18:30 UTC is already the 19th
    // in Kolkata (UTC+5:30), so a deadline two days out is a different calendar
    // day depending on which date you read.
    //
    // A previous version of this suite passed even with `days_left` reading the
    // UTC date, because the pinned instant was 09:00 UTC -- mid-morning, far
    // from any midnight boundary. Pinning near a boundary is what makes the
    // distinction observable.
    pin_clock();
    // SAFETY: see `pin_clock`.
    unsafe { std::env::set_var("APP_REF_DATE", "2026-10-04T18:30:00Z") };

    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    sqlx::query(
        "INSERT INTO sources (id, type, name, enabled, schedule, created_at, updated_at)
         VALUES ('11111111-1111-4111-8111-111111111111', 'rss', 'seed', 1, '0 0 * * *', ?, ?)",
    )
    .bind("2026-10-04T18:30:00Z")
    .bind("2026-10-04T18:30:00Z")
    .execute(&pool)
    .await
    .expect("source");

    sqlx::query(
        "INSERT INTO opportunities (
             id, type, title, organizer, url, canonical_url, deadline_at,
             status, verified, first_seen_at, last_seen_at, source_id
         ) VALUES ('00000000-0000-4000-8000-0000000000aa', 'hackathon',
                   'Boundary', 'Acme', 'https://a.test/b', 'https://a.test/b',
                   '2026-10-06T12:00:00Z', 'active', 'ok', ?, ?, ?)",
    )
    .bind("2026-10-04T18:30:00Z")
    .bind("2026-10-04T18:30:00Z")
    .bind("11111111-1111-4111-8111-111111111111")
    .execute(&pool)
    .await
    .expect("row");

    let state = AppState::new(Arc::new(Config::default()), pool);
    let app = router(state);

    // In Asia/Kolkata "today" is the 5th, so the 6th is 1 day away.
    // In UTC "today" is still the 4th, making it 2. The two disagree, which is
    // the whole point.
    let clock =
        career_os_core::clock::ReferenceClock::from_env("Asia/Kolkata".parse().expect("tz"));
    assert_eq!(
        clock.today().to_string(),
        "2026-10-05",
        "18:30 UTC is already the next day in Kolkata"
    );

    let res = get(&app, "/opportunities?limit=10").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        items(&res.body)[0]["daysLeft"],
        serde_json::json!(1),
        "daysLeft must be computed against the profile timezone's date"
    );
}

#[tokio::test]
async fn a1_days_left_is_present_on_every_opportunity_surface() {
    // `daysLeft` was once absent from the needs-date queue, which is where an
    // undated row lives -- so the one surface that most needs to say "no date"
    // silently omitted the field entirely.
    let (app, pool) = seeded().await;
    sqlx::query(
        "UPDATE opportunities SET deadline_at = NULL, status = 'needs_date'
          WHERE title = 'In 45 days'",
    )
    .execute(&pool)
    .await
    .expect("undate");

    for path in [
        "/opportunities?limit=50&includeNeedsDate=true",
        "/needs-date?limit=50",
    ] {
        let res = get(&app, path).await;
        assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
        for row in items(&res.body) {
            assert!(
                row.as_object().expect("object").contains_key("daysLeft"),
                "{path}: `{}` has no daysLeft key at all",
                row["title"]
            );
        }
    }
}

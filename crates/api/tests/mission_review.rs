//! Today's Mission when the feed has no dated role to offer.
//!
//! An undated internship never closes, so the deadline planner used to ignore
//! it — and the page could honestly say "nothing needs doing" while the review
//! queue held every role the reader had. These tests pin the fallback with the
//! clock mocked, because "closes in two days" is the one fixture that fails at
//! midnight if the clock is real.
//!
//! Every scenario seeds a COMPLETE profile. Profile gaps are real candidates and
//! would otherwise be the only thing in the mission, which would make "nothing
//! eligible" untestable and hide whether the opportunity rule fired.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

/// 2026-10-05T09:00:00Z — 14:30 on the 5th in Asia/Kolkata, the default zone.
const NOW: &str = "2026-10-05T09:00:00Z";
const SOURCE: &str = "11111111-1111-4111-8111-111111111111";

fn pin_clock() {
    // SAFETY: every test in this binary sets the same value to the same
    // instant, so there is no window in which two tests disagree about "now".
    unsafe { std::env::set_var("APP_REF_DATE", NOW) };
}

async fn seed_source(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "INSERT INTO sources (id, type, name, enabled, schedule, created_at, updated_at)
         VALUES (?, 'rss', 'seed', 1, '0 0 * * *', ?, ?)",
    )
    .bind(SOURCE)
    .bind(NOW)
    .bind(NOW)
    .execute(pool)
    .await
    .expect("source");
}

async fn seed_profile(pool: &sqlx::SqlitePool) {
    sqlx::query(
        "INSERT INTO profile (
             id, name, college, goals, target_roles, target_locations, remote_ok,
             timezone, graduation_year, created_at, updated_at
         ) VALUES (1, 'Asha', 'IIT Delhi', 'Backend roles', '[]', '[]', 1,
                   'Asia/Kolkata', 2027, ?, ?)",
    )
    .bind(NOW)
    .bind(NOW)
    .execute(pool)
    .await
    .expect("profile");
}

/// One opportunity. `deadline` is an ISO instant, or `None` for an undated row.
async fn seed_opp(
    pool: &sqlx::SqlitePool,
    id: &str,
    kind: &str,
    title: &str,
    location: &str,
    country: Option<&str>,
    deadline: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO opportunities (
             id, type, title, organizer, url, canonical_url, deadline_at,
             location, country, remote, status, verified, first_seen_at,
             last_seen_at, posted_at, source_id
         ) VALUES (?, ?, ?, 'Acme', ?, ?, ?, ?, ?, 0, 'active', 'ok', ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(kind)
    .bind(title)
    .bind(format!("https://a.test/{id}"))
    .bind(format!("https://a.test/{id}"))
    .bind(deadline)
    .bind(location)
    .bind(country)
    .bind(NOW)
    .bind(NOW)
    .bind(NOW)
    .bind(SOURCE)
    .execute(pool)
    .await
    .expect("opportunity");
}

struct Res {
    status: StatusCode,
    body: serde_json::Value,
}

async fn get(app: &axum::Router, path: &str) -> Res {
    let mut req = Request::get(path).body(Body::empty()).expect("request");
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
    Res {
        status,
        body: serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null),
    }
}

async fn post(app: &axum::Router, path: &str, body: serde_json::Value) -> Res {
    let mut req = Request::post(path)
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
        .to_bytes()
        .to_vec();
    Res {
        status,
        body: serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null),
    }
}

async fn boot() -> (axum::Router, sqlx::SqlitePool) {
    let pool = career_os_db::pool::open_in_memory().await.expect("db");
    pin_clock();
    seed_source(&pool).await;
    seed_profile(&pool).await;
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    (router(state), pool)
}

fn tasks(body: &serde_json::Value) -> &Vec<serde_json::Value> {
    body["tasks"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a tasks array: {body}"))
}

fn kinds(body: &serde_json::Value) -> Vec<&str> {
    tasks(body)
        .iter()
        .map(|t| t["kind"].as_str().unwrap_or("?"))
        .collect()
}

/// An undated, India-located internship is the ONLY thing available. The
/// mission must not be empty: it proposes the review, with the real count.
#[tokio::test]
async fn undated_internships_alone_produce_one_review_task() {
    let (app, pool) = boot().await;
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000001",
        "internship",
        "Backend Intern",
        "Bengaluru, India",
        Some("IN"),
        None,
    )
    .await;

    let res = get(&app, "/mission").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(kinds(&res.body), vec!["review-new"]);
    assert_eq!(
        tasks(&res.body)[0]["title"],
        "Review 1 new internship open to you",
        "the count and the singular are the whole message"
    );
    assert_eq!(
        tasks(&res.body)[0]["target"]["type"],
        "opportunities",
        "the task must link to the filtered feed"
    );
    assert_eq!(
        tasks(&res.body)[0]["target"]["id"],
        "review=undated&type=internship"
    );
    assert_eq!(tasks(&res.body)[0]["estimateMinutes"], 10);
    assert_eq!(res.body["nothingToDo"], false);
}

/// A dated, applicable internship suppresses the review task — the reader has
/// something with a clock on it to do instead. Events are still eligible, but
/// only one of them.
#[tokio::test]
async fn a_dated_internship_suppresses_the_review_and_caps_events() {
    let (app, pool) = boot().await;
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000011",
        "internship",
        "ML Intern",
        "Remote",
        Some("IN"),
        Some("2026-10-07T23:00:00Z"),
    )
    .await;
    for i in 0..3 {
        seed_opp(
            &pool,
            &format!("00000000-0000-4000-8000-00000000002{i}"),
            "hackathon",
            &format!("Hack {i}"),
            "Delhi, India",
            Some("IN"),
            Some("2026-10-07T23:00:00Z"),
        )
        .await;
    }
    // An undated internship is present too; it must not add a review task while
    // a dated one is actionable.
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000031",
        "internship",
        "Undated Intern",
        "Remote",
        Some("IN"),
        None,
    )
    .await;

    let res = get(&app, "/mission?minutes=120").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(
        !kinds(&res.body).contains(&"review-new"),
        "the dated internship should suppress the review: {:?}",
        kinds(&res.body)
    );
    let events = tasks(&res.body)
        .iter()
        .filter(|t| t["kind"] == "opportunity-deadline")
        .count();
    assert_eq!(
        events,
        2,
        "one dated internship plus AT MOST one event: {:?}",
        kinds(&res.body)
    );
}

/// Events exist but nothing is actionable. The review task is proposed AND the
/// mission still shows exactly one event, not three.
#[tokio::test]
async fn events_alone_add_the_review_and_at_most_one_event() {
    let (app, pool) = boot().await;
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000041",
        "internship",
        "Undated Intern",
        "India",
        Some("IN"),
        None,
    )
    .await;
    for i in 0..3 {
        seed_opp(
            &pool,
            &format!("00000000-0000-4000-8000-00000000005{i}"),
            "hackathon",
            &format!("Hack {i}"),
            "Delhi, India",
            Some("IN"),
            Some("2026-10-06T23:00:00Z"),
        )
        .await;
    }

    let res = get(&app, "/mission?minutes=120").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let k = kinds(&res.body);
    assert!(k.contains(&"review-new"), "review missing: {k:?}");
    assert_eq!(
        k.iter().filter(|k| **k == "opportunity-deadline").count(),
        1,
        "events must be capped at one: {k:?}"
    );
    assert_eq!(res.body["deferred"].as_u64(), Some(2));
}

/// Nothing at all: no roles, no events, no skills, no follow-ups, complete
/// profile. The mission says so rather than inventing a task.
#[tokio::test]
async fn nothing_eligible_is_reported_honestly() {
    let (app, _pool) = boot().await;
    let res = get(&app, "/mission").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["nothingToDo"], true, "{}", res.body);
    assert_eq!(tasks(&res.body).len(), 0, "{}", res.body);
    assert_eq!(res.body["plannedMinutes"], 0);
}

/// Ticking a task persists, is target-specific, and darkens today's activity
/// square. This is the defect the overview showed: the event was written but
/// the heatmap never moved.
#[tokio::test]
async fn completing_a_task_persists_and_counts_one_activity_unit() {
    let (app, pool) = boot().await;
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000061",
        "internship",
        "Backend Intern",
        "Remote",
        Some("IN"),
        Some("2026-10-07T23:00:00Z"),
    )
    .await;
    seed_opp(
        &pool,
        "00000000-0000-4000-8000-000000000062",
        "internship",
        "ML Intern",
        "Remote",
        Some("IN"),
        Some("2026-10-08T23:00:00Z"),
    )
    .await;

    let before = get(&app, "/mission?minutes=120").await;
    assert_eq!(before.status, StatusCode::OK, "{}", before.body);
    let task = tasks(&before.body)
        .iter()
        .find(|t| t["kind"] == "opportunity-deadline")
        .expect("a dated task");
    assert_eq!(task["done"], false);
    assert!(task["key"]
        .as_str()
        .unwrap_or("")
        .starts_with("opportunity:"));
    let kind = task["kind"].as_str().expect("kind");
    let target = task["target"].clone();

    let res = post(
        &app,
        &format!("/mission/tasks/{kind}/done"),
        serde_json::json!({ "target": target }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["recorded"], true);
    let ref_id = res.body["refId"].as_str().expect("ref").to_string();
    assert!(
        ref_id.contains("opportunity:"),
        "ref must name the target: {ref_id}"
    );

    // Clicking the same target again is one completion.
    let again = post(
        &app,
        &format!("/mission/tasks/{kind}/done"),
        serde_json::json!({ "target": task["target"] }),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["recorded"], false);

    let after = get(&app, "/mission?minutes=120").await;
    let done_count = tasks(&after.body)
        .iter()
        .filter(|t| t["done"] == true)
        .count();
    assert_eq!(done_count, 1, "only the completed target is ticked");

    let heatmap = get(&app, "/progress/heatmap?range=7d").await;
    assert_eq!(heatmap.status, StatusCode::OK, "{}", heatmap.body);
    let day = heatmap.body["days"]
        .as_array()
        .expect("days")
        .iter()
        .find(|d| d["date"] == "2026-10-05")
        .expect("today");
    assert_eq!(day["total"], 1, "one completed task, one unit: {day}");
}

#[tokio::test]
async fn a_target_from_another_family_is_rejected() {
    let (app, _pool) = boot().await;
    let res = post(
        &app,
        "/mission/tasks/skill-next/done",
        serde_json::json!({
            "target": { "type": "opportunity", "id": "00000000-0000-4000-8000-000000000001" }
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
}

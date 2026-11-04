//! Hackathon records over HTTP.
//!
//! The properties that matter:
//! - A fresh install is empty; no sample hackathon is seeded.
//! - The page can save a planned, active or finished event, and the stored
//!   dates/links are the ones supplied.
//! - Bad dates, bad statuses and unsafe links are refused with the field named.
//! - Adding a record to the resume is explicit, repeatable without duplicates,
//!   and updates the same profile entry when the source changes.
//! - Deleting a record does not silently delete a resume entry the reader may
//!   have edited by hand.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn fresh() -> axum::Router {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    router(AppState::new(Arc::new(Config::default()), pool))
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

async fn call(
    r: &axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let b = match body {
        Some(v) => Body::from(serde_json::to_vec(&v).unwrap()),
        None => Body::empty(),
    };
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(b)
            .unwrap(),
    );
    let res = r.clone().oneshot(req).await.expect("router responds");
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

fn record(name: &str) -> Value {
    json!({
        "name": name,
        "status": "completed",
        "mode": "virtual",
        "location": "Remote",
        "startDate": "2026-03-01",
        "endDate": "2026-03-02",
        "role": "Backend engineer",
        "projectName": "Signal",
        "repoUrl": "https://github.com/example/signal",
        "demoUrl": "https://signal.example.com",
        "techStack": "Rust, SQLite, Next.js",
        "team": "Four people",
        "outcome": "Finalist",
        "summary": "Built a trust layer for student opportunities.",
        "highlights": "Shipped a working API in 36 hours."
    })
}

#[tokio::test]
async fn a_fresh_install_has_no_hackathons() {
    let r = fresh().await;
    let (status, body) = call(&r, "GET", "/hackathons", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"], json!([]));
    assert_eq!(body["counts"]["total"], 0);
}

#[tokio::test]
async fn a_record_round_trips_with_derived_labels() {
    let r = fresh().await;
    let (status, body) = call(&r, "POST", "/hackathons", Some(record("Campus Hacks"))).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["name"], "Campus Hacks");
    assert_eq!(body["statusLabel"], "Completed");
    assert_eq!(body["modeLabel"], "Virtual / remote");
    assert_eq!(body["dateLabel"], "2026-03-01 → 2026-03-02");
    assert_eq!(body["resumeAdded"], false);
    let id = body["id"].as_str().unwrap().to_string();

    let (status, body) = call(&r, "GET", &format!("/hackathons/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["repoUrl"], "https://github.com/example/signal");
}

#[tokio::test]
async fn edit_replaces_fields_without_touching_the_id() {
    let r = fresh().await;
    let (_, created) = call(&r, "POST", "/hackathons", Some(record("Campus Hacks"))).await;
    let id = created["id"].as_str().unwrap().to_string();
    let mut next = record("Campus Hacks 2027");
    next["status"] = json!("participating");
    next["mode"] = json!("in-person");
    next["endDate"] = json!(null);
    let (status, body) = call(&r, "PUT", &format!("/hackathons/{id}"), Some(next)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], id);
    assert_eq!(body["name"], "Campus Hacks 2027");
    assert_eq!(body["statusLabel"], "Participating");
    assert_eq!(body["dateLabel"], "2026-03-01 → ongoing");
}

#[tokio::test]
async fn bad_dates_and_links_are_refused_with_the_field_named() {
    let r = fresh().await;
    let mut backwards = record("Backwards");
    backwards["startDate"] = json!("2026-03-03");
    backwards["endDate"] = json!("2026-03-02");
    let (status, body) = call(&r, "POST", "/hackathons", Some(backwards)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "dateRange");

    let mut unsafe_link = record("Unsafe");
    unsafe_link["repoUrl"] = json!("javascript:alert(1)");
    let (status, body) = call(&r, "POST", "/hackathons", Some(unsafe_link)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "repoUrl");

    let mut wrong_status = record("Wrong");
    wrong_status["status"] = json!("finished-ish");
    let (status, body) = call(&r, "POST", "/hackathons", Some(wrong_status)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "status");
}

#[tokio::test]
async fn adding_to_the_resume_is_explicit_and_does_not_duplicate() {
    let r = fresh().await;
    let (_, created) = call(&r, "POST", "/hackathons", Some(record("Campus Hacks"))).await;
    let id = created["id"].as_str().unwrap().to_string();

    let (status, body) = call(&r, "POST", &format!("/hackathons/{id}/resume"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let entry_id = body["resumeEntryId"].as_str().unwrap().to_string();
    assert_eq!(body["entry"]["title"], "Campus Hacks — Signal");

    let (_, profile) = call(&r, "GET", "/resume/profile", None).await;
    let entries = profile["profile"]["sections"]["hackathons"]
        .as_array()
        .expect("hackathons array");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], entry_id);
    assert_eq!(entries[0]["include"], true);

    // A second click updates the same entry rather than appending another.
    let (status, _) = call(&r, "POST", &format!("/hackathons/{id}/resume"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, profile) = call(&r, "GET", "/resume/profile", None).await;
    assert_eq!(
        profile["profile"]["sections"]["hackathons"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn the_resume_copy_updates_when_the_source_changes() {
    let r = fresh().await;
    let (_, created) = call(&r, "POST", "/hackathons", Some(record("Campus Hacks"))).await;
    let id = created["id"].as_str().unwrap().to_string();
    call(&r, "POST", &format!("/hackathons/{id}/resume"), None).await;

    let mut next = record("Campus Hacks");
    next["outcome"] = json!("Winner");
    call(&r, "PUT", &format!("/hackathons/{id}"), Some(next)).await;
    call(&r, "POST", &format!("/hackathons/{id}/resume"), None).await;

    let (_, profile) = call(&r, "GET", "/resume/profile", None).await;
    let entries = profile["profile"]["sections"]["hackathons"]
        .as_array()
        .unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["subtitle"], "Winner · Remote");
}

#[tokio::test]
async fn deleting_a_record_leaves_the_explicit_resume_copy_alone() {
    let r = fresh().await;
    let (_, created) = call(&r, "POST", "/hackathons", Some(record("Campus Hacks"))).await;
    let id = created["id"].as_str().unwrap().to_string();
    call(&r, "POST", &format!("/hackathons/{id}/resume"), None).await;

    let (status, _) = call(&r, "DELETE", &format!("/hackathons/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&r, "GET", &format!("/hackathons/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, profile) = call(&r, "GET", "/resume/profile", None).await;
    assert_eq!(
        profile["profile"]["sections"]["hackathons"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "a resume copy is a snapshot, not a foreign key"
    );
}

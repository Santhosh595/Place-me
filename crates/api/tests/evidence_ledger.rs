//! The Evidence Ledger must project the same rows the other pages own.
//!
//! The useful assertion is not "the endpoint returns 200". It is that proof
//! changes the claim it supports, and that a done skill with no proof is reported
//! as unsupported rather than dropped.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use place_me_api::{router, AppState};
use place_me_core::config::Config;

async fn migrated_pool() -> sqlx::SqlitePool {
    let pool = place_me_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    sqlx::migrate!("../db/migrations")
        .run(&pool)
        .await
        .expect("migrations apply");
    pool
}

fn app(pool: sqlx::SqlitePool) -> axum::Router {
    router(AppState::new(Arc::new(Config::default()), pool))
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, String) {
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
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (status, String::from_utf8_lossy(&body).to_string())
}

async fn post(app: &axum::Router, path: &str, body: serde_json::Value) -> serde_json::Value {
    let (status, body) = call(app, "POST", path, body).await;
    assert!(status.is_success(), "POST {path} -> {status}: {body}");
    serde_json::from_str(&body).unwrap_or_else(|e| panic!("POST {path} is not JSON: {e}\n{body}"))
}

async fn ledger(app: &axum::Router) -> serde_json::Value {
    let req = Request::builder()
        .uri("/evidence/ledger")
        .body(Body::empty())
        .expect("request");
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    let response = app.clone().oneshot(req).await.expect("router response");
    assert_eq!(response.status(), StatusCode::OK);
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    serde_json::from_slice(&body).expect("ledger is JSON")
}

#[tokio::test]
async fn proof_demonstrates_a_claim_and_bare_done_is_unsupported() {
    let app = app(migrated_pool().await);

    post(
        &app,
        "/skills",
        serde_json::json!({ "name": "Rust", "status": "done" }),
    )
    .await;
    post(
        &app,
        "/skills",
        serde_json::json!({ "name": "Go", "status": "done" }),
    )
    .await;
    post(
        &app,
        "/growth/items",
        serde_json::json!({
            "kind": "skill_evidence",
            "title": "Rust",
            "status": "done",
            "url": "https://github.com/example/ledger",
            "data": { "proof": "Built a parser used by two services." }
        }),
    )
    .await;
    post(
        &app,
        "/resources",
        serde_json::json!({
            "url": "https://example.com/rust-book",
            "title": "The Rust Book",
            "skillTags": ["Rust"]
        }),
    )
    .await;

    let body = ledger(&app).await;
    assert_eq!(body["totals"]["skillsTracked"], 2, "{body}");
    assert_eq!(body["totals"]["demonstrated"], 1, "{body}");
    assert_eq!(body["totals"]["unsupported"], 1, "{body}");
    assert_eq!(body["totals"]["evidence"], 2, "{body}");

    let rust = body["skills"]
        .as_array()
        .expect("skills")
        .iter()
        .find(|row| row["skill"] == "Rust")
        .expect("Rust row");
    assert_eq!(rust["state"], "demonstrated", "{rust}");
    assert_eq!(rust["evidenceCount"], 2, "{rust}");
    assert_eq!(rust["strength"], "strong", "{rust}");

    let go = body["skills"]
        .as_array()
        .expect("skills")
        .iter()
        .find(|row| row["skill"] == "Go")
        .expect("Go row");
    assert_eq!(go["state"], "unsupported", "{go}");
    assert_eq!(go["strength"], "none", "{go}");
}

#[tokio::test]
async fn an_untracked_skill_is_surfaced_but_not_counted_as_demonstrated() {
    let app = app(migrated_pool().await);
    post(
        &app,
        "/growth/items",
        serde_json::json!({
            "kind": "brag",
            "title": "Won a hackathon",
            "status": "done",
            "data": { "skills": "Go, Kubernetes", "impact": "First place" }
        }),
    )
    .await;

    let body = ledger(&app).await;
    assert_eq!(
        body["totals"]["skillsTracked"], 0,
        "no skills tracked: {body}"
    );
    assert_eq!(body["totals"]["demonstrated"], 0, "{body}");
    assert_eq!(body["totals"]["untrackedSkills"], 2, "{body}");
    assert_eq!(
        body["items"][0]["skills"].as_array().expect("skills").len(),
        2
    );
}

//! User actions must reach the heatmap, not just completed mission tasks.
//!
//! The bug: `activity` was written only by the mission-done route and by source
//! collectors. Creating an application, moving its status, finishing a roadmap
//! milestone, completing a skill or analysing a message left the calendar empty,
//! so Insights reported "no activity" for a day the reader had clearly worked.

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
    body: Option<serde_json::Value>,
) -> (StatusCode, String) {
    let mut builder = Request::builder().method(method).uri(path);
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let mut req = builder
        .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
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

async fn json(
    app: &axum::Router,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    let (status, body) = call(app, method, path, body).await;
    assert!(status.is_success(), "{method} {path} -> {status}: {body}");
    serde_json::from_str(&body)
        .unwrap_or_else(|e| panic!("{method} {path} is not JSON: {e}\n{body}"))
}

async fn manual_total(app: &axum::Router) -> i64 {
    let heat = json(app, "GET", "/progress/heatmap?range=30d", None).await;
    heat["days"]
        .as_array()
        .expect("days")
        .iter()
        .flat_map(|day| day["perSource"].as_array().expect("perSource"))
        .filter(|row| row[0] == "manual")
        .map(|row| row[1].as_i64().unwrap_or(0))
        .sum()
}

#[tokio::test]
async fn creating_and_moving_an_application_records_activity() {
    let pool = migrated_pool().await;
    let app = app(pool);

    let created = json(
        &app,
        "POST",
        "/applications",
        Some(serde_json::json!({
            "company": "Acme",
            "role": "Backend intern",
            "status": "wishlist"
        })),
    )
    .await;
    assert_eq!(
        manual_total(&app).await,
        1,
        "creating an application must count"
    );

    let id = created["id"].as_str().expect("id");
    json(
        &app,
        "PATCH",
        &format!("/applications/{id}"),
        Some(serde_json::json!({ "status": "applied" })),
    )
    .await;
    assert_eq!(manual_total(&app).await, 2, "moving to applied must count");

    // Re-saving the same status is not a second action.
    json(
        &app,
        "PATCH",
        &format!("/applications/{id}"),
        Some(serde_json::json!({ "status": "applied" })),
    )
    .await;
    assert_eq!(
        manual_total(&app).await,
        2,
        "an unchanged status must not double-count"
    );

    let summary = json(&app, "GET", "/progress/summary", None).await;
    assert_eq!(summary["streak"]["activeToday"], true, "{summary}");
    assert_eq!(summary["streak"]["source"], "all", "{summary}");
}

#[tokio::test]
async fn a_trust_analysis_records_activity() {
    let pool = migrated_pool().await;
    let app = app(pool);

    let result = json(
        &app,
        "POST",
        "/trust/analyze",
        Some(serde_json::json!({
            "message": "Pay the registration fee of Rs 2500 to confirm your seat."
        })),
    )
    .await;
    assert_eq!(result["rulePack"]["rules"], 9, "{result}");
    assert!(result["reasons"][0]["evidence"].is_array(), "{result}");
    assert_eq!(manual_total(&app).await, 1);
}

#[tokio::test]
async fn finishing_a_roadmap_milestone_records_activity() {
    let pool = migrated_pool().await;
    let app = app(pool);

    let created = json(
        &app,
        "POST",
        "/roadmap",
        Some(serde_json::json!({
            "title": "Ship a portfolio project",
            "description": "One deployed project with a README.",
            "tag": "portfolio",
            "definitionOfDone": "URL is live and linked from the profile."
        })),
    )
    .await;
    let id = created["milestone"]["id"].as_str().expect("id");

    json(
        &app,
        "PATCH",
        &format!("/roadmap/{id}"),
        Some(serde_json::json!({ "status": "done" })),
    )
    .await;
    assert_eq!(manual_total(&app).await, 1);

    // Marking it done again is not another completion.
    json(
        &app,
        "PATCH",
        &format!("/roadmap/{id}"),
        Some(serde_json::json!({ "status": "done" })),
    )
    .await;
    assert_eq!(manual_total(&app).await, 1);
}

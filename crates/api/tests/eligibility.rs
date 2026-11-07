//! The eligibility endpoint must quote the posting and its own comparison.
//!
//! The regression worth guarding is the absence of a fact: an empty profile must
//! not turn a 2027-only batch into "eligible".

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use place_me_api::{router, AppState};
use place_me_core::config::Config;

async fn app() -> axum::Router {
    let pool = place_me_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    sqlx::migrate!("../db/migrations")
        .run(&pool)
        .await
        .expect("migrations apply");
    router(AppState::new(Arc::new(Config::default()), pool))
}

async fn call(
    app: &axum::Router,
    method: &str,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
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
    let json = serde_json::from_slice(&body).unwrap_or_else(|_| serde_json::json!({}));
    (status, json)
}

#[tokio::test]
async fn a_matching_graduation_year_is_eligible_with_a_quoted_rule() {
    let app = app().await;
    let (status, body) = call(
        &app,
        "POST",
        "/eligibility/check",
        serde_json::json!({
            "text": "Open to the 2027 graduating batch. B.Tech in CSE. 6 months.",
            "facts": { "graduationYear": 2027, "degree": "B.Tech", "branch": "CSE", "availableMonths": 6 }
        }),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");
    assert_eq!(body["verdict"], "eligible", "{body}");
    assert_eq!(body["notEligible"], 0, "{body}");
    let graduation = body["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "graduation_year")
        .unwrap();
    assert_eq!(graduation["requirement"], "Graduating in 2027");
    assert_eq!(graduation["profile"], "Graduating in 2027");
}

#[tokio::test]
async fn a_missing_fact_is_needs_review_not_eligible() {
    let app = app().await;
    let (status, body) = call(
        &app,
        "POST",
        "/eligibility/check",
        serde_json::json!({ "text": "Open to the 2027 graduating batch." }),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");
    assert_eq!(body["verdict"], "needs-review", "{body}");
    assert_eq!(body["unknown"], 1, "{body}");
}

#[tokio::test]
async fn the_profile_supplies_the_graduation_year_when_the_request_omits_it() {
    let app = app().await;
    let (status, body) = call(
        &app,
        "PATCH",
        "/profile",
        serde_json::json!({ "graduationYear": 2025 }),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");

    let (status, body) = call(
        &app,
        "POST",
        "/eligibility/check",
        serde_json::json!({ "text": "Open to the 2027 graduating batch." }),
    )
    .await;
    assert!(status.is_success(), "{status}: {body}");
    assert_eq!(body["verdict"], "not-eligible", "{body}");
    let row = body["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "graduation_year")
        .unwrap();
    assert_eq!(row["profile"], "Graduating in 2025");
}

#[tokio::test]
async fn empty_text_is_a_validation_error() {
    let app = app().await;
    let (status, body) = call(
        &app,
        "POST",
        "/eligibility/check",
        serde_json::json!({ "text": "   " }),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "text", "{body}");
}

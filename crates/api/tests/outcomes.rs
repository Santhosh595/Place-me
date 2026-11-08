//! The outcome funnel must be the same rows the pipeline holds.
//!
//! The assertion that matters is the denominator: an offer counted over zero
//! applications must not become a 100% offer rate.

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
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    let request = match body {
        Some(value) => builder.body(Body::from(value.to_string())),
        None => {
            builder = builder.header("content-length", "0");
            builder.body(Body::empty())
        }
    }
    .expect("request");
    let mut request = request;
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    let response = app.clone().oneshot(request).await.expect("router response");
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

async fn add(app: &axum::Router, company: &str, source: &str, status: &str) -> String {
    let (status_code, body) = call(
        app,
        "POST",
        "/applications",
        Some(serde_json::json!({
            "company": company,
            "role": "Intern",
            "status": status,
            "source": source,
            "appliedAt": if status == "wishlist" { serde_json::Value::Null } else { serde_json::json!("2026-10-01T00:00:00Z") }
        })),
    )
    .await;
    assert!(status_code.is_success(), "{status_code}: {body}");
    body["id"].as_str().expect("id").to_string()
}

#[tokio::test]
async fn the_funnel_matches_the_pipeline_rows() {
    let app = app().await;
    add(&app, "Acme", "LinkedIn", "wishlist").await;
    add(&app, "Beta", "LinkedIn", "applied").await;
    add(&app, "Gamma", "Referral", "interview").await;
    add(&app, "Delta", "Referral", "offer").await;
    add(&app, "Epsilon", "Referral", "rejected").await;

    let (status, body) = call(&app, "GET", "/analytics/outcomes", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["totals"]["tracked"], 5, "{body}");
    assert_eq!(body["totals"]["applied"], 4, "{body}");
    assert_eq!(body["totals"]["responded"], 3, "{body}");
    assert_eq!(body["totals"]["offered"], 1, "{body}");
    assert_eq!(body["totals"]["offerRate"], 25.0, "{body}");

    let linkedin = body["bySource"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["label"] == "LinkedIn")
        .unwrap();
    assert_eq!(linkedin["tracked"], 2, "{linkedin}");
    assert_eq!(linkedin["applied"], 1, "{linkedin}");
}

#[tokio::test]
async fn an_empty_pipeline_is_zero_not_a_percentage() {
    let app = app().await;
    let (status, body) = call(&app, "GET", "/analytics/outcomes", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["totals"]["tracked"], 0, "{body}");
    assert_eq!(body["totals"]["responseRate"], 0.0, "{body}");
    assert_eq!(body["totals"]["offerRate"], 0.0, "{body}");
    assert_eq!(body["bySource"].as_array().unwrap().len(), 0, "{body}");
}

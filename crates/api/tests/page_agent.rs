//! The page-scoped assistant's HTTP contract: static page list, validation, and
//! the same consent gate as every other model call.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn app() -> axum::Router {
    router(AppState::new(
        Arc::new(Config::default()),
        career_os_db::pool::open_in_memory()
            .await
            .expect("in-memory db"),
    ))
}

fn from_loopback<B>(mut req: Request<B>) -> Request<B> {
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

async fn send(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.clone().oneshot(from_loopback(req)).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get(app: &axum::Router, path: &str) -> (StatusCode, Value) {
    send(app, Request::get(path).body(Body::empty()).unwrap()).await
}

async fn post(app: &axum::Router, path: &str, body: Value) -> (StatusCode, Value) {
    send(
        app,
        Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

async fn put(app: &axum::Router, path: &str, body: Value) -> (StatusCode, Value) {
    send(
        app,
        Request::put(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn every_page_is_listed_without_any_reader_data() {
    let app = app().await;
    let (status, body) = get(&app, "/agent/pages").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let pages = body["pages"].as_array().expect("pages");
    assert!(pages.len() >= 20);
    assert!(pages
        .iter()
        .any(|page| page["key"] == "applications" && page["title"] == "Applications"));
    assert!(pages
        .iter()
        .all(|page| page.get("email").is_none() && page.get("name").is_none()));
}

#[tokio::test]
async fn an_unknown_page_or_empty_question_is_refused() {
    let app = app().await;
    let (status, body) = post(
        &app,
        "/agent/page",
        json!({"page": "not-a-page", "message": "hello"}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "page");

    let (status, body) = post(
        &app,
        "/agent/page",
        json!({"page": "applications", "message": "   "}),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "message");
}

#[tokio::test]
async fn a_hosted_page_agent_needs_consent_before_anything_is_sent() {
    let app = app().await;
    let (status, created) = post(
        &app,
        "/agent/providers",
        json!({"preset": "groq", "label": "Groq", "apiKey": "sk-test-consent"}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap().to_string();
    put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;

    let (status, body) = post(
        &app,
        "/agent/page",
        json!({
            "page": "applications",
            "message": "What next?",
            "context": "Two applications are waiting."
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "agent_consent_required");
}

//! Career-growth workspace over HTTP.
//!
//! The properties that matter:
//! - a record round-trips through the real routes with its detail and tags;
//! - an invalid date is refused before SQL sees it;
//! - the overview is computed from the rows and the real application pipeline;
//! - the share card contains only the public-profile record's own fields.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

fn temp_dir() -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("career-os-growth-test-{stamp}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

async fn fresh() -> axum::Router {
    let config = Config {
        data_dir: Some(temp_dir()),
        ..Config::default()
    };
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    router(AppState::new(Arc::new(config), pool))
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
    router: &axum::Router,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let payload = body
        .map(|v| Body::from(serde_json::to_vec(&v).unwrap()))
        .unwrap_or_else(Body::empty);
    let req = from_loopback(
        Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(payload)
            .expect("request"),
    );
    let res = router.clone().oneshot(req).await.expect("router");
    let status = res.status();
    let raw = axum::body::to_bytes(res.into_body(), 2 * 1024 * 1024)
        .await
        .expect("body");
    (status, serde_json::from_slice(&raw).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_record_round_trips_and_validates_its_date() {
    let router = fresh().await;
    let (status, created) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({
            "kind": "commitment",
            "title": "Ship the case study",
            "dueDate": "2026-11-01",
            "tags": ["Career", " Career "],
            "data": { "owner": "self" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["status"], "open");
    assert_eq!(created["tags"], json!(["Career"]));
    let id = created["id"].as_str().unwrap().to_string();

    let (status, listed) = call(&router, "GET", "/growth/items?kind=commitment", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 1);

    let (status, updated) = call(
        &router,
        "PUT",
        &format!("/growth/items/{id}"),
        Some(json!({
            "kind": "commitment",
            "title": "Ship the case study",
            "status": "done",
            "data": { "owner": "self" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["status"], "done");

    let (status, _) = call(&router, "DELETE", &format!("/growth/items/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, empty) = call(&router, "GET", "/growth/items", None).await;
    assert_eq!(empty, json!([]));
}

#[tokio::test]
async fn an_unknown_kind_or_bad_date_is_refused() {
    let router = fresh().await;
    let (status, body) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({ "kind": "mystery", "title": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["field"], "kind");

    let (status, body) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({ "kind": "brag", "title": "x", "dueDate": "2026-13-01" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["field"], "dueDate");
}

#[tokio::test]
async fn the_overview_counts_the_pipeline_and_flags_stale_work() {
    let router = fresh().await;
    let (status, variant) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({
            "kind": "resume_variant",
            "title": "Backend — Rust focus",
            "data": { "target": "Backend intern" }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let variant_id = variant["id"].as_str().unwrap().to_string();

    let (status, application) = call(
        &router,
        "POST",
        "/applications",
        Some(json!({
            "company": "Acme",
            "role": "Backend intern",
            "status": "interview",
            "appliedAt": "2026-01-01T00:00:00Z",
            "source": "  Referral  ",
            "resumeVariantId": variant_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(application["source"], "Referral");
    assert_eq!(application["resumeVariantId"], variant_id);

    let app_id = application["id"].as_str().unwrap().to_string();
    let (status, patched) = call(
        &router,
        "PATCH",
        &format!("/applications/{app_id}"),
        Some(json!({ "source": null, "resumeVariantId": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(patched["source"].is_null());
    assert!(patched["resumeVariantId"].is_null());

    let (status, restored) = call(
        &router,
        "PATCH",
        &format!("/applications/{app_id}"),
        Some(json!({ "source": "Referral", "resumeVariantId": variant_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");

    let (_, _) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({
            "kind": "brag",
            "title": "Cut p95 latency",
            "data": { "impact": "40%" }
        })),
    )
    .await;
    let (_, _) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({
            "kind": "commitment",
            "title": "Old promise",
            "dueDate": "2026-01-01"
        })),
    )
    .await;

    let (status, overview) = call(&router, "GET", "/growth/overview", None).await;
    assert_eq!(status, StatusCode::OK, "{overview}");
    assert_eq!(overview["funnel"]["interview"], 1);
    assert_eq!(overview["funnel"]["responseRate"], 1.0);
    assert_eq!(overview["staleApplications"].as_array().unwrap().len(), 1);
    assert_eq!(overview["unassignedApplications"], 0);
    let performance = overview["variantPerformance"].as_array().unwrap();
    assert_eq!(performance.len(), 1);
    assert_eq!(performance[0]["variantId"], variant_id);
    assert_eq!(performance[0]["title"], "Backend — Rust focus");
    assert_eq!(performance[0]["applications"], 1);
    assert_eq!(performance[0]["responses"], 1);
    assert_eq!(performance[0]["interviews"], 1);
    assert_eq!(performance[0]["offers"], 0);
    let sources = overview["sourcePerformance"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["source"], "Referral");
    assert_eq!(sources[0]["applications"], 1);
    assert_eq!(sources[0]["responses"], 1);
    assert_eq!(sources[0]["interviews"], 1);
    assert_eq!(overview["unattributedApplications"], 0);
    assert_eq!(overview["overdue"].as_array().unwrap().len(), 1);
    assert!(overview["digest"].as_array().unwrap().len() >= 3);

    let (status, kinds) = call(&router, "GET", "/growth/kinds", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kinds["kinds"].as_array().unwrap().len(), 17);
}

#[tokio::test]
async fn the_share_card_needs_a_profile_and_uses_only_its_fields() {
    let router = fresh().await;
    let (status, _) = call(&router, "GET", "/growth/share", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = call(
        &router,
        "POST",
        "/growth/items",
        Some(json!({
            "kind": "public_profile",
            "title": "Ari",
            "status": "active",
            "data": { "headline": "Backend engineer", "skills": ["Rust", "SQL"] }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, share) = call(&router, "GET", "/growth/share", None).await;
    assert_eq!(status, StatusCode::OK);
    let text = share["text"].as_str().unwrap();
    assert!(text.contains("Backend engineer"));
    assert!(text.contains("Skills: Rust, SQL"));
    assert!(!text.contains("password"));
}

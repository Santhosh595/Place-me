//! Deterministic resume tailoring over HTTP.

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
    let dir = std::env::temp_dir().join(format!("career-os-tailor-test-{stamp}"));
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
async fn tailoring_ranks_stored_entries_and_refuses_an_empty_posting() {
    let router = fresh().await;
    let profile = json!({
        "contact": { "name": "Ari", "email": "", "phone": "", "phoneInclude": false, "links": [], "photoUploadId": null },
        "sections": {
            "projects": [{
                "id": "p1",
                "title": "Search API",
                "subtitle": "",
                "detail": "Rust service backed by PostgreSQL",
                "start": "",
                "end": "",
                "ongoing": false,
                "marks": "",
                "marksKind": "none",
                "uploadId": null,
                "include": true
            }],
            "skills": [{
                "id": "s1",
                "title": "Rust, SQL",
                "subtitle": "",
                "detail": "",
                "start": "",
                "end": "",
                "ongoing": false,
                "marks": "",
                "marksKind": "none",
                "uploadId": null,
                "include": true
            }]
        }
    });
    let (status, body) = call(&router, "PUT", "/resume/profile", Some(profile)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, tailored) = call(
        &router,
        "POST",
        "/resume/tailor",
        Some(json!({ "jobDescription": "Rust backend with PostgreSQL and React" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tailored}");
    assert!(tailored["matched"]
        .as_array()
        .unwrap()
        .iter()
        .any(|term| term == "rust"));
    assert!(tailored["matched"]
        .as_array()
        .unwrap()
        .iter()
        .any(|term| term == "postgresql"));
    assert_eq!(tailored["suggestions"][0]["title"], "Search API");
    assert!(tailored["coveragePercent"].as_i64().unwrap() > 0);

    let (status, error) = call(
        &router,
        "POST",
        "/resume/tailor",
        Some(json!({ "jobDescription": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");
    assert_eq!(error["error"]["field"], "jobDescription");
}

//! Phase 1: the provider surface, end to end through the router.
//!
//! What matters here is not that a row round-trips -- `career-os-db` tests that --
//! but the two promises the HTTP layer makes: a stored key is never handed back,
//! and a provider that speaks the OpenAI wire format works without the app
//! knowing anything about it beyond its base URL.
//!
//! The stub is a local axum server, so these tests never reach the internet.

use std::sync::Arc;

use axum::body::Body;
use axum::http::StatusCode;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn app() -> Router {
    let state = AppState::new(
        Arc::new(Config::default()),
        career_os_db::pool::open_in_memory()
            .await
            .expect("in-memory db"),
    );
    router(state)
}

fn from_loopback<B>(req: axum::http::Request<B>) -> axum::http::Request<B> {
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    req
}

struct Res {
    status: StatusCode,
    raw: String,
    body: serde_json::Value,
}

async fn send(app: &Router, req: axum::http::Request<Body>) -> Res {
    let res = app.clone().oneshot(from_loopback(req)).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    let body = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
    Res { status, raw, body }
}

async fn get(app: &Router, path: &str) -> Res {
    send(
        app,
        axum::http::Request::get(path).body(Body::empty()).unwrap(),
    )
    .await
}

async fn post(app: &Router, path: &str, body: serde_json::Value) -> Res {
    send(
        app,
        axum::http::Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

async fn patch(app: &Router, path: &str, body: serde_json::Value) -> Res {
    send(
        app,
        axum::http::Request::patch(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

async fn put(app: &Router, path: &str, body: serde_json::Value) -> Res {
    send(
        app,
        axum::http::Request::put(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

async fn delete(app: &Router, path: &str) -> Res {
    send(
        app,
        axum::http::Request::delete(path)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

/// A local OpenAI-shaped server. Returns the base URL to store on a provider.
async fn stub_server() -> String {
    let app = Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async {
                Json(json!({"data": [{"id": "stub-1"}, {"id": "stub-2"}]}))
            }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(|| async {
                Json(json!({"choices": [{"message": {"role": "assistant", "content": "hi"}}]}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/v1")
}

/// A key distinctive enough that finding it in a response body cannot be a
/// coincidence.
const SECRET: &str = "sk-live-must-never-be-serialised-0001";

async fn create(app: &Router, body: serde_json::Value) -> Res {
    post(app, "/agent/providers", body).await
}

#[tokio::test]
async fn a_stored_key_is_never_returned_by_any_read() {
    let app = app().await;
    let created = create(
        &app,
        json!({"preset": "groq", "label": "Groq", "apiKey": SECRET}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    assert!(!created.raw.contains(SECRET), "create leaked the key");
    assert_eq!(created.body["hasKey"], json!(true));
    assert_eq!(created.body["keyHint"], json!("0001"));

    assert!(!created.body["id"].as_str().unwrap().is_empty());

    // Both reads the browser can make, and the prefixed mount the contract names.
    for path in [
        "/agent/providers".to_string(),
        "/api/agent/providers".to_string(),
    ] {
        let res = get(&app, &path).await;
        assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.raw);
        assert!(!res.raw.contains(SECRET), "{path} leaked the key");
        assert!(!res.raw.contains("sk-"), "{path} leaked a key-shaped value");
    }
}

#[tokio::test]
async fn a_key_survives_an_edit_that_does_not_mention_it() {
    let app = app().await;
    let created = create(
        &app,
        json!({"preset": "groq", "label": "Groq", "apiKey": SECRET}),
    )
    .await;
    let id = created.body["id"].as_str().unwrap().to_string();

    let renamed = patch(
        &app,
        &format!("/agent/providers/{id}"),
        json!({"label": "Groq fast"}),
    )
    .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.raw);
    assert_eq!(renamed.body["label"], json!("Groq fast"));
    assert_eq!(renamed.body["hasKey"], json!(true), "the key was dropped");
    assert!(!renamed.raw.contains(SECRET));

    // An explicit clear removes it, and says so.
    let cleared = patch(
        &app,
        &format!("/agent/providers/{id}"),
        json!({"clearKey": true}),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.raw);
    assert_eq!(cleared.body["hasKey"], json!(false));
}

#[tokio::test]
async fn a_non_http_base_url_is_refused_with_the_field_named() {
    let app = app().await;
    let res = create(
        &app,
        json!({"preset": "custom", "label": "Bad", "baseUrl": "ftp://example.com/v1"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
    assert_eq!(res.body["error"]["code"], json!("validation_failed"));
    assert_eq!(res.body["error"]["field"], json!("baseUrl"));
}

#[tokio::test]
async fn a_custom_provider_needs_a_base_url() {
    let app = app().await;
    let res = create(&app, json!({"preset": "custom", "label": "Mine"})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
    assert_eq!(res.body["error"]["field"], json!("baseUrl"));

    // A known preset supplies its own, so the same body succeeds for it.
    let ok = create(&app, json!({"preset": "ollama", "label": "Ollama"})).await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.raw);
    assert_eq!(ok.body["hasKey"], json!(false));
}

#[tokio::test]
async fn the_daily_cap_is_stored_and_validated() {
    let app = app().await;
    let current = get(&app, "/agent/settings").await;
    assert_eq!(current.status, StatusCode::OK, "{}", current.raw);
    assert_eq!(current.body["dailyCallCap"], json!(50));

    let too_low = put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": null, "externalConsent": false, "timeoutSecs": 60, "dailyCallCap": 0}),
    )
    .await;
    assert_eq!(too_low.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(too_low.body["error"]["field"], json!("dailyCallCap"));

    let saved = put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": null, "externalConsent": false, "timeoutSecs": 60, "dailyCallCap": 7}),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.raw);
    assert_eq!(saved.body["dailyCallCap"], json!(7));

    let usage = get(&app, "/agent/usage").await;
    assert_eq!(usage.status, StatusCode::OK, "{}", usage.raw);
    assert_eq!(usage.body["calls"], json!(0));
    assert_eq!(usage.body["cap"], json!(7));
}

#[tokio::test]
async fn a_local_stub_provider_is_listed_tested_and_probed_for_models() {
    let app = app().await;
    let base = stub_server().await;
    let created = create(
        &app,
        json!({"preset": "custom", "label": "Stub", "baseUrl": base, "model": "stub-1", "isLocal": true}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    assert_eq!(created.body["isLocal"], json!(true));
    let id = created.body["id"].as_str().unwrap().to_string();

    let tested = post(&app, &format!("/agent/providers/{id}/test"), json!({})).await;
    assert_eq!(tested.status, StatusCode::OK, "{}", tested.raw);
    assert_eq!(tested.body["ok"], json!(true), "{}", tested.raw);
    assert_eq!(tested.body["model"], json!("stub-1"));

    // Last four only: enough to recognise a key, never enough to use one.
    let keyed = create(
        &app,
        json!({"preset": "custom", "label": "Keyed", "baseUrl": base, "model": "stub-1", "isLocal": true, "apiKey": SECRET, "fallbackModels": ["stub-2", "stub-2", " stub-3 "]}),
    )
    .await;
    assert_eq!(keyed.status, StatusCode::CREATED, "{}", keyed.raw);
    assert_eq!(keyed.body["keyHint"], json!("0001"), "{}", keyed.raw);
    assert_eq!(keyed.body["fallbackModels"], json!(["stub-2", "stub-3"]));
    assert!(!keyed.raw.contains(SECRET));

    let models = get(&app, &format!("/agent/providers/{id}/models")).await;
    assert_eq!(models.status, StatusCode::OK, "{}", models.raw);
    assert_eq!(models.body["models"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_dead_provider_reports_a_redacted_failure_not_a_panic() {
    let app = app().await;
    let created = create(
        &app,
        json!({"preset": "custom", "label": "Dead", "baseUrl": "http://127.0.0.1:9/v1", "model": "stub-1", "isLocal": true, "apiKey": SECRET}),
    )
    .await;
    let id = created.body["id"].as_str().unwrap().to_string();

    let tested = post(&app, &format!("/agent/providers/{id}/test"), json!({})).await;
    assert_eq!(tested.status, StatusCode::OK, "{}", tested.raw);
    assert_eq!(tested.body["ok"], json!(false));
    assert!(!tested.raw.contains(SECRET), "the failure leaked the key");

    // The models read is a real failure, so it carries a code the UI can branch on.
    let models = get(&app, &format!("/agent/providers/{id}/models")).await;
    assert_eq!(models.status, StatusCode::BAD_GATEWAY, "{}", models.raw);
    assert_eq!(
        models.body["error"]["code"],
        json!("agent_provider_unreachable")
    );
}

#[tokio::test]
async fn deleting_a_provider_is_idempotent_from_the_second_call() {
    let app = app().await;
    let created = create(&app, json!({"preset": "groq", "label": "Groq"})).await;
    let id = created.body["id"].as_str().unwrap().to_string();

    let first = delete(&app, &format!("/agent/providers/{id}")).await;
    assert_eq!(first.status, StatusCode::NO_CONTENT, "{}", first.raw);

    let second = delete(&app, &format!("/agent/providers/{id}")).await;
    assert_eq!(second.status, StatusCode::NOT_FOUND);
    assert_eq!(second.body["error"]["code"], json!("not_found"));
}

#[tokio::test]
async fn the_active_provider_must_exist_and_clears_with_null() {
    let app = app().await;
    let created = create(&app, json!({"preset": "groq", "label": "Groq"})).await;
    let id = created.body["id"].as_str().unwrap().to_string();

    let missing = put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": "00000000-0000-4000-8000-000000000000", "externalConsent": true}),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.raw);

    let saved = put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": true, "timeoutSecs": 45}),
    )
    .await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.raw);
    assert_eq!(saved.body["activeProviderId"], json!(id));
    assert_eq!(saved.body["externalConsent"], json!(true));
    assert_eq!(saved.body["timeoutSecs"], json!(45));

    let read = get(&app, "/agent/settings").await;
    assert_eq!(read.body["activeProviderId"], json!(id));

    let cleared = put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": null, "externalConsent": false}),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.raw);
    assert_eq!(cleared.body["activeProviderId"], json!(null));
    assert_eq!(cleared.body["externalConsent"], json!(false));
}

#[tokio::test]
async fn deleting_the_active_provider_clears_the_selection() {
    let app = app().await;
    let created = create(&app, json!({"preset": "groq", "label": "Groq"})).await;
    let id = created.body["id"].as_str().unwrap().to_string();
    put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": true}),
    )
    .await;

    delete(&app, &format!("/agent/providers/{id}")).await;

    let read = get(&app, "/agent/settings").await;
    assert_eq!(read.body["activeProviderId"], json!(null));
}

#[tokio::test]
async fn presets_are_served_without_a_key_field() {
    let app = app().await;
    let res = get(&app, "/agent/providers/presets").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    let list = res.body.as_array().expect("an array of presets");
    assert!(
        list.len() >= 10,
        "expected the curated list, got {}",
        list.len()
    );
    let custom = list
        .iter()
        .find(|p| p["id"] == json!("custom"))
        .expect("a custom preset");
    assert_eq!(custom["baseUrl"], json!(""));
}

#[tokio::test]
async fn an_unknown_preset_is_refused() {
    let app = app().await;
    let res = create(&app, json!({"preset": "not-a-thing", "label": "X"})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
}

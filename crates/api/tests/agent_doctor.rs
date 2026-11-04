//! The Project Doctor: the report, the bounded log tail, the fixed actions, and
//! chat grounded in facts.
//!
//! The report's job is to be *measured*. These tests assert it reflects rows the
//! test itself inserted, rather than the shape of an empty database, because an
//! empty report passes on shape alone and would hide a query that returns
//! nothing.
//!
//! No test reaches the internet. The one chat test talks to a local axum stub.

use std::sync::Arc;

use axum::body::Body;
use axum::http::StatusCode;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn setup() -> (Router, sqlx::SqlitePool) {
    let pool = career_os_db::pool::open_in_memory()
        .await
        .expect("in-memory db");
    let state = AppState::new(Arc::new(Config::default()), pool.clone());
    (router(state), pool)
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

async fn seed_failed_job(pool: &sqlx::SqlitePool) -> String {
    let id = "11111111-1111-4111-8111-111111111111";
    sqlx::query(
        "INSERT INTO jobs (id, kind, payload, state, run_at, attempts, last_error, locked_at, created_at)
         VALUES (?, 'sync', '{}', 'failed', '2026-10-20T00:00:00Z', 2, 'the feed timed out', NULL, '2026-10-20T00:00:00Z')",
    )
    .bind(id)
    .execute(pool)
    .await
    .expect("seed a failed job");
    id.to_string()
}

#[tokio::test]
async fn the_report_reads_health_migrations_and_verify() {
    let (app, _pool) = setup().await;
    let res = get(&app, "/agent/doctor").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);

    assert_eq!(res.body["databaseOk"], json!(true));
    assert_eq!(res.body["migrationsCurrent"], json!(true));
    assert!(res.body["verifyOk"].is_boolean());
    assert!(
        res.body["counts"].is_object(),
        "counts must be the verify counts"
    );
    assert!(res.body["sourceIssues"].is_array());
    assert!(res.body["jobIssues"].is_array());
    assert!(res.body["log"]["lines"].is_array());
    assert!(res.body["log"]["truncated"].is_boolean());
    assert!(
        res.body["generatedAt"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "the report says when it was taken"
    );

    // The prefixed mount the contract names.
    let prefixed = get(&app, "/api/agent/doctor").await;
    assert_eq!(prefixed.status, StatusCode::OK, "{}", prefixed.raw);
}

#[tokio::test]
async fn the_report_lists_the_failed_job_and_a_retry_clears_it() {
    let (app, pool) = setup().await;
    let job_id = seed_failed_job(&pool).await;

    let report = get(&app, "/agent/doctor").await;
    let issues = report.body["jobIssues"].as_array().unwrap();
    assert!(
        issues
            .iter()
            .any(|j| j["id"] == json!(job_id) && j["state"] == json!("failed")),
        "the seeded failed job must appear: {}",
        report.raw
    );

    let retry = post(
        &app,
        "/agent/doctor/actions",
        json!({"action": "retry_failed_jobs", "confirm": true}),
    )
    .await;
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.raw);
    assert_eq!(retry.body["ok"], json!(true));
    assert!(
        retry.body["detail"]
            .as_str()
            .unwrap()
            .contains("requeued 1"),
        "{}",
        retry.raw
    );

    // Requeued means it is no longer in the failed list.
    let after = get(&app, "/agent/doctor").await;
    assert!(
        after.body["jobIssues"]
            .as_array()
            .unwrap()
            .iter()
            .all(|j| j["id"] != json!(job_id) || j["state"] != json!("failed")),
        "a requeued job is not failed any more: {}",
        after.raw
    );
}

#[tokio::test]
async fn the_log_tail_filters_by_level_and_is_bounded() {
    let dir = std::env::temp_dir().join(format!("career-os-doctor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("backend.log");
    let body = "\
2026-10-20T00:00:00.000000Z  INFO starting
2026-10-20T00:00:01.000000Z  WARN a source is stale
2026-10-20T00:00:02.000000Z ERROR the feed failed
";
    std::fs::write(&path, body).unwrap();
    std::env::set_var("CAREER_OS_LOG_FILE", &path);

    let (app, _pool) = setup().await;

    let warn = get(&app, "/agent/doctor/logs?level=warn&limit=10").await;
    assert_eq!(warn.status, StatusCode::OK, "{}", warn.raw);
    let lines = warn.body["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "info is filtered out: {}", warn.raw);
    assert_eq!(lines[0]["level"], json!("warn"));
    assert_eq!(lines[1]["level"], json!("error"));

    let default_level = get(&app, "/agent/doctor/logs").await;
    assert_eq!(
        default_level.body["lines"].as_array().unwrap().len(),
        2,
        "warn is the default, so info stays out: {}",
        default_level.raw
    );

    let all = get(&app, "/agent/doctor/logs?level=info").await;
    assert_eq!(
        all.body["lines"].as_array().unwrap().len(),
        3,
        "lowering the level to info brings the third line in: {}",
        all.raw
    );

    let too_few = get(&app, "/agent/doctor/logs?level=info&limit=1").await;
    assert_eq!(too_few.body["lines"].as_array().unwrap().len(), 1);
    assert_eq!(too_few.body["truncated"], json!(true));

    let bad = get(&app, "/agent/doctor/logs?level=loud").await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.raw);
    assert_eq!(bad.body["error"]["field"], json!("level"));

    std::env::remove_var("CAREER_OS_LOG_FILE");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn an_unknown_action_is_rejected_and_a_mutating_one_needs_confirmation() {
    let (app, _pool) = setup().await;

    let unknown = post(
        &app,
        "/agent/doctor/actions",
        json!({"action": "drop-tables", "confirm": true}),
    )
    .await;
    assert_eq!(
        unknown.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        unknown.raw
    );
    assert_eq!(unknown.body["error"]["field"], json!("action"));

    let unconfirmed = post(&app, "/agent/doctor/actions", json!({"action": "backup"})).await;
    assert_eq!(
        unconfirmed.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        unconfirmed.raw
    );
    assert_eq!(unconfirmed.body["error"]["field"], json!("confirm"));

    // Verify is read-only, so it needs no confirmation.
    let verify = post(&app, "/agent/doctor/actions", json!({"action": "verify"})).await;
    assert_eq!(verify.status, StatusCode::OK, "{}", verify.raw);
    assert!(verify.body["ok"].is_boolean());
}

#[tokio::test]
async fn backup_refuses_an_in_memory_installation_rather_than_pretending() {
    let (app, _pool) = setup().await;
    let res = post(
        &app,
        "/agent/doctor/actions",
        json!({"action": "backup", "confirm": true}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["ok"], json!(false));
    assert!(
        res.body["detail"].as_str().unwrap().contains("memory"),
        "{}",
        res.raw
    );
}

#[tokio::test]
async fn sync_source_needs_a_real_source() {
    let (app, _pool) = setup().await;

    let missing = post(
        &app,
        "/agent/doctor/actions",
        json!({"action": "sync_source", "confirm": true}),
    )
    .await;
    assert_eq!(
        missing.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        missing.raw
    );
    assert_eq!(missing.body["error"]["field"], json!("sourceId"));

    let not_found = post(
        &app,
        "/agent/doctor/actions",
        json!({
            "action": "sync_source",
            "confirm": true,
            "sourceId": "00000000-0000-4000-8000-000000000001",
        }),
    )
    .await;
    assert_eq!(not_found.status, StatusCode::NOT_FOUND, "{}", not_found.raw);
}

#[tokio::test]
async fn chat_without_a_provider_is_a_409_with_a_code() {
    let (app, _pool) = setup().await;
    let res = post(
        &app,
        "/agent/doctor/chat",
        json!({"messages": [{"role": "user", "content": "anything wrong?"}]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.raw);
    assert_eq!(res.body["error"]["code"], json!("agent_not_configured"));
}

#[tokio::test]
async fn chat_to_a_hosted_provider_needs_consent() {
    let (app, _pool) = setup().await;
    let created = post(
        &app,
        "/agent/providers",
        json!({"preset": "groq", "label": "Groq", "apiKey": "sk-test-consent"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;

    let res = post(
        &app,
        "/agent/doctor/chat",
        json!({"messages": [{"role": "user", "content": "hello"}]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.raw);
    assert_eq!(res.body["error"]["code"], json!("agent_consent_required"));
}

/// A local OpenAI-shaped server: `/models` and a chat completion that echoes a
/// fixed answer, so the assertion is about the run, not the model.
async fn stub_server() -> String {
    let app = Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async { Json(json!({"data": [{"id": "stub-1"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(|| async {
                Json(json!({
                    "model": "stub-1",
                    "choices": [{"message": {"role": "assistant", "content": "pong"}}],
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/v1")
}

#[tokio::test]
async fn chat_records_a_run_and_the_answer_comes_back() {
    let (app, _pool) = setup().await;
    let base = stub_server().await;
    let created = post(
        &app,
        "/agent/providers",
        json!({
            "preset": "custom",
            "label": "Stub",
            "baseUrl": base,
            "model": "stub-1",
            "isLocal": true,
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    let provider_id = created.body["id"].as_str().unwrap().to_string();
    put(
        &app,
        "/agent/settings",
        json!({"activeProviderId": provider_id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;

    let res = post(
        &app,
        "/agent/doctor/chat",
        json!({"messages": [{"role": "user", "content": "anything wrong?"}]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["agent"], json!("doctor"));
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    assert_eq!(res.body["output"]["content"], json!("pong"));
    let run_id = res.body["id"].as_str().unwrap().to_string();

    let fetched = get(&app, &format!("/agent/runs/{run_id}")).await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.raw);
    assert_eq!(fetched.body["id"], json!(run_id));

    let listed = get(&app, "/agent/runs?agent=doctor").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.raw);
    assert!(
        listed
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == json!(run_id)),
        "the run is listed: {}",
        listed.raw
    );
}

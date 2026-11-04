//! The Career Copilot: the context it reads, the provider gate, schema
//! validation, and the rule that a suggestion never becomes a row by itself.
//!
//! The stub model is a local axum server. Nothing here reaches the internet,
//! and the asserted draft is the stub's fixed answer rather than a claim about
//! what a real model would say.

use std::sync::{Arc, Mutex};
use std::time::Duration;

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

async fn send_json(app: &Router, method: &str, path: &str, body: serde_json::Value) -> Res {
    send(
        app,
        axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
}

async fn post(app: &Router, path: &str, body: serde_json::Value) -> Res {
    send_json(app, "POST", path, body).await
}

/// An OpenAI-shaped server that answers with `content` at
/// `/v1/chat/completions`, on a loopback port.
async fn stub_server(content: &str) -> String {
    let answer = content.to_string();
    let app = Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async { Json(json!({"data": [{"id": "stub-1"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(move || {
                let answer = answer.clone();
                async move {
                    Json(json!({
                        "model": "stub-1",
                        "choices": [{"message": {"role": "assistant", "content": answer}}],
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/v1")
}

async fn configure_stub(app: &Router, base: &str) -> String {
    let created = post(
        app,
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
    let id = created.body["id"].as_str().unwrap().to_string();
    let settings = send_json(
        app,
        "PUT",
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;
    assert_eq!(settings.status, StatusCode::OK, "{}", settings.raw);
    id
}

#[tokio::test]
async fn the_daily_cap_blocks_the_next_call_with_a_plain_code() {
    let (app, _pool) = setup().await;
    let base = stub_server("{}").await;
    let id = configure_stub(&app, &base).await;
    let settings = send_json(
        &app,
        "PUT",
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30, "dailyCallCap": 1}),
    )
    .await;
    assert_eq!(settings.status, StatusCode::OK, "{}", settings.raw);

    let first = post(&app, "/agent/copilot/generate", json!({"kind": "goals"})).await;
    assert_ne!(first.status, StatusCode::TOO_MANY_REQUESTS, "{}", first.raw);

    let second = post(&app, "/agent/copilot/generate", json!({"kind": "goals"})).await;
    assert_eq!(
        second.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        second.raw
    );
    assert_eq!(
        second.body["error"]["code"],
        json!("agent_call_cap_reached")
    );

    let usage = get(&app, "/agent/usage").await;
    assert_eq!(usage.body["calls"], json!(1), "{}", usage.raw);
    assert_eq!(usage.body["cap"], json!(1));
}

#[tokio::test]
async fn a_background_run_returns_before_the_answer_and_can_be_polled() {
    let (app, _pool) = setup().await;
    let base = stub_server("all done").await;
    configure_stub(&app, &base).await;

    let started = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "hello", "background": true}),
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.raw);
    let id = started.body["id"].as_str().unwrap().to_string();
    assert!(
        matches!(started.body["status"].as_str(), Some("running" | "done")),
        "{}",
        started.raw
    );

    let mut latest = started.body;
    for _ in 0..100 {
        if latest["status"] == json!("done") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        latest = get(&app, &format!("/agent/runs/{id}")).await.body;
    }
    assert_eq!(latest["status"], json!("done"), "{latest}");

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert_eq!(steps.status, StatusCode::OK, "{}", steps.raw);
    assert_eq!(steps.body[0]["text"], json!("hello"));
    assert_eq!(
        steps.body.as_array().unwrap().last().unwrap()["text"],
        json!("all done")
    );
}

#[tokio::test]
async fn the_context_reports_the_readers_rows_and_the_resume_shape() {
    let (app, _pool) = setup().await;

    let profile = send_json(
        &app,
        "PATCH",
        "/profile",
        json!({"targetRoles": ["Backend intern"], "remoteOk": true}),
    )
    .await;
    assert_eq!(profile.status, StatusCode::OK, "{}", profile.raw);

    let skill = post(&app, "/skills", json!({"name": "Rust"})).await;
    assert_eq!(skill.status, StatusCode::CREATED, "{}", skill.raw);

    let goal = post(
        &app,
        "/progress/goals",
        json!({
            "title": "Twenty problems", "metric": "leetcode_solves",
            "target": 20.0, "periodStart": "2026-10-01", "periodEnd": "2026-11-01"
        }),
    )
    .await;
    assert_eq!(goal.status, StatusCode::CREATED, "{}", goal.raw);

    let milestone = post(
        &app,
        "/roadmap",
        json!({
            "title": "Ship the parser", "description": "A real one",
            "tag": "portfolio", "definitionOfDone": "tests pass"
        }),
    )
    .await;
    assert_eq!(milestone.status, StatusCode::CREATED, "{}", milestone.raw);

    let res = get(&app, "/agent/copilot/context").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(
        res.body["profile"]["targetRoles"],
        json!(["Backend intern"])
    );
    assert!(
        res.body["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == json!("Rust")),
        "{}",
        res.raw
    );
    assert!(
        res.body["goals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["title"] == json!("Twenty problems")),
        "{}",
        res.raw
    );
    assert_eq!(res.body["roadmap"][0]["title"], json!("Ship the parser"));
    assert_eq!(res.body["applications"], json!(0));
    assert_eq!(res.body["resume"]["available"], json!(false));
    assert!(
        res.body["goalPeriod"]["start"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "the goal window is computed on the server"
    );
    assert!(
        !res.raw.contains("resumeText"),
        "the context never carries the resume text"
    );
}

#[tokio::test]
async fn generate_without_a_provider_names_the_reason() {
    let (app, _pool) = setup().await;
    let res = post(&app, "/agent/copilot/generate", json!({"kind": "goals"})).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.raw);
    assert_eq!(res.body["error"]["code"], json!("agent_not_configured"));
    let message = res.body["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("no AI provider is configured"),
        "the message is written for the reader: {message}"
    );
    assert!(
        !message.contains("internal error"),
        "an expected state is not an internal error: {message}"
    );
}

#[tokio::test]
async fn a_valid_draft_is_stored_as_a_done_run() {
    let (app, pool) = setup().await;
    let base = stub_server(
        r#"{"items":[{"title":"Solve 20 problems","metric":"leetcode_solves","target":20,"why":"practice for interviews"}]}"#,
    )
    .await;
    configure_stub(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/generate",
        json!({"kind": "goals", "focus": "interview prep"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["agent"], json!("copilot"));
    assert_eq!(res.body["kind"], json!("goals"));
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    assert_eq!(
        res.body["output"]["data"]["items"][0]["title"],
        json!("Solve 20 problems")
    );
    let recorded: String = sqlx::query_scalar("SELECT input_json FROM agent_runs WHERE id = ?")
        .bind(res.body["id"].as_str().unwrap())
        .fetch_one(&pool)
        .await
        .expect("the run row");
    assert!(
        recorded.contains("interview prep"),
        "the run records what was asked: {recorded}"
    );
}

#[tokio::test]
async fn a_link_the_feed_never_gave_is_an_error_run_not_a_suggestion() {
    let (app, _pool) = setup().await;
    let base = stub_server(
        r#"{"items":[{"title":"Imaginary Hack","type":"hackathon","url":"https://example.test/invented","why":"great"}]}"#,
    )
    .await;
    configure_stub(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/generate",
        json!({"kind": "opportunities"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("error"), "{}", res.raw);
    let error = res.body["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("could not be used"),
        "the reason is recorded: {error}"
    );
    assert!(res.body["output"].is_null());
}

#[tokio::test]
async fn a_review_without_a_resume_is_refused_before_the_model_is_called() {
    let (app, _pool) = setup().await;
    let base = stub_server("{}").await;
    configure_stub(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/generate",
        json!({"kind": "resume_review"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
    assert_eq!(res.body["error"]["code"], json!("agent_no_resume"));

    let runs = get(&app, "/agent/runs?agent=copilot").await;
    assert_eq!(runs.status, StatusCode::OK, "{}", runs.raw);
    assert_eq!(
        runs.body.as_array().unwrap().len(),
        0,
        "no run is recorded when the request never reached a provider"
    );
}

#[tokio::test]
async fn an_unknown_kind_is_a_validation_error() {
    let (app, _pool) = setup().await;
    let res = post(
        &app,
        "/agent/copilot/generate",
        json!({"kind": "cover_letter"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
    assert_eq!(res.body["error"]["field"], json!("kind"));
}

/* ------------------------------------------------------------ agent loop */

/// A model that calls `tool` with `args` on its first turn and answers plainly
/// once it sees a tool result. `calls` counts requests, so the test can prove the
/// loop actually went around rather than assuming it.
#[tokio::test]
async fn a_run_never_carries_the_key_back_and_providers_show_only_a_hint() {
    const SECRET: &str = "sk-supersecret-1234";
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_skills", json!({})).await;

    let created = post(
        &app,
        "/agent/providers",
        json!({
            "preset": "custom", "label": "Stub", "baseUrl": base,
            "model": "stub-1", "isLocal": true, "apiKey": SECRET,
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    assert_eq!(created.body["keyHint"], json!("1234"), "{}", created.raw);
    assert!(!created.raw.contains(SECRET), "create leaked the key");
    let id = created.body["id"].as_str().unwrap().to_string();
    send_json(
        &app,
        "PUT",
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;

    let run = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "what are my skills"}),
    )
    .await;
    assert_eq!(run.status, StatusCode::OK, "{}", run.raw);
    assert!(!run.raw.contains(SECRET), "the run leaked the key");

    let listed = get(&app, "/agent/providers").await;
    assert!(
        !listed.raw.contains(SECRET),
        "the provider list leaked the key"
    );
    let one = get(&app, &format!("/agent/providers/{id}")).await;
    assert!(!one.raw.contains(SECRET), "one provider leaked the key");

    let steps = get(
        &app,
        &format!("/agent/runs/{}/steps", run.body["id"].as_str().unwrap()),
    )
    .await;
    assert!(!steps.raw.contains(SECRET), "the transcript leaked the key");
}

async fn stub_agent_server(
    tool: &str,
    args: serde_json::Value,
) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let tool = tool.to_string();
    let app = Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async { Json(json!({"data": [{"id": "stub-1"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(move |Json(body): Json<serde_json::Value>| {
                let counter = counter.clone();
                let tool = tool.clone();
                let args = args.clone();
                async move {
                    let n = counter.fetch_add(1, Ordering::SeqCst);
                    let saw_result = body["messages"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|x| x["role"] == json!("tool")));
                    if saw_result {
                        let ok = body["messages"]
                            .as_array()
                            .and_then(|m| {
                                m.iter()
                                    .rev()
                                    .find(|x| x["role"] == json!("assistant"))?
                                    .get("tool_calls")
                            })
                            .and_then(|c| c.as_array())
                            .and_then(|c| c.first())
                            .and_then(|c| c["function"]["arguments"].as_str())
                            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                            .is_some_and(|v| v.is_object());
                        if !ok {
                            return Json(json!({
                                "model": "stub-1",
                                "choices": [{"message": {
                                    "role": "assistant",
                                    "content": "tool arguments were not an object",
                                }}],
                            }));
                        }
                    }
                    if n == 0 && !saw_result {
                        Json(json!({
                            "model": "stub-1",
                            "choices": [{"message": {
                                "role": "assistant",
                                "content": null,
                                "tool_calls": [{
                                    "id": "call_1",
                                    "type": "function",
                                    "function": {
                                        "name": tool,
                                        "arguments": args.to_string(),
                                    }
                                }]
                            }}],
                        }))
                    } else {
                        Json(json!({
                            "model": "stub-1",
                            "choices": [{"message": {
                                "role": "assistant",
                                "content": "Finished the task.",
                            }}],
                        }))
                    }
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), calls)
}

async fn configure_agent(app: &Router, base: &str) {
    let created = post(
        app,
        "/agent/providers",
        json!({
            "preset": "custom", "label": "Stub", "baseUrl": base,
            "model": "stub-1", "isLocal": true,
        }),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();
    let settings = send_json(
        app,
        "PUT",
        "/agent/settings",
        json!({"activeProviderId": id, "externalConsent": false, "timeoutSecs": 30}),
    )
    .await;
    assert_eq!(settings.status, StatusCode::OK, "{}", settings.raw);
}

#[tokio::test]
async fn the_agent_calls_a_read_tool_and_answers_from_its_result() {
    let (app, _pool) = setup().await;
    let (base, calls) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "what am I learning?"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    assert_eq!(res.body["output"]["content"], json!("Finished the task."));

    let id = res.body["id"].as_str().unwrap();
    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert_eq!(steps.status, StatusCode::OK, "{}", steps.raw);
    let steps = steps.body.as_array().unwrap();
    let tool = steps
        .iter()
        .find(|s| s["kind"] == json!("tool"))
        .expect("a tool step");
    assert_eq!(tool["name"], json!("list_skills"));
    assert_eq!(tool["status"], json!("done"));
    assert!(tool["result"]["items"].is_array(), "{}", tool);
    assert!(
        calls.load(std::sync::atomic::Ordering::SeqCst) >= 2,
        "the model was called again with the tool result"
    );
}

#[tokio::test]
async fn a_write_waits_for_approval_and_then_happens_once() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("waiting"), "{}", res.raw);
    let id = res.body["id"].as_str().unwrap().to_string();

    let before = get(&app, "/progress/goals").await;
    assert_eq!(
        before.body.as_array().unwrap().len(),
        0,
        "nothing written yet"
    );

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let (index, _) = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, s)| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write");

    let approved = post(
        &app,
        &format!("/agent/runs/{id}/approve"),
        json!({"decisions": [{"index": index, "allow": true}]}),
    )
    .await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.raw);
    assert_eq!(approved.body["status"], json!("done"), "{}", approved.raw);

    let after = get(&app, "/progress/goals").await;
    let goals = after.body.as_array().unwrap();
    assert_eq!(goals.len(), 1, "{}", after.raw);
    assert_eq!(goals[0]["title"], json!("Ship two projects"));

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert!(
        steps
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["kind"] == json!("tool") && s["status"] == json!("done")),
        "{}",
        steps.raw
    );
}

#[tokio::test]
async fn a_denied_write_changes_nothing() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal"}),
    )
    .await;
    let id = res.body["id"].as_str().unwrap().to_string();
    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let (index, _) = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, s)| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write");

    let approved = post(
        &app,
        &format!("/agent/runs/{id}/approve"),
        json!({"decisions": [{"index": index, "allow": false}]}),
    )
    .await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.raw);
    assert_eq!(approved.body["status"], json!("done"), "{}", approved.raw);

    let goals = get(&app, "/progress/goals").await;
    assert_eq!(goals.body.as_array().unwrap().len(), 0);
    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert!(
        steps
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["status"] == json!("denied")),
        "{}",
        steps.raw
    );
}

#[tokio::test]
async fn an_unknown_access_group_is_a_named_validation_error() {
    let (app, _pool) = setup().await;
    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "hello", "exclude": ["passwords"]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.raw);
    assert_eq!(res.body["error"]["field"], json!("exclude"));
}

#[tokio::test]
async fn a_turned_off_group_is_refused_even_when_the_model_calls_it() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_goals", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "read my goals", "exclude": ["goals"]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);

    let steps = get(
        &app,
        &format!("/agent/runs/{}/steps", res.body["id"].as_str().unwrap()),
    )
    .await;
    let tool = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == json!("tool"))
        .expect("a tool step");
    assert_eq!(tool["status"], json!("error"), "{}", steps.raw);
    assert!(
        tool["result"]
            .as_str()
            .is_some_and(|text| text.contains("turned off Goals")),
        "{}",
        steps.raw
    );
}

#[tokio::test]
async fn auto_approve_runs_the_write_in_the_same_task() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal", "autoApprove": true}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    let goals = get(&app, "/progress/goals").await;
    assert_eq!(goals.body.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_invalid_write_argument_is_an_error_result_and_changes_nothing() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Impossible", "metric": "manual", "target": 0}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal", "autoApprove": true}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    let goals = get(&app, "/progress/goals").await;
    assert_eq!(goals.body.as_array().unwrap().len(), 0);

    let steps = get(
        &app,
        &format!("/agent/runs/{}/steps", res.body["id"].as_str().unwrap()),
    )
    .await;
    assert!(
        steps
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["kind"] == json!("tool") && s["status"] == json!("error")),
        "{}",
        steps.raw
    );
}

#[tokio::test]
async fn two_approvals_at_once_write_once() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal"}),
    )
    .await;
    let id = res.body["id"].as_str().unwrap().to_string();
    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let index = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write");
    let body = json!({"decisions": [{"index": index, "allow": true}]});
    let url = format!("/agent/runs/{id}/approve");
    let (first, second) = tokio::join!(post(&app, &url, body.clone()), post(&app, &url, body),);
    let ok = [&first, &second]
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(ok, 1, "{} / {}", first.raw, second.raw);
    let goals = get(&app, "/progress/goals").await;
    assert_eq!(goals.body.as_array().unwrap().len(), 1, "{}", goals.raw);
}

#[tokio::test]
async fn approving_a_run_that_is_not_waiting_is_refused() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(&app, "/agent/copilot/run", json!({"message": "look"})).await;
    let id = res.body["id"].as_str().unwrap();
    let again = post(
        &app,
        &format!("/agent/runs/{id}/approve"),
        json!({"decisions": []}),
    )
    .await;
    assert_eq!(
        again.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        again.raw
    );
}

#[tokio::test]
async fn a_waiting_task_can_be_stopped_without_running_its_change() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal"}),
    )
    .await;
    let id = res.body["id"].as_str().unwrap().to_string();
    let stopped = post(&app, &format!("/agent/runs/{id}/cancel"), json!({})).await;
    assert_eq!(stopped.status, StatusCode::OK, "{}", stopped.raw);
    assert_eq!(
        stopped.body["status"],
        json!("cancelled"),
        "{}",
        stopped.raw
    );
    assert!(stopped.body["finishedAt"].is_string(), "{}", stopped.raw);

    let goals = get(&app, "/progress/goals").await;
    assert_eq!(goals.body.as_array().unwrap().len(), 0);
    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert!(
        steps
            .body
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["status"] != json!("proposed")),
        "{}",
        steps.raw
    );

    let approve = post(
        &app,
        &format!("/agent/runs/{id}/approve"),
        json!({"decisions": [{"index": 1, "allow": true}]}),
    )
    .await;
    assert_eq!(
        approve.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        approve.raw
    );
    let again = post(&app, &format!("/agent/runs/{id}/cancel"), json!({})).await;
    assert_eq!(
        again.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        again.raw
    );
}

#[tokio::test]
async fn a_finished_task_cannot_be_cancelled() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(&app, "/agent/copilot/run", json!({"message": "look"})).await;
    assert_eq!(res.body["status"], json!("done"));
    let id = res.body["id"].as_str().unwrap();
    let stopped = post(&app, &format!("/agent/runs/{id}/cancel"), json!({})).await;
    assert_eq!(
        stopped.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        stopped.raw
    );
}

#[tokio::test]
async fn a_finished_task_takes_another_message_without_losing_the_transcript() {
    let (app, _pool) = setup().await;
    let (base, calls) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "what am I learning?"}),
    )
    .await;
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    let id = res.body["id"].as_str().unwrap().to_string();

    let more = post(
        &app,
        &format!("/agent/runs/{id}/messages"),
        json!({"message": "and what should I learn next?"}),
    )
    .await;
    assert_eq!(more.status, StatusCode::OK, "{}", more.raw);
    assert_eq!(more.body["status"], json!("done"), "{}", more.raw);
    assert!(
        calls.load(std::sync::atomic::Ordering::SeqCst) >= 3,
        "the second message reached the model"
    );

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let steps = steps.body.as_array().unwrap();
    let users: Vec<&str> = steps
        .iter()
        .filter(|s| s["kind"] == json!("user"))
        .map(|s| s["text"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(users.len(), 2, "{:?}", users);
    assert!(users[1].contains("what should I learn next"), "{:?}", users);
    assert!(
        steps.iter().filter(|s| s["kind"] == json!("tool")).count() >= 1,
        "the earlier tool result is still in the transcript"
    );
}

#[tokio::test]
async fn a_waiting_task_refuses_a_follow_up_until_the_change_is_resolved() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_goal",
        json!({"title": "Ship two projects", "metric": "manual", "target": 2}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "set me a goal"}),
    )
    .await;
    let id = res.body["id"].as_str().unwrap();
    let more = post(
        &app,
        &format!("/agent/runs/{id}/messages"),
        json!({"message": "actually, never mind"}),
    )
    .await;
    assert_eq!(
        more.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        more.raw
    );
}

#[tokio::test]
async fn a_follow_up_without_a_provider_leaves_the_task_finished() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(&app, "/agent/copilot/run", json!({"message": "look"})).await;
    let id = res.body["id"].as_str().unwrap().to_string();
    let providers = get(&app, "/agent/providers").await;
    let provider_id = providers.body.as_array().unwrap()[0]["id"]
        .as_str()
        .unwrap();
    let deleted = send_json(
        &app,
        "DELETE",
        &format!("/agent/providers/{provider_id}"),
        json!({}),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.raw);

    let more = post(
        &app,
        &format!("/agent/runs/{id}/messages"),
        json!({"message": "again"}),
    )
    .await;
    assert_eq!(more.status, StatusCode::CONFLICT, "{}", more.raw);
    let stored = get(&app, &format!("/agent/runs/{id}")).await;
    assert_eq!(stored.body["status"], json!("done"), "{}", stored.raw);
}

#[tokio::test]
async fn two_follow_ups_at_once_append_once() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("list_skills", json!({})).await;
    configure_agent(&app, &base).await;

    let res = post(&app, "/agent/copilot/run", json!({"message": "look"})).await;
    let id = res.body["id"].as_str().unwrap().to_string();
    let url = format!("/agent/runs/{id}/messages");
    let (first, second) = tokio::join!(
        post(&app, &url, json!({"message": "one more question"})),
        post(&app, &url, json!({"message": "one more question"})),
    );
    let ok = [&first, &second]
        .iter()
        .filter(|r| r.status == StatusCode::OK)
        .count();
    assert_eq!(ok, 1, "{} / {}", first.raw, second.raw);

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let users = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["kind"] == json!("user"))
        .count();
    assert_eq!(users, 2, "{}", steps.raw);
}

async fn seed_opportunity(
    pool: &sqlx::SqlitePool,
    status: career_os_core::enums::OpportunityStatus,
) -> (career_os_core::ids::OpportunityId, String, String) {
    use career_os_core::enums::{OpportunityType, Verified};
    use career_os_core::ids::{OpportunityId, SourceId};
    use career_os_core::models::Opportunity;

    let id = OpportunityId::new();
    let title = "Backend Intern".to_string();
    let organizer = "Acme Labs".to_string();
    let url = format!("https://example.com/roles/{id}");
    career_os_db::repo_opportunity::SqliteOpportunityRepo::new(pool.clone())
        .upsert_batch(&[Opportunity {
            id,
            r#type: OpportunityType::Internship,
            title: title.clone(),
            organizer: organizer.clone(),
            url: url.clone(),
            canonical_url: url,
            deadline_at: Some("2026-12-01T00:00:00Z".into()),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: true,
            prize: None,
            eligibility: None,
            skills: vec![],
            source_id: SourceId::new(),
            external_id: None,
            status,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-10-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-01T00:00:00Z".into(),
            raw: None,
        }])
        .await
        .expect("seed opportunity");
    (id, title, organizer)
}

#[tokio::test]
async fn the_agent_can_track_an_application_from_the_feed() {
    let (app, pool) = setup().await;
    let (opportunity, title, company) =
        seed_opportunity(&pool, career_os_core::enums::OpportunityStatus::Active).await;
    let (base, _) = stub_agent_server(
        "add_application",
        json!({"opportunityId": opportunity.to_string(), "status": "applied"}),
    )
    .await;
    configure_agent(&app, &base).await;

    // Auto-approve names one tool, `add_goal`. Tracking an application is not
    // additive enough to slip through it, so it still pauses.
    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "track this role", "autoApprove": true}),
    )
    .await;
    assert_eq!(res.body["status"], json!("waiting"), "{}", res.raw);

    let run_id = res.body["id"].as_str().unwrap().to_string();
    let steps = get(&app, &format!("/agent/runs/{run_id}/steps")).await;
    let index = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, s)| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write")
        .0;
    let approved = post(
        &app,
        &format!("/agent/runs/{run_id}/approve"),
        json!({"decisions": [{"index": index, "allow": true}]}),
    )
    .await;
    assert_eq!(approved.body["status"], json!("done"), "{}", approved.raw);

    let apps = get(&app, "/applications").await;
    let rows = apps.body.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{}", apps.raw);
    assert_eq!(rows[0]["company"], json!(company));
    assert_eq!(rows[0]["role"], json!(title));
    assert_eq!(rows[0]["status"], json!("applied"));
}

#[tokio::test]
async fn the_agent_can_move_an_application_forward() {
    let (app, _pool) = setup().await;
    let created = post(
        &app,
        "/applications",
        json!({"company": "Acme Labs", "role": "Backend Intern"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    let id = created.body["id"].as_str().unwrap().to_string();

    let (base, _) = stub_agent_server(
        "set_application_status",
        json!({"id": id, "status": "applied"}),
    )
    .await;
    configure_agent(&app, &base).await;
    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "I applied", "autoApprove": true}),
    )
    .await;
    assert_eq!(res.body["status"], json!("waiting"), "{}", res.raw);

    let run_id = res.body["id"].as_str().unwrap().to_string();
    let steps = get(&app, &format!("/agent/runs/{run_id}/steps")).await;
    let index = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, s)| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write")
        .0;
    let approved = post(
        &app,
        &format!("/agent/runs/{run_id}/approve"),
        json!({"decisions": [{"index": index, "allow": true}]}),
    )
    .await;
    assert_eq!(approved.body["status"], json!("done"), "{}", approved.raw);

    let apps = get(&app, "/applications").await;
    let row = apps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == json!(id))
        .expect("the application");
    assert_eq!(row["status"], json!("applied"), "{}", apps.raw);
}

#[tokio::test]
async fn saving_an_applied_opportunity_is_an_error_and_changes_nothing() {
    let (app, pool) = setup().await;
    let (opportunity, _, _) =
        seed_opportunity(&pool, career_os_core::enums::OpportunityStatus::Applied).await;
    let (base, _) =
        stub_agent_server("save_opportunity", json!({"id": opportunity.to_string()})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "save it", "autoApprove": true}),
    )
    .await;
    assert_eq!(res.body["status"], json!("waiting"), "{}", res.raw);

    let run_id = res.body["id"].as_str().unwrap().to_string();
    let steps = get(&app, &format!("/agent/runs/{run_id}/steps")).await;
    let index = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, s)| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write")
        .0;
    let approved = post(
        &app,
        &format!("/agent/runs/{run_id}/approve"),
        json!({"decisions": [{"index": index, "allow": true}]}),
    )
    .await;
    assert_eq!(approved.body["status"], json!("done"), "{}", approved.raw);

    let steps = get(&app, &format!("/agent/runs/{run_id}/steps")).await;
    let tool = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == json!("tool"))
        .expect("a tool step");
    assert_eq!(tool["status"], json!("error"), "{}", steps.raw);

    let stored: String = sqlx::query_scalar("SELECT status FROM opportunities WHERE id = ?")
        .bind(opportunity.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "applied");
}

#[tokio::test]
async fn the_agent_reads_activity_and_reminders_without_approval() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server("recent_activity", json!({"days": 7})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "what did I do?"}),
    )
    .await;
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    let steps = get(
        &app,
        &format!("/agent/runs/{}/steps", res.body["id"].as_str().unwrap()),
    )
    .await;
    let tool = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == json!("tool"))
        .expect("a tool step");
    assert_eq!(tool["status"], json!("done"), "{}", steps.raw);
    assert!(tool["result"]["items"].is_array(), "{}", tool);
    assert!(tool["result"]["streak"]["longest"].is_number(), "{}", tool);
}

async fn stub_capturing_server() -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let app = Router::new()
        .route(
            "/v1/models",
            axum::routing::get(|| async { Json(json!({"data": [{"id": "stub-1"}]})) }),
        )
        .route(
            "/v1/chat/completions",
            axum::routing::post(move |Json(body): Json<serde_json::Value>| {
                let sink = sink.clone();
                async move {
                    sink.lock().unwrap().push(body);
                    Json(json!({
                        "model": "stub-1",
                        "choices": [{"message": {"role": "assistant", "content": "Noted."}}],
                    }))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}/v1"), seen)
}

#[tokio::test]
async fn memories_can_be_added_listed_and_forgotten() {
    let (app, _pool) = setup().await;

    let created = post(
        &app,
        "/agent/memories",
        json!({"kind": "preference", "content": "Prefers remote roles"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);
    assert_eq!(created.body["kind"], json!("preference"));
    assert_eq!(created.body["content"], json!("Prefers remote roles"));

    let duplicate = post(
        &app,
        "/agent/memories",
        json!({"kind": "fact", "content": "Prefers remote roles"}),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::OK, "{}", duplicate.raw);
    assert_eq!(duplicate.body["kind"], json!("preference"));

    let listed = get(&app, "/agent/memories").await;
    assert_eq!(listed.body["count"], json!(1), "{}", listed.raw);

    let id = created.body["id"].as_str().unwrap();
    let removed = send_json(&app, "DELETE", &format!("/agent/memories/{id}"), json!({})).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.raw);

    let listed = get(&app, "/agent/memories").await;
    assert_eq!(listed.body["count"], json!(0), "{}", listed.raw);

    let invalid = post(
        &app,
        "/agent/memories",
        json!({"kind": "gossip", "content": "nope"}),
    )
    .await;
    assert_eq!(
        invalid.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        invalid.raw
    );
}

#[tokio::test]
async fn the_agent_can_save_a_memory_automatically() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "remember",
        json!({"kind": "preference", "content": "Prefers remote roles"}),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "remember that I prefer remote roles"}),
    )
    .await;
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);
    let id = res.body["id"].as_str().unwrap().to_string();

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    assert!(steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["kind"] == json!("tool")
            && s["name"] == json!("remember")
            && s["status"] == json!("done")));

    let after = get(&app, "/agent/memories").await;
    assert_eq!(after.body["count"], json!(1), "{}", after.raw);
    assert_eq!(
        after.body["items"][0]["content"],
        json!("Prefers remote roles")
    );
}

#[tokio::test]
async fn the_agent_can_set_a_reminder_after_approval() {
    let (app, _pool) = setup().await;
    let (base, _) = stub_agent_server(
        "add_reminder",
        json!({
            "targetType": "habit",
            "targetId": "study",
            "dueAt": "2026-10-25T09:00:00Z",
            "channel": "in_app"
        }),
    )
    .await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "remind me to study"}),
    )
    .await;
    assert_eq!(res.body["status"], json!("waiting"), "{}", res.raw);
    let id = res.body["id"].as_str().unwrap().to_string();

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let index = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .position(|s| s["kind"] == json!("tool") && s["status"] == json!("proposed"))
        .expect("a proposed write");

    let approved = post(
        &app,
        &format!("/agent/runs/{id}/approve"),
        json!({"decisions": [{"index": index, "allow": true}]}),
    )
    .await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.raw);

    let reminders = get(&app, "/reminders").await;
    let rows = reminders.body.as_array().unwrap();
    assert_eq!(rows.len(), 1, "{}", reminders.raw);
    assert_eq!(rows[0]["targetId"], json!("study"));
    assert_eq!(rows[0]["channel"], json!("in_app"));

    let steps = get(&app, &format!("/agent/runs/{id}/steps")).await;
    let done = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == json!("tool") && s["status"] == json!("done"))
        .expect("a done step");
    assert_eq!(done["result"]["created"], json!(true));
}

#[tokio::test]
async fn saved_memories_reach_the_next_system_prompt() {
    let (app, _pool) = setup().await;
    let created = post(
        &app,
        "/agent/memories",
        json!({"kind": "preference", "content": "Prefers remote roles"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);

    let (base, seen) = stub_capturing_server().await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "find me roles"}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.raw);

    let bodies = seen.lock().unwrap();
    let system = bodies
        .first()
        .and_then(|b| b["messages"].as_array())
        .and_then(|m| m.first())
        .and_then(|m| m["content"].as_str())
        .expect("a captured system prompt");
    assert!(system.contains("Prefers remote roles"), "{system}");
}

#[tokio::test]
async fn the_agent_can_recall_a_memory_without_approval() {
    let (app, _pool) = setup().await;
    let created = post(
        &app,
        "/agent/memories",
        json!({"kind": "preference", "content": "Prefers remote roles"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.raw);

    let (base, _) = stub_agent_server("recall_memory", json!({"query": "remote"})).await;
    configure_agent(&app, &base).await;

    let res = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "what do you remember about my preferences?"}),
    )
    .await;
    assert_eq!(res.body["status"], json!("done"), "{}", res.raw);

    let steps = get(
        &app,
        &format!("/agent/runs/{}/steps", res.body["id"].as_str().unwrap()),
    )
    .await;
    let tool = steps
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == json!("tool") && s["name"] == json!("recall_memory"))
        .expect("a recall step");
    assert_eq!(tool["status"], json!("done"), "{}", steps.raw);
    assert_eq!(
        tool["result"]["items"][0]["content"],
        json!("Prefers remote roles"),
        "{}",
        steps.raw
    );
}

#[tokio::test]
async fn runs_are_saved_in_named_sessions_and_a_new_task_starts_another() {
    let (app, _pool) = setup().await;
    let base = stub_server("all done").await;
    configure_stub(&app, &base).await;

    let first = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "Plan my backend week"}),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.raw);
    let session_id = first.body["sessionId"]
        .as_str()
        .expect("the run must name its session")
        .to_string();

    let sessions = get(&app, "/agent/sessions").await;
    assert_eq!(sessions.status, StatusCode::OK, "{}", sessions.raw);
    assert_eq!(sessions.body["count"], json!(1), "{}", sessions.raw);
    assert_eq!(
        sessions.body["items"][0]["title"],
        json!("Plan my backend week"),
        "the title comes from the first message"
    );
    assert_eq!(sessions.body["items"][0]["runCount"], json!(1));

    let continued = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "Add a Rust milestone", "sessionId": session_id}),
    )
    .await;
    assert_eq!(continued.status, StatusCode::OK, "{}", continued.raw);
    assert_eq!(continued.body["sessionId"], json!(session_id));

    let detail = get(&app, &format!("/agent/sessions/{session_id}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.raw);
    assert_eq!(detail.body["runs"].as_array().unwrap().len(), 2);

    let second = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "Review my resume"}),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.raw);
    assert_ne!(second.body["sessionId"], json!(session_id));

    let sessions = get(&app, "/agent/sessions").await;
    assert_eq!(sessions.body["count"], json!(2), "{}", sessions.raw);
}

#[tokio::test]
async fn a_session_can_be_renamed_and_deleted_with_its_runs() {
    let (app, _pool) = setup().await;
    let base = stub_server("all done").await;
    configure_stub(&app, &base).await;

    let started = post(
        &app,
        "/agent/copilot/run",
        json!({"message": "First title"}),
    )
    .await;
    let session_id = started.body["sessionId"].as_str().unwrap().to_string();
    let run_id = started.body["id"].as_str().unwrap().to_string();

    let renamed = send_json(
        &app,
        "PATCH",
        &format!("/agent/sessions/{session_id}"),
        json!({"title": "Interview prep"}),
    )
    .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.raw);
    assert_eq!(renamed.body["title"], json!("Interview prep"));

    let deleted = send(
        &app,
        axum::http::Request::delete(format!("/agent/sessions/{session_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.raw);

    assert_eq!(
        get(&app, &format!("/agent/sessions/{session_id}"))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, &format!("/agent/runs/{run_id}")).await.status,
        StatusCode::NOT_FOUND,
        "deleting a session must not leave an orphan run"
    );
}

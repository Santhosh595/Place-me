//! HTTP contract tests for the trust engine.
//!
//! Separate from `http.rs` because the trust route is the only POST in the API
//! that reaches the network, and these tests are about the boundary rather than
//! about the rule logic (which lives in `crates/trust/tests/`).
//!
//! The critical property tested here is that **no URL a caller supplies can make
//! the server fetch a private address**. These run against an in-memory DB with no
//! network access available, so a successful block is unambiguous.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use career_os_api::{router, AppState};
use career_os_core::config::Config;

async fn app() -> axum::Router {
    let state = AppState::new(
        Arc::new(Config::default()),
        career_os_db::pool::open_in_memory()
            .await
            .expect("in-memory db"),
    );
    router(state)
}

async fn post_json(
    app: &axum::Router,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let req = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let mut req = req;
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [127, 0, 0, 1],
            4000,
        ))));
    let resp = app
        .clone()
        .oneshot(req)
        .await
        .expect("router should not fail");
    let status = resp.status();
    let bytes = resp.into_body().collect().await.expect("body").to_bytes();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, parsed)
}

#[tokio::test]
async fn analyze_returns_the_documented_shape() {
    let app = app().await;
    let (status, body) = post_json(
        &app,
        "/api/trust/analyze",
        serde_json::json!({
            "message": "Congratulations! You have been selected. Pay the registration fee of Rs 2500.",
            "company": "Acme Corp"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "body was {body}");
    // Every field the frontend contract requires.
    for field in ["verdict", "score", "reasons", "explanation", "checkedAt"] {
        assert!(body.get(field).is_some(), "missing {field} in {body}");
    }
    // fee (45) + selected-without-process (15) = 60, which is `suspicious` under
    // config::verdict::SCAM = 70. Asserting `scam` here would be asserting a
    // different weight policy than the one in config.rs.
    assert_eq!(body["verdict"], "suspicious");
    let score = body["score"].as_u64().expect("score is a number");
    assert_eq!(score, 60, "score should equal the sum of the fired weights");
    assert!(score <= 100, "score {score} out of range");

    // reasons[] shape: code, weight, detail.
    let reasons = body["reasons"].as_array().expect("reasons array");
    assert!(!reasons.is_empty());
    for r in reasons {
        assert!(r["code"].is_string(), "code missing in {r}");
        assert!(r["weight"].is_number(), "weight missing in {r}");
        assert!(r["detail"].is_string(), "detail missing in {r}");
    }
    // Strongest evidence first.
    let weights: Vec<u64> = reasons
        .iter()
        .map(|r| r["weight"].as_u64().unwrap_or(0))
        .collect();
    assert!(
        weights.windows(2).all(|w| w[0] >= w[1]),
        "reasons unordered: {weights:?}"
    );
    // The fee rule should be among them.
    assert!(
        reasons.iter().any(|r| r["code"] == "fee_or_payment"),
        "{reasons:?}"
    );
}

#[tokio::test]
async fn a_clean_message_scores_zero_and_safe() {
    let app = app().await;
    let (status, body) = post_json(
        &app,
        "/api/trust/analyze",
        serde_json::json!({
            "message": "Thanks for your interest. Our team will review your resume and get back to you next week.",
            "company": "Acme Corp"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["verdict"], "safe");
    assert_eq!(body["score"], 0);
    assert!(body["explanation"]
        .as_str()
        .map(|s| !s.is_empty())
        .unwrap_or(false));
    // No URL was supplied, so domain intelligence is not applicable -- null, not empty.
    assert!(body["domain"].is_null(), "domain should be null: {body}");
    assert_eq!(body["domainIncomplete"], false);
}

#[tokio::test]
async fn both_route_paths_are_registered() {
    let app = app().await;
    let payload = serde_json::json!({ "message": "hello" });
    for path in ["/api/trust/analyze", "/trust/analyze"] {
        let (status, body) = post_json(&app, path, payload.clone()).await;
        assert_eq!(status, StatusCode::OK, "{path} returned {body}");
        assert!(body.get("verdict").is_some(), "{path} shape wrong: {body}");
    }
}

#[tokio::test]
async fn a_metadata_endpoint_url_is_refused_without_fetching() {
    let app = app().await;
    // 169.254.169.254 is the cloud instance metadata service. If the guard failed,
    // this request would either hang trying to reach it or return a domain report
    // claiming it was reachable. Either outcome is a test failure.
    let (status, body) = post_json(
        &app,
        "/api/trust/analyze",
        serde_json::json!({
            "message": "Complete your verification here.",
            "url": "http://169.254.169.254/latest/meta-data/iam/security-credentials/"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body["domain"].is_null(),
        "blocked URL must not produce a report: {body}"
    );
    assert_eq!(
        body["domainIncomplete"], true,
        "the caller must be told the domain was not checked: {body}"
    );
}

#[tokio::test]
async fn loopback_and_private_urls_are_refused() {
    let app = app().await;
    for url in [
        "http://127.0.0.1:4000/api/preferences",
        "http://localhost:8080/",
        "http://192.168.1.1/admin",
        "http://10.0.0.5/",
        "http://[::1]:9000/",
        "http://[::ffff:127.0.0.1]/",
    ] {
        let (status, body) = post_json(
            &app,
            "/api/trust/analyze",
            serde_json::json!({ "message": "verify", "url": url }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{url}");
        assert!(body["domain"].is_null(), "{url} was NOT blocked: {body}");
        assert_eq!(body["domainIncomplete"], true, "{url}");
    }
}

#[tokio::test]
async fn a_non_http_scheme_is_refused() {
    let app = app().await;
    for url in ["file:///etc/passwd", "gopher://127.0.0.1:11211/"] {
        let (_, body) = post_json(
            &app,
            "/api/trust/analyze",
            serde_json::json!({ "message": "read this", "url": url }),
        )
        .await;
        assert!(body["domain"].is_null(), "{url} was NOT blocked: {body}");
        assert_eq!(body["domainIncomplete"], true, "{url}");
    }
}

#[tokio::test]
async fn content_still_scores_when_the_url_is_blocked() {
    // The point of degrading rather than failing: a scammer supplies an
    // unfetchable URL to try to suppress the content analysis. It must not work.
    let app = app().await;
    let (_, body) = post_json(
        &app,
        "/api/trust/analyze",
        serde_json::json!({
            "message": "Pay the registration fee of Rs 9999 immediately to secure your offer.",
            "url": "http://127.0.0.1:4000/"
        }),
    )
    .await;
    // 45 points of fee evidence: `suspicious`, and critically not `safe`. The point
    // of the test is that a blocked URL does not suppress content scoring.
    assert_eq!(
        body["verdict"], "suspicious",
        "blocked URL suppressed content scoring: {body}"
    );
    assert_eq!(body["score"], 45);
    assert!(body["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["code"] == "fee_or_payment"));
}

#[tokio::test]
async fn an_empty_body_is_valid_and_safe() {
    let app = app().await;
    let (status, body) = post_json(&app, "/api/trust/analyze", serde_json::json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["score"], 0);
    assert_eq!(body["verdict"], "safe");
}

#[tokio::test]
async fn the_response_never_carries_a_uuid_display_field() {
    // Consistent with A4: ids may exist as identity fields but must never be a
    // human-facing label. The trust response has no ids at all, and this pins it.
    let app = app().await;
    let (_, body) = post_json(
        &app,
        "/api/trust/analyze",
        serde_json::json!({
            "message": "Selected! Pay the fee.",
            "company": "Acme Corp",
            "url": "https://example.com"
        }),
    )
    .await;
    let rendered = body.to_string();
    assert!(
        !rendered.contains("00000000-0000"),
        "uuid-shaped text in response: {rendered}"
    );
}

#[tokio::test]
async fn scoring_is_stable_across_repeated_calls() {
    // The 24h cache must not change the verdict. Two calls, same input.
    let app = app().await;
    let payload = serde_json::json!({
        "message": "Congratulations! You have been selected. Pay the registration fee.",
        "url": "http://127.0.0.1:4000/"
    });
    let (_, a) = post_json(&app, "/api/trust/analyze", payload.clone()).await;
    let (_, b) = post_json(&app, "/api/trust/analyze", payload).await;
    assert_eq!(a["score"], b["score"]);
    assert_eq!(a["verdict"], b["verdict"]);
    assert_eq!(a["reasons"], b["reasons"]);
    // checkedAt is expected to differ; that is the only permitted difference.
    assert_ne!(a["checkedAt"], b["checkedAt"]);
}

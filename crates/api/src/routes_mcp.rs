//! HTTP MCP endpoint (`POST /mcp` on the existing API server).
//!
//! Same tool dispatch as the stdio server (`place_me_db::mcp_tools`); this
//! module adds only what HTTP needs: bearer-token auth with its own revocable
//! token, transport status codes, and fail-closed behaviour when no token is
//! configured. The global `require_api_key` middleware exempts `/mcp` (see
//! `middleware.rs`) because web connectors hold neither an app-lock session
//! nor the API key — the exemption is safe only because this handler checks
//! its token before reading a single byte of body, and answers 503 when no
//! token is configured at all.
//!
//! `GET` is answered honestly: this server offers no SSE stream, so a client
//! opening a stream gets `405` instead of a hang. `DELETE` is `200`: the
//! endpoint is stateless, so there is no session to delete.

use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::middleware::bearer_token;
use crate::state::AppState;

/// Bodies larger than this are refused before dispatch. A tool call is a
/// JSON-RPC line; the largest legitimate one is a pasted job description.
const MAX_MCP_BODY: usize = 512 * 1024;

/// Authenticate, then dispatch one JSON-RPC line to the shared handler.
pub async fn mcp_post(State(state): State<AppState>, request: Request<Body>) -> Response {
    if let Some(rejection) = check_token(&state, &request) {
        return rejection;
    }
    let data_dir = match data_dir(&state) {
        Ok(dir) => dir,
        Err(error) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, &error),
    };
    let bytes = match axum::body::to_bytes(request.into_body(), MAX_MCP_BODY).await {
        Ok(bytes) => bytes,
        Err(error) => {
            // `to_bytes` errors on exceeding the limit as well as on IO. Both
            // are the caller's problem to fix, not a server fault to hide.
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                &format!("body unreadable or over {MAX_MCP_BODY} bytes: {error}"),
            );
        }
    };
    let line = String::from_utf8_lossy(&bytes);
    match place_me_db::mcp_tools::handle_line(&state.pool, &data_dir, &line).await {
        None => {
            // Notification: JSON-RPC says never answer one. 202 says "accepted".
            let mut response = Response::new(Body::empty());
            *response.status_mut() = StatusCode::ACCEPTED;
            response
        }
        Some(json) => {
            let mut response = Response::new(Body::from(json));
            *response.status_mut() = StatusCode::OK;
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                "application/json".parse().expect("static header value"),
            );
            response
        }
    }
}

/// No stream is offered; say so instead of hanging a client that waits for a
/// text/event-stream that will never arrive.
pub async fn mcp_get(State(state): State<AppState>, request: Request<Body>) -> Response {
    if let Some(rejection) = check_token(&state, &request) {
        return rejection;
    }
    let mut response = error_response(
        StatusCode::METHOD_NOT_ALLOWED,
        "no MCP stream is offered; POST JSON-RPC messages to /mcp instead",
    );
    response.headers_mut().insert(
        header::ALLOW,
        "POST, DELETE".parse().expect("static header value"),
    );
    response
}

/// Stateless endpoint: nothing to delete, and the token check still applies so
/// an unauthenticated probe learns nothing about whether /mcp exists.
pub async fn mcp_delete(State(state): State<AppState>, request: Request<Body>) -> Response {
    if let Some(rejection) = check_token(&state, &request) {
        return rejection;
    }
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::OK;
    response
}

/// `Some(response)` = refuse now. `None` = the presented token matches.
fn check_token(state: &AppState, request: &Request<Body>) -> Option<Response> {
    let expected = state
        .config
        .secrets
        .mcp_token
        .as_deref()
        .filter(|t| !t.trim().is_empty());
    let Some(expected) = expected else {
        // Fail closed: an unconfigured token disables the endpoint outright
        // rather than comparing against an empty string anyone could match.
        return Some(error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "MCP endpoint is disabled: set PLACE_ME_MCP_TOKEN and restart",
        ));
    };
    let presented = bearer_token(request);
    let authenticated = presented
        .as_deref()
        .is_some_and(|p| crate::middleware::constant_time_eq(p.as_bytes(), expected.as_bytes()));
    if authenticated {
        None
    } else {
        Some(error_response(
            StatusCode::UNAUTHORIZED,
            "invalid MCP token",
        ))
    }
}

fn data_dir(state: &AppState) -> Result<PathBuf, String> {
    // Same source the profile-document routes use, so /mcp reads uploads from
    // exactly where the app writes them.
    if let Some(dir) = &state.data_dir {
        return Ok(dir.clone());
    }
    state
        .config
        .resolve_data_dir()
        .map_err(|e| format!("data directory: {e}"))
}

fn error_response(status: StatusCode, message: &str) -> Response {
    // Same envelope shape the middleware's `problem` helper produces, so a
    // connector sees one error format across the API. Production shaping:
    // `detail` stays hidden and the message above is operator-written.
    let body = crate::error::ErrorEnvelope {
        error: crate::error::ErrorBody {
            code: match status {
                StatusCode::SERVICE_UNAVAILABLE => "mcp_disabled".to_string(),
                StatusCode::UNAUTHORIZED => "unauthorized".to_string(),
                StatusCode::METHOD_NOT_ALLOWED => "method_not_allowed".to_string(),
                StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large".to_string(),
                _ => "internal_error".to_string(),
            },
            message: message.to_string(),
            field: None,
            detail: None,
            retry_after_secs: None,
            request_id: "unknown".to_string(),
        },
    };
    let mut response = axum::Json(body).into_response();
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use axum::http::Request as HttpRequest;
    use tower::ServiceExt;

    use place_me_core::config::{Config, Secrets};

    async fn app_with_token(token: Option<&str>) -> axum::Router {
        let config = Config {
            secrets: Secrets {
                mcp_token: token.map(str::to_string),
                ..Default::default()
            },
            ..Config::default()
        };
        let pool = place_me_db::pool::open_in_memory()
            .await
            .expect("in-memory db");
        sqlx::migrate!("../db/migrations")
            .run(&pool)
            .await
            .expect("migrations apply");
        let dir = std::env::temp_dir().join(format!(
            "place-me-mcp-http-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let state = AppState::new(Arc::new(config), pool).with_data_dir(dir);
        crate::router::router(state)
    }

    fn post_mcp(token: Option<&str>, body: &str) -> HttpRequest<Body> {
        let mut builder = HttpRequest::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json");
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        builder.body(Body::from(body.to_string())).unwrap()
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body bytes");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[tokio::test]
    async fn mcp_without_configured_token_is_503() {
        let app = app_with_token(None).await;
        let response = app
            .oneshot(post_mcp(
                Some("anything"),
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn mcp_with_wrong_token_is_401() {
        let app = app_with_token(Some("correct-token")).await;
        let wrong = app
            .clone()
            .oneshot(post_mcp(
                Some("wrong-token"),
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        let missing = app
            .oneshot(post_mcp(
                None,
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn mcp_tools_call_with_token_returns_result() {
        let app = app_with_token(Some("correct-token")).await;
        let response = app
            .oneshot(post_mcp(
                Some("correct-token"),
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_skills","arguments":{}}}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let text = body_text(response).await;
        let value: serde_json::Value = serde_json::from_str(&text).expect("json response");
        assert_eq!(value["result"]["isError"], false);
        let inner: serde_json::Value = serde_json::from_str(
            value["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("tool payload");
        assert_eq!(inner["count"], 0);
    }

    #[tokio::test]
    async fn mcp_notification_with_token_is_202() {
        let app = app_with_token(Some("correct-token")).await;
        let response = app
            .oneshot(post_mcp(
                Some("correct-token"),
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn mcp_get_with_token_is_405() {
        let app = app_with_token(Some("correct-token")).await;
        let response = app
            .oneshot(
                HttpRequest::builder()
                    .method("GET")
                    .uri("/mcp")
                    .header("authorization", "Bearer correct-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

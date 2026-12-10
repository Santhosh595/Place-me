//! API key authentication and rate limiting (F-07, F-08).
//!
//! Both are middleware rather than per-handler checks so a new endpoint cannot
//! forget them. The alternative -- a helper each handler has to remember to call --
//! is exactly the kind of thing that works until someone adds a handler and does
//! not.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::{ErrorBody, ErrorEnvelope};
use crate::state::AppState;

/// Checks the bearer token, if one is configured.
///
/// With no `API_KEY` set, only loopback is allowed. That is deliberate: an unset
/// key means "I have not configured auth yet", and the safe reading of that is
/// "reachable only from this machine" rather than "open to the network".
pub async fn require_api_key(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    // Liveness and readiness stay open. A probe cannot hold a token, and an
    // authenticated monitor that suddenly starts reporting 401 looks exactly like a
    // server that is refusing to start.
    if is_public_path(request.uri().path()) {
        return next.run(request).await;
    }

    // /mcp enforces its own PLACE_ME_MCP_TOKEN inside the handler and fails
    // closed (503) when none is configured. Web connectors hold neither an
    // app-lock session nor API_KEY, so the global gate would lock them out —
    // and a session/API_KEY must never silently authorise MCP either.
    if request.uri().path() == "/mcp" {
        return next.run(request).await;
    }

    // A browser session set by `/auth/login` is enough on its own. This is the
    // privacy gate, not an account system: one reader, one password.
    if crate::app_lock::has_session(&state, &request) {
        if !is_safe_origin(&state, &request) || !host_is_trusted(&state, &request) {
            return problem(
                StatusCode::FORBIDDEN,
                "csrf_blocked",
                "cross-site request blocked",
            );
        }
        return next.run(request).await;
    }

    if let Some(expected) = state
        .config
        .secrets
        .api_key
        .as_deref()
        .filter(|k| !k.is_empty())
    {
        let presented = bearer_token(&request);

        let Some(presented) = presented else {
            return problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "missing bearer token",
            );
        };

        // Constant-time comparison: a short-circuiting `==` leaks the key one byte
        // at a time to anyone who can measure response latency.
        if !constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
            return problem(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "invalid bearer token",
            );
        }
        return next.run(request).await;
    }

    if crate::app_lock::is_enabled(&state) {
        return problem(
            StatusCode::UNAUTHORIZED,
            "app_locked",
            "Place Me is locked. Enter the password to continue.",
        );
    }

    // Unauthenticated mode: allow loopback only. Both the peer address and
    // the Host are checked. The peer check alone is not enough: a hostile
    // domain can resolve to 127.0.0.1 (DNS rebinding), which makes the peer
    // look local even though the browser is acting for a remote origin.
    if is_loopback(&request) && host_is_loopback(&request) {
        return next.run(request).await;
    }

    // Refusing rather than allowing, with an explanation the user can act on.
    problem(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "no API key is configured, so only loopback requests with a localhost Host are accepted; set API_KEY or bind to 127.0.0.1",
    )
}

/// Paths served without a token.
///
/// Liveness, readiness, and the app-lock status used by the shell before login.
fn is_public_path(path: &str) -> bool {
    matches!(
        path,
        "/health"
            | "/ready"
            | "/auth/status"
            | "/auth/login"
            // Google redirects the browser here after sign-in; the
            // handler consumes a single-use `state` and requires saved
            // client credentials before exchanging anything, so this
            // path carries no data and cannot be used to reach any.
            | "/settings/backup/callback"
            | "/api/settings/backup/callback"
    )
}

/// The effective (live-overridable) public origin, normalised the same way
/// boot config is. Every trust decision reads through here so the phone
/// wizard's publish/unpublish apply in this process, immediately.
fn effective_origin_normalized(state: &AppState) -> Option<String> {
    state.effective_public_origin().map(|o| {
        place_me_core::config::normalize_origin(&o).unwrap_or_else(|| o.to_ascii_lowercase())
    })
}

/// Whether the `Host` names a trusted authority: loopback, or exactly the
/// configured public origin's authority.
///
/// Checked separately from `Origin` because the two headers answer different
/// questions. `Origin` says which page is sending; `Host` says which name the
/// request was addressed to. A DNS-rebinding page controls both, which is why
/// neither is ever compared against the other — each is checked against
/// config, and config is the only thing the attacker cannot influence.
fn host_is_trusted(state: &AppState, request: &Request) -> bool {
    if host_is_loopback(request) {
        return true;
    }
    let Some(public) = effective_origin_normalized(state) else {
        return false;
    };
    let Some(public_authority) = public
        .split_once("://")
        .map(|(_, authority)| authority.to_ascii_lowercase())
    else {
        return false;
    };
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| h.trim().to_ascii_lowercase())
        .or_else(|| {
            request
                .uri()
                .authority()
                .map(|a| a.as_str().to_ascii_lowercase())
        });
    match host {
        Some(h) => normalize_authority(&h, &public) == Some(public_authority),
        None => false,
    }
}

/// Drops a default port from an authority so `host` and `host:443` compare
/// equal against an https public origin.
fn normalize_authority(authority: &str, origin: &str) -> Option<String> {
    let default_port = if origin.starts_with("https://") {
        ":443"
    } else {
        ":80"
    };
    Some(authority.trim_end_matches(default_port).to_string())
}

/// Compares two byte slices without an early exit.
///
/// Length is compared first, which is not a secret: a key of the wrong length is
/// rejected outright and the length of a key the caller already holds is not
/// information they lack.
pub fn is_safe_origin(state: &AppState, request: &Request) -> bool {
    let method = request.method();
    if method == axum::http::Method::GET
        || method == axum::http::Method::HEAD
        || method == axum::http::Method::OPTIONS
    {
        return true;
    }
    if let Some(site) = request
        .headers()
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
    {
        if site != "same-origin" && site != "same-site" && site != "none" {
            return false;
        }
    }
    if let Some(origin) = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        let origin = origin.trim();
        if origin == "null" {
            return false;
        }
        // The Origin is checked against config, never against the request's
        // own Host header: a DNS-rebinding page sets both, so comparing them
        // to each other proves nothing — that comparison is exactly what this
        // allowlist replaced.
        //
        // Trusted: (a) the configured public origin, exactly; (b) any loopback
        // origin, any port, so local dev on a dynamic port keeps working.
        // Loopback is safe to accept here because a browser page on a remote
        // origin cannot produce a loopback `Origin` — the browser stamps the
        // header itself from the page's actual origin.
        if let Some(public) = effective_origin_normalized(state) {
            if place_me_core::config::normalize_origin(origin).as_deref() == Some(public.as_str()) {
                return true;
            }
        }
        let parsed = match origin.parse::<axum::http::uri::Uri>() {
            Ok(u) => u,
            Err(_) => return false,
        };
        let origin_host = parsed.host().unwrap_or("").to_ascii_lowercase();
        if origin_host.is_empty() {
            return false;
        }
        let is_loopback_origin = origin_host == "localhost"
            || origin_host
                .parse::<std::net::IpAddr>()
                .map(|ip| ip.is_loopback())
                .unwrap_or(false);
        if !is_loopback_origin {
            return false;
        }
        return true;
    }
    true
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }

    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// The token from `Authorization: Bearer ...`.
pub(crate) fn bearer_token(request: &Request) -> Option<String> {
    let value = request
        .headers()
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?;

    let (scheme, token) = value.split_once(' ')?;
    // Case-insensitive, per RFC 7235: `bearer` and `Bearer` are both valid.
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }

    let token = token.trim();
    (!token.is_empty()).then(|| token.to_string())
}

/// Whether the request came from this machine.
///
/// `x-forwarded-for` is deliberately ignored: it is client-controlled, so trusting
/// it would let anyone bypass the check by setting a header.
fn is_loopback(request: &Request) -> bool {
    // Without a peer address there is nothing to check, so the safe answer is no.
    request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().is_loopback())
        .unwrap_or(false)
}

/// Whether the request's `Host` (or HTTP/2 authority) names this machine.
///
/// A missing Host is allowed: HTTP/1.1 browsers always send one, and a request
/// without it is not the DNS-rebinding case. When a Host is present, only
/// `localhost` or a loopback IP literal is accepted. A hostname like
/// `127.0.0.1.example.com` is not, even though it may resolve to loopback.
fn host_is_loopback(request: &Request) -> bool {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| request.uri().host());
    let Some(host) = host else {
        return true;
    };
    let authority = match host.parse::<axum::http::uri::Authority>() {
        Ok(authority) => authority,
        Err(_) => return false,
    };
    let name = authority
        .host()
        .trim_start_matches('[')
        .trim_end_matches(']');
    name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// A token bucket per client address.
struct Bucket {
    tokens: f64,
    last: std::time::Instant,
}

#[derive(Default)]
pub struct Limiters {
    buckets: Mutex<std::collections::HashMap<String, Bucket>>,
    /// Requests refused, for `/metrics`.
    refused: AtomicU64,
}

/// Fixed-window rate limiter.
///
/// A token bucket rather than a fixed window: a fixed window lets a client send
/// twice the limit across a window boundary, which is exactly the burst a limit is
/// meant to prevent.
pub async fn rate_limit(State(state): State<AppState>, request: Request, next: Next) -> Response {
    // Read through the `Arc` rather than moving the config out: the state is
    // borrowed, not owned.
    let per_second = state.config.rate_limit.requests_per_second;
    if per_second <= 0.0 {
        // Explicitly disabled by setting the rate to zero.
        return next.run(request).await;
    }

    // `burst` is the bucket size, so a client may spend `burst` immediately and
    // then refill at `requests_per_second`.
    let capacity = f64::from(state.config.rate_limit.burst.max(1));

    let key = client_key(&request);

    {
        let mut buckets = state
            .limiters
            .buckets
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();

        let bucket = buckets.entry(key).or_insert_with(|| Bucket {
            // Starts full so the first burst is not delayed.
            tokens: capacity,
            last: now,
        });

        // Refilled for the time elapsed, capped at the burst so an idle client cannot
        // bank an unbounded allowance.
        let elapsed = now.duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * per_second).min(capacity);
        bucket.last = now;

        if bucket.tokens < 1.0 {
            let retry_after = ((1.0 - bucket.tokens) / per_second).ceil().max(1.0) as u64;
            state.limiters.refused.fetch_add(1, Ordering::Relaxed);
            drop(buckets);

            let mut response = problem(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "too many requests",
            );
            if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
            return response;
        }

        bucket.tokens -= 1.0;
    }

    next.run(request).await
}

/// Identifies the client for limiting purposes.
///
/// Prefers the peer address over any header: `x-forwarded-for` is client-controlled
/// and keying on it would let a caller reset their own limit by varying it.
fn client_key(request: &Request) -> String {
    request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Builds a fresh limiter set.
///
/// A function rather than `Default::default()` at the call site so the struct stays
/// private: exposing it would let callers reach into the bucket map.
pub fn new_limiters() -> Limiters {
    Limiters::default()
}

/// A JSON problem response in the unified error shape.
fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    let body = ErrorEnvelope {
        error: ErrorBody {
            code: code.to_string(),
            message: message.to_string(),
            field: None,
            detail: None,
            retry_after_secs: (status == StatusCode::TOO_MANY_REQUESTS).then_some(1),
            // Middleware runs before the request-id layer stamps the header, so
            // there is no id to echo yet. "unknown" matches what the fallback uses,
            // and the id appears on the next response through the header.
            request_id: "unknown".to_string(),
        },
    };

    (status, axum::Json(body)).into_response()
}

/// How many requests have been refused, for `/metrics`.
pub fn refused(state: &AppState) -> u64 {
    state.limiters.refused.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_the_login_shell_are_public() {
        assert!(is_public_path("/health"));
        assert!(is_public_path("/ready"));
        assert!(is_public_path("/auth/status"));
        assert!(is_public_path("/auth/login"));
        assert!(!is_public_path("/applications"));
    }

    async fn state_with_public_origin(origin: Option<&str>) -> AppState {
        let config = place_me_core::config::Config {
            public_origin: origin.map(str::to_string),
            ..place_me_core::config::Config::default()
        };
        AppState::new(
            std::sync::Arc::new(config),
            place_me_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        )
    }

    fn post_with(origin: Option<&str>, host: Option<&str>) -> Request {
        let mut builder = Request::builder().method("POST").uri("/");
        if let Some(o) = origin {
            builder = builder.header(header::ORIGIN, o);
        }
        if let Some(h) = host {
            builder = builder.header(header::HOST, h);
        }
        builder.body(axum::body::Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn safe_methods_pass_csrf_check_without_origin() {
        let state = state_with_public_origin(None).await;
        let req = Request::builder()
            .method("GET")
            .uri("/")
            .body(axum::body::Body::empty())
            .unwrap();
        assert!(is_safe_origin(&state, &req));
    }

    #[tokio::test]
    async fn cross_site_post_is_blocked() {
        let state = state_with_public_origin(None).await;
        let req = Request::builder()
            .method("POST")
            .uri("/")
            .header("sec-fetch-site", "cross-site")
            .body(axum::body::Body::empty())
            .unwrap();
        assert!(!is_safe_origin(&state, &req));
    }

    #[tokio::test]
    async fn only_the_configured_origin_and_loopback_pass_csrf() {
        let local = state_with_public_origin(None).await;
        assert!(is_safe_origin(
            &local,
            &post_with(Some("http://localhost:3123"), Some("localhost:3123"))
        ));
        assert!(!is_safe_origin(
            &local,
            &post_with(Some("https://evil.example"), Some("evil.example"))
        ));

        let remote = state_with_public_origin(Some("https://pc.example.ts.net")).await;
        // The configured phone origin passes, with or without a default port.
        assert!(is_safe_origin(
            &remote,
            &post_with(Some("https://pc.example.ts.net"), Some("pc.example.ts.net"))
        ));
        assert!(is_safe_origin(
            &remote,
            &post_with(
                Some("https://pc.example.ts.net:443"),
                Some("pc.example.ts.net")
            )
        ));
        // A rebinding page whose Origin matches its own (spoofed) Host still
        // fails: both headers are attacker-controlled, only config counts.
        assert!(!is_safe_origin(
            &remote,
            &post_with(Some("https://evil.example"), Some("evil.example"))
        ));
        // The right host with the wrong scheme is a different origin.
        assert!(!is_safe_origin(
            &remote,
            &post_with(Some("http://pc.example.ts.net"), Some("pc.example.ts.net"))
        ));
        // Loopback stays allowed alongside the public origin.
        assert!(is_safe_origin(
            &remote,
            &post_with(Some("http://127.0.0.1:3000"), Some("127.0.0.1:3000"))
        ));
    }

    #[tokio::test]
    async fn host_trust_is_allowlist_based_not_self_consistent() {
        let remote = state_with_public_origin(Some("https://pc.example.ts.net")).await;
        assert!(host_is_trusted(
            &remote,
            &post_with(None, Some("pc.example.ts.net"))
        ));
        assert!(host_is_trusted(
            &remote,
            &post_with(None, Some("pc.example.ts.net:443"))
        ));
        assert!(host_is_trusted(
            &remote,
            &post_with(None, Some("localhost:3000"))
        ));
        assert!(!host_is_trusted(
            &remote,
            &post_with(None, Some("evil.example"))
        ));
        // A subdomain is not the configured authority.
        assert!(!host_is_trusted(
            &remote,
            &post_with(None, Some("sub.pc.example.ts.net"))
        ));

        let local = state_with_public_origin(None).await;
        assert!(!host_is_trusted(
            &local,
            &post_with(None, Some("pc.example.ts.net"))
        ));
    }

    fn host_request(host: Option<&str>) -> Request {
        let mut builder = Request::builder().uri("/");
        if let Some(host) = host {
            builder = builder.header(header::HOST, host);
        }
        builder.body(axum::body::Body::empty()).expect("request")
    }

    #[test]
    fn only_local_hosts_are_accepted() {
        assert!(host_is_loopback(&host_request(None)));
        assert!(host_is_loopback(&host_request(Some("localhost"))));
        assert!(host_is_loopback(&host_request(Some("localhost:4000"))));
        assert!(host_is_loopback(&host_request(Some("127.0.0.1:4000"))));
        assert!(host_is_loopback(&host_request(Some("[::1]:4000"))));
        assert!(!host_is_loopback(&host_request(Some("evil.example"))));
        assert!(!host_is_loopback(&host_request(Some(
            "127.0.0.1.evil.example"
        ))));
        assert!(!host_is_loopback(&host_request(Some("192.168.1.10:4000"))));
    }

    #[test]
    fn a_correct_token_is_accepted() {
        assert!(constant_time_eq(b"secret", b"secret"));
    }

    #[test]
    fn a_wrong_token_is_rejected() {
        assert!(!constant_time_eq(b"secret", b"secrat"));
        assert!(!constant_time_eq(b"secret", b"Secret"));
    }

    #[test]
    fn a_different_length_is_rejected() {
        assert!(!constant_time_eq(b"secret", b"secret2"));
        assert!(!constant_time_eq(b"", b"secret"));
    }

    #[test]
    fn the_bearer_scheme_is_case_insensitive() {
        // RFC 7235: the scheme is a case-insensitive token.
        let build = |v: &str| {
            Request::builder()
                .uri("/")
                .header(header::AUTHORIZATION, v)
                .body(axum::body::Body::empty())
                .expect("request")
        };

        assert_eq!(bearer_token(&build("Bearer abc")), Some("abc".into()));
        assert_eq!(bearer_token(&build("bearer abc")), Some("abc".into()));
        assert_eq!(bearer_token(&build("BEARER abc")), Some("abc".into()));
        // Extra whitespace around the token is tolerated.
        assert_eq!(bearer_token(&build("Bearer   abc  ")), Some("abc".into()));
    }

    #[test]
    fn a_missing_or_malformed_header_yields_no_token() {
        let plain = Request::builder()
            .uri("/")
            .body(axum::body::Body::empty())
            .expect("request");
        assert_eq!(bearer_token(&plain), None);

        let basic = Request::builder()
            .uri("/")
            .header(header::AUTHORIZATION, "Basic dXNlcjpwYXNz")
            .body(axum::body::Body::empty())
            .expect("request");
        assert_eq!(bearer_token(&basic), None);

        let empty = Request::builder()
            .uri("/")
            .header(header::AUTHORIZATION, "Bearer ")
            .body(axum::body::Body::empty())
            .expect("request");
        assert_eq!(bearer_token(&empty), None);
    }
}

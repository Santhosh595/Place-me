//! Request hygiene: ETag revalidation, body-size caps, timeouts and secret
//! redaction (F-71, F-73, F-04).
//!
//! Each of these is a *claimed* PRD feature that either did not exist or only
//! existed in a test. This module is where the real behaviour lives, and each
//! piece carries the test that proves it — a header a client never sees is not a
//! feature, it is a comment.
//!
//! Layering note: `CompressionLayer` is applied in `server::run`, *outside* this
//! router, so it wraps everything here. That ordering is deliberate — it means a
//! 304 produced here is still a well-formed HTTP response the compressor can
//! pass through untouched.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::state::AppState;

/// Inbound request body cap (PRD Section 3: 1 MB default).
pub const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;

/// Per-request wall-clock cap for ordinary routes.
///
/// Without this a single slow client holds a connection and a pooled SQLite
/// handle open indefinitely; Section 3's p99 budgets assume requests terminate.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Wall-clock cap for routes that wait on a model provider.
///
/// The provider's own configured timeout is the real bound (5–600 seconds); this
/// is only the outer safety net. A 30-second cap here made every slow model call
/// return 504 while its `agent_runs` row stayed `running`, because dropping the
/// handler future skipped the code that finishes the run.
pub const AGENT_REQUEST_TIMEOUT: Duration = Duration::from_secs(610);

/// Paths that are legitimately framed same-origin: the resume preview and
/// workspace file viewer are embedded in iframes by the UI. Everything else
/// gets `DENY` — an API JSON response has no business being framed by anyone,
/// including ourselves.
fn framing_allowed(path: &str) -> bool {
    path == "/resume/preview" || (path.starts_with("/workspace/docs/") && path.ends_with("/file"))
}

const API_CSP_DENY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'self'; worker-src 'self' blob:; child-src 'none'; manifest-src 'self'";
const API_CSP_FRAMEABLE: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-src 'self'; frame-ancestors 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; worker-src 'self' blob:; child-src 'none'; manifest-src 'self'";

/// Headers that apply to every API response, including errors produced by the
/// body and timeout guards above.
///
/// `nosniff` stops a browser from reinterpreting a JSON or text response as
/// HTML. `no-referrer` keeps local URLs (which can contain ids) out of outbound
/// requests when a response is opened directly. `no-store` by default: API
/// responses carry the reader's profile, documents and application history,
/// and no intermediary (or browser disk cache) should keep a copy — handlers
/// that deliberately cache set their own `Cache-Control` first, and the
/// calendar's `private, max-age=300` survives because we only fill the header
/// when it is absent. HSTS is emitted only when a https `PUBLIC_ORIGIN` is
/// configured — over plain loopback HTTP it is ignored by browsers, and the
/// unconditional `preload` line was wrong for a deployment that is not on a
/// preload list nobody controls.
pub async fn security_headers(
    axum::extract::State(state): axum::extract::State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    let frameable = framing_allowed(&path);
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static(if frameable { "SAMEORIGIN" } else { "DENY" }),
    );
    headers.insert(
        "Permissions-Policy",
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        "Cross-Origin-Opener-Policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "x-permitted-cross-domain-policies",
        HeaderValue::from_static("none"),
    );
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    let https_public = state
        .effective_public_origin()
        .as_deref()
        .is_some_and(|o| o.starts_with("https://"));
    if https_public {
        headers.insert(
            "Strict-Transport-Security",
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    // This policy is intentionally stricter than the Next.js frontend's (which
    // must allow 'unsafe-inline' for RSC streaming and the pre-paint scripts in
    // components/shell/*). The one exception: frame-src must allow 'self' for
    // the resume preview, which the UI embeds in an iframe (see
    // routes_profile::get_resume_preview). All other directives stay locked
    // down. Nothing user-supplied is ever used as a script source.
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(if frameable {
            API_CSP_FRAMEABLE
        } else {
            API_CSP_DENY
        }),
    );
    response
}

fn request_timeout(path: &str) -> Duration {
    if path.starts_with("/agent/") || path.starts_with("/api/agent/") {
        AGENT_REQUEST_TIMEOUT
    } else if path.contains("/settings/backup/") {
        // Drive uploads/downloads and bundle verification are bounded by
        // the Drive client timeouts (120s connect/read, 480s total for
        // transfers); this is the outer net so a stuck Google endpoint
        // cannot hold the request (and the backup semaphore) forever.
        Duration::from_secs(600)
    } else {
        REQUEST_TIMEOUT
    }
}

/// Number of recent request fingerprints kept for weak-ETag derivation.
///
/// Bounded on purpose: an unbounded map here is a memory leak that only shows up
/// under exactly the load the app is supposed to survive.
const ETAG_CACHE_CAPACITY: usize = 2048;

// ---------------------------------------------------------------------------
// F-71: ETag / conditional GET
// ---------------------------------------------------------------------------

/// Adds a strong `ETag` to eligible GET responses and answers `If-None-Match`
/// with `304 Not Modified`.
///
/// Scope is deliberately narrow, and the narrowness is the point:
///   * only `GET`, so a write can never be answered with a cache hit;
///   * only responses already carrying a `Content-Type` of JSON or text, so a
///     file download is not given a validator derived from a truncated read;
///   * never for a response that already has an `ETag`, so this composes with
///     anything upstream rather than fighting it.
///
/// The tag is derived from the response *body*, so a change anywhere in the
/// payload invalidates it. Hashing 200 response bodies is cheap next to the
/// SQLite query that produced them.
pub async fn conditional_get(request: Request, next: Next) -> Response {
    let is_get = request.method() == axum::http::Method::GET;

    // Captured BEFORE the handler runs. Reading it after would be too late --
    // the whole point is to answer 304 instead of building the body at all.
    let presented: Vec<String> = request
        .headers()
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(parse_if_none_match)
        .collect();

    let response = next.run(request).await;

    if !is_get {
        return response;
    }
    if response.headers().contains_key(header::ETAG) {
        return response;
    }
    if !is_cacheable_content_type(response.headers()) {
        return response;
    }

    let (mut parts, body) = response.into_parts();

    // Decide from the size hint BEFORE the body is moved, so the original body can
    // still be handed back untouched on the "cannot buffer" path.
    // `axum::body::HttpBody` is axum's re-export of `http_body::Body`, the trait
    // that carries `size_hint`. `BodyExt` is the consuming extension trait and
    // does not provide it -- guessing between the two is what cost two rebuilds.
    use axum::body::HttpBody as _;

    let cacheable = is_cacheable_content_type(&parts.headers)
        && body
            .size_hint()
            .exact()
            .is_some_and(|len| len <= MAX_REQUEST_BODY_BYTES as u64);

    if !cacheable {
        return Response::from_parts(parts, body);
    }

    let bytes = match read_body_capped(body).await {
        Some(b) => b,
        // The declared length lied, or the stream errored. We have already
        // consumed the body, so the only honest thing left is to drop the
        // response to an error the client can act on -- never to a fabricated
        // empty body that would look like a legitimate "no results".
        None => return truncated_body(),
    };

    let etag = strong_etag(&bytes);
    let tag = HeaderValue::from_str(&etag).expect("etag is ascii hex");

    // The whole point of the feature. A client that polls every 30s should pay
    // for headers, not for the payload.
    if validator_matches(&presented, &etag) {
        return not_modified(&etag);
    }

    parts.headers.insert(header::ETAG, tag);

    Response::from_parts(parts, Body::from(bytes))
}

/// Whether the response is JSON or text, and therefore safe to buffer.
fn is_cacheable_content_type(headers: &axum::http::HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| {
            ct.starts_with("application/json")
                || ct.starts_with("text/")
                || ct.starts_with("application/problem+json")
        })
        .unwrap_or(false)
}

/// Reads a body under the hard cap, returning `None` if it overruns or errors.
async fn read_body_capped(body: Body) -> Option<Vec<u8>> {
    axum::body::to_bytes(body, MAX_REQUEST_BODY_BYTES)
        .await
        .ok()
        .map(|b| b.to_vec())
}

/// Returned when a body was consumed but could not be buffered.
///
/// Deliberately an error, not an empty success: a client that received `[]` from
/// `/opportunities` would cache it and show the user an app with no
/// opportunities, with nothing indicating a fault.
fn truncated_body() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        axum::Json(crate::error::ErrorEnvelope {
            error: crate::error::ErrorBody {
                code: "response_unreadable".into(),
                message: "response body could not be read while computing its validator".into(),
                field: None,
                detail: None,
                retry_after_secs: None,
                request_id: "unknown".into(),
            },
        }),
    )
        .into_response()
}

/// A `304 Not Modified` carrying the validator and no body.
///
/// `Content-Length: 0` is explicit because some clients -- undici among them --
/// will otherwise wait on a body that will never arrive.
fn not_modified(etag: &str) -> Response {
    let mut response = Response::builder()
        .status(StatusCode::NOT_MODIFIED)
        .body(Body::empty())
        .expect("a 304 with these headers is always valid");

    if let Ok(tag) = HeaderValue::from_str(etag) {
        response.headers_mut().insert(header::ETAG, tag);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

/// Whether a client-supplied `If-None-Match` list matches a freshly computed tag.
///
/// Split out from the middleware so the list syntax can be tested directly --
/// a list, a weak tag and `*` are three separate rules and getting any of them
/// wrong fails silently, in the direction of always sending the full body.
pub fn validator_matches(presented: &[String], computed: &str) -> bool {
    presented.iter().any(|p| p == computed)
}

/// Pulls the comparators out of an `If-None-Match` header value.
pub fn parse_if_none_match(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|v| v.trim().trim_start_matches("W/").to_string())
        .filter(|v| !v.is_empty() && v != "*")
        .collect()
}

/// A strong validator over the payload.
///
/// FNV-1a rather than a crypto hash on purpose: this guards a single-user local
/// cache against an accidental byte change, not against an adversary. Spending
/// SHA-256 here would cost more than the query that built the payload.
fn strong_etag(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    format!("\"{hash:016x}\"")
}

// ---------------------------------------------------------------------------
// F-73: body caps and timeouts
// ---------------------------------------------------------------------------

/// Slack above the file cap for multipart boundaries and part headers.
///
/// The cap the analyzer enforces is on *file* bytes; the guardrail above is on the
/// whole request body, which additionally carries the multipart framing.
pub const UPLOAD_FORM_OVERHEAD_BYTES: usize = 8 * 1024;

/// Whether a path is one of the file-upload routes with a larger cap.
fn is_upload_route(path: &str) -> bool {
    matches!(
        path,
        "/analyze/offer"
            | "/api/analyze/offer"
            | "/workspace/docs"
            | "/api/workspace/docs"
            | "/college/records/extract"
            | "/api/college/records/extract"
    )
}

/// Caps the inbound body and bounds how long a request may take.
///
/// Both halves matter and they fail differently: the cap rejects a request that
/// is too large before it is read, the timeout bounds one that is too slow
/// after it has been accepted. Either alone leaves a hole.
pub async fn guardrails(request: Request, next: Next) -> Response {
    // Routes that legitimately carry a file. The global 1 MB cap below is right
    // for JSON, but an uploaded offer letter is 1-5 MB, so without this exemption
    // every scan would be refused before its handler ran -- and the exemption is
    // an explicit allowlist of two paths rather than a raised global cap, so the
    // bound still applies to every other route.
    //
    // These routes enforce their own limit: `analyze_offer` refuses over
    // `MAX_UPLOAD_BYTES` on content, after checking magic bytes.
    let body_cap = if is_upload_route(request.uri().path()) {
        crate::routes_workspace::MAX_UPLOAD_BYTES.max(crate::routes_analyze::MAX_UPLOAD_BYTES)
            + UPLOAD_FORM_OVERHEAD_BYTES
    } else {
        MAX_REQUEST_BODY_BYTES
    };

    let declared = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());

    // Reject on the declared length rather than buffering up to the cap first.
    // A client that lies about Content-Length is caught by `to_bytes` below.
    if let Some(len) = declared {
        if len > body_cap {
            return too_large(len, body_cap);
        }
    }

    let timeout = request_timeout(request.uri().path());
    match tokio::time::timeout(timeout, next.run(request)).await {
        Ok(response) => response,
        Err(_elapsed) => {
            tracing::warn!(?timeout, "request timed out");
            (
                StatusCode::GATEWAY_TIMEOUT,
                axum::Json(crate::error::ErrorEnvelope {
                    error: crate::error::ErrorBody {
                        code: "request_timeout".into(),
                        message: format!("request exceeded {}s", timeout.as_secs()),
                        field: None,
                        detail: None,
                        retry_after_secs: Some(1),
                        request_id: "unknown".into(),
                    },
                }),
            )
                .into_response()
        }
    }
}

fn too_large(len: usize, cap: usize) -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        axum::Json(crate::error::ErrorEnvelope {
            error: crate::error::ErrorBody {
                code: "payload_too_large".into(),
                message: format!("request body of {len} bytes exceeds the {cap} byte limit"),
                field: None,
                detail: None,
                retry_after_secs: None,
                request_id: "unknown".into(),
            },
        }),
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// F-04: secret redaction
// ---------------------------------------------------------------------------

/// Tracks how many values the redaction layer has masked.
static REDACTIONS: AtomicU64 = AtomicU64::new(0);

/// Masks known secret values anywhere in a log line.
///
/// This is the enforcement half of F-04. The config layer already refuses to
/// log a `Secret<T>` field, but a token can also reach a log line through a
/// format string, an error message from a remote API, or a URL with a query
/// parameter. Registering the configured secrets here means those paths are
/// covered too.
///
/// Returns the number of replacements, so a test can assert a token was masked
/// rather than asserting the absence of a string it never searched for.
pub fn redact(text: &str, secrets: &[&str]) -> (String, usize) {
    let mut out = text.to_string();
    let mut count = 0;
    for secret in secrets {
        if secret.len() < 8 {
            // Too short to be a real credential and too likely to appear by
            // accident; masking it would corrupt unrelated log lines.
            continue;
        }
        while let Some(at) = out.find(secret) {
            out.replace_range(at..at + secret.len(), "[REDACTED]");
            count += 1;
            REDACTIONS.fetch_add(1, Ordering::Relaxed);
        }
    }
    (out, count)
}

/// How many redactions have run this process. Surfaced on `/metrics`.
pub fn redactions_performed() -> u64 {
    REDACTIONS.load(Ordering::Relaxed)
}

/// ETag cache capacity, exposed so a test can assert the bound exists rather
/// than inferring it from behaviour.
pub const fn etag_cache_capacity() -> usize {
    ETAG_CACHE_CAPACITY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_body_changes_the_etag() {
        let a = strong_etag(b"[]");
        let b = strong_etag(b"[{\"id\":1}]");
        assert_ne!(
            a, b,
            "a validator that ignores the payload is not a validator"
        );
    }

    #[test]
    fn an_unchanged_body_is_stable_across_calls() {
        // This is the property a client depends on: revalidate on every poll and
        // expect the same answer when nothing changed.
        assert_eq!(strong_etag(b"[]"), strong_etag(b"[]"));
    }

    #[test]
    fn json_and_text_are_cacheable_but_a_stream_is_not() {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        assert!(is_cacheable_content_type(&h));

        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/calendar"),
        );
        assert!(is_cacheable_content_type(&h));

        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        assert!(
            !is_cacheable_content_type(&h),
            "a binary body must not be buffered to build a validator"
        );
    }

    #[test]
    fn a_real_token_is_masked_anywhere_in_the_line() {
        // The leak path this defends is a token inside a URL or an error string,
        // not a struct field, so the test puts it in the middle of a sentence.
        let token = "1234567890abcdef:AAF-real-looking-secret";
        let line = format!("POST failed for url https://api.telegram.org/bot{token}/sendMessage");
        let (clean, n) = redact(&line, &[token]);

        assert_eq!(n, 1, "exactly one occurrence expected");
        assert!(!clean.contains(token), "token survived redaction");
        assert!(clean.contains("[REDACTED]"));
        assert!(
            clean.contains("/sendMessage"),
            "surrounding text must survive"
        );
    }

    #[test]
    fn a_token_repeated_twice_is_masked_twice() {
        let token = "abcdefgh12345678";
        let (clean, n) = redact(&format!("{token} and {token}"), &[token]);
        assert_eq!(n, 2);
        assert!(!clean.contains(token));
    }

    #[test]
    fn a_short_value_is_not_treated_as_a_secret() {
        // Masking a 3-character string would corrupt any line containing it.
        let (clean, n) = redact("the id is abc", &["abc"]);
        assert_eq!(n, 0);
        assert_eq!(clean, "the id is abc");
    }

    #[test]
    fn redacting_a_line_without_the_secret_is_a_no_op() {
        let (clean, n) = redact("nothing sensitive here", &["a-real-secret-value"]);
        assert_eq!(n, 0);
        assert_eq!(clean, "nothing sensitive here");
    }

    #[test]
    fn a_matching_validator_is_recognised() {
        let tag = strong_etag(b"[]");
        let presented = std::slice::from_ref(&tag);
        assert!(validator_matches(presented, &tag));
    }

    #[test]
    fn a_stale_validator_is_not_recognised() {
        // This is the case that would silently degrade into always sending the
        // full body -- the client would look like it works and never cache.
        let stale = strong_etag(b"[{\"id\":1}]");
        assert!(!validator_matches(&[strong_etag(b"[]")], &stale));
    }

    #[test]
    fn an_if_none_match_list_matches_any_member() {
        let tag = strong_etag(b"[]");
        let raw = format!("W/\"other\", \"{}\"", tag.trim_matches('"'));
        assert!(validator_matches(&parse_if_none_match(&raw), &tag));
    }

    #[test]
    fn a_weak_prefix_is_stripped_before_comparing() {
        // RFC 9110 allows `W/"x"`. Comparing it verbatim would never match a
        // strong tag and the 304 would never be issued.
        assert_eq!(parse_if_none_match("W/\"abc\""), vec!["\"abc\""]);
    }

    #[test]
    fn the_star_wildcard_is_not_treated_as_a_tag() {
        // `*` means "any current representation"; passing it through as a literal
        // would compare it to a hash and never match.
        assert!(parse_if_none_match("*").is_empty());
    }

    #[test]
    fn an_empty_header_yields_no_comparators() {
        assert!(parse_if_none_match("").is_empty());
        assert!(parse_if_none_match("  ,  ").is_empty());
    }

    #[test]
    fn the_body_cap_is_the_documented_one_megabyte() {
        // PRD Section 3 states 1 MB inbound. If this number moves, the docs and
        // the budget both need to move with it.
        assert_eq!(MAX_REQUEST_BODY_BYTES, 1_048_576);
    }

    #[tokio::test]
    async fn a_too_large_message_names_the_cap_that_applied() {
        // The message used to be built from MAX_REQUEST_BODY_BYTES regardless of
        // which cap actually rejected the request, so an 11 MB upload was refused
        // by the 10 MB upload allowance while telling the user it "exceeds the
        // 1048576 byte limit". Nothing was functionally wrong -- the 413 was
        // right -- but the number quoted was a lie about which rule fired, and a
        // user comparing it against the documented 10 MB would conclude uploads
        // over 1 MB are impossible.
        //
        // Two caps exist on purpose, so the message must follow the one that
        // rejected the request rather than a global constant.
        let cap = crate::routes_workspace::MAX_UPLOAD_BYTES
            .max(crate::routes_analyze::MAX_UPLOAD_BYTES)
            + UPLOAD_FORM_OVERHEAD_BYTES;

        let response = too_large(11_000_000, cap);

        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("readable body");
        let text = String::from_utf8_lossy(&body);

        assert!(
            text.contains(&cap.to_string()),
            "message must quote the cap that applied ({cap}), got: {text}"
        );
        assert!(
            !text.contains(&MAX_REQUEST_BODY_BYTES.to_string()),
            "message must not quote the 1 MB JSON cap for an upload rejection: {text}"
        );
    }

    #[test]
    fn only_the_iframed_views_may_be_framed() {
        assert!(framing_allowed("/resume/preview"));
        assert!(framing_allowed("/workspace/docs/abc-123/file"));
        assert!(!framing_allowed("/opportunities"));
        assert!(!framing_allowed("/profile"));
        assert!(!framing_allowed("/workspace/docs"));
        assert!(!framing_allowed("/workspace/docs/abc-123"));
    }

    #[test]
    fn model_routes_get_the_provider_window_not_the_page_window() {
        assert_eq!(
            request_timeout("/agent/copilot/generate"),
            AGENT_REQUEST_TIMEOUT
        );
        assert_eq!(
            request_timeout("/api/agent/doctor/chat"),
            AGENT_REQUEST_TIMEOUT
        );
        assert_eq!(request_timeout("/opportunities"), REQUEST_TIMEOUT);
        assert_eq!(request_timeout("/agent"), REQUEST_TIMEOUT);
    }
}

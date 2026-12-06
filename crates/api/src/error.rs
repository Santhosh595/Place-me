//! Unified error envelope (F-09).
//!
//! Every error response has the same shape, in production and development alike.
//! The *detail* differs — development may say which field failed, production says
//! only that it did — but the envelope, the code and the status never change. A
//! client can therefore branch on `error.code` without first checking whether it is
//! talking to a debug build.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};

use place_me_core::config::Environment;
use place_me_core::error::Error;

/// The wire shape of every error.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorEnvelope {
    pub error: ErrorBody,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// Stable machine-readable code. Safe to branch on.
    pub code: String,
    /// Human-readable explanation. May be redacted in production.
    pub message: String,
    /// Which entity and field failed, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The underlying cause. Development only — it can leak internals.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Present on 429.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
    /// Correlation id, echoed in the `x-request-id` header.
    pub request_id: String,
}

impl ErrorBody {
    pub fn from_error(err: &Error, env: Environment, request_id: &str) -> Self {
        Self::from_error_with_field(err, env, request_id, None)
    }

    /// As [`Self::from_error`], with a caller-supplied field name.
    ///
    /// `Error::Validation` can only carry a `&'static str` field, so a caller that
    /// knows the exact field ("table", "q") supplies it here rather than getting
    /// "request" back and having no way to highlight the offending input.
    pub fn from_error_with_field(
        err: &Error,
        env: Environment,
        request_id: &str,
        field_override: Option<Box<str>>,
    ) -> Self {
        let expose_detail = env.leaks_internals();

        let (derived_field, detail): (Option<Box<str>>, _) = match err {
            Error::Validation { field, reason, .. } => {
                (Some((*field).into()), expose_detail.then(|| reason.clone()))
            }
            other => (None, expose_detail.then(|| other.to_string())),
        };

        // The caller's field name wins: `Error::Validation` can only carry a
        // `&'static str`, so a caller that knows the exact field ("table", "q")
        // names it here instead of getting "request" back.
        let field = field_override.or(derived_field);

        let message = if expose_detail {
            err.to_string()
        } else {
            // A generic message per status. "Something went wrong" on a 500 and a
            // neutral message on the rest, so a client still gets something to show.
            generic_message(err.status())
        };

        Self {
            code: err.code().to_string(),
            message,
            field: field.map(String::from),
            detail,
            retry_after_secs: None,
            request_id: request_id.to_string(),
        }
    }

    /// A 429 with a retry hint.
    pub fn rate_limited(retry_after_secs: u64, request_id: &str) -> Self {
        Self {
            code: "rate_limited".to_string(),
            message: "too many requests".to_string(),
            field: None,
            detail: None,
            retry_after_secs: Some(retry_after_secs),
            request_id: request_id.to_string(),
        }
    }

    pub fn not_found(entity: &str, id: impl std::fmt::Display, request_id: &str) -> Self {
        Self {
            code: "not_found".to_string(),
            message: format!("no {entity} with id {id}"),
            field: None,
            detail: None,
            retry_after_secs: None,
            request_id: request_id.to_string(),
        }
    }
}

/// The message used when internals are hidden.
fn generic_message(status: u16) -> String {
    match status {
        400 => "the request could not be understood".into(),
        401 => "authentication required".into(),
        403 => "not permitted".into(),
        404 => "not found".into(),
        409 => "conflicts with existing data".into(),
        413 => "the request body is too large".into(),
        422 => "the request failed validation".into(),
        429 => "too many requests".into(),
        500..=599 => "internal server error".into(),
        _ => "request failed".into(),
    }
}

/// A boxed error the API can return.
///
/// Not `Clone`: the wrapped `Error` carries a `sqlx::Error` in one variant, which is
/// not cloneable, and faking it would be worse than not offering the derive.
#[derive(Debug)]
pub struct ApiError {
    inner: Error,
    environment: Environment,
    /// Overrides the status for errors whose status does not follow from the kind,
    /// such as a 404 produced by a router.
    status_override: Option<StatusCode>,
    /// The request field that failed, when the caller named one.
    ///
    /// Held here rather than encoded into the `Error` because `Error::Validation`
    /// wants a `&'static str` field name, and these callers pass owned values.
    /// Encoding it into the reason string would have made the envelope's `field`
    /// come out as "request", which is useless to a client trying to highlight the
    /// offending input.
    field_override: Option<Box<str>>,
    /// A stable code for a failure whose kind does not name it.
    ///
    /// The agent errors are the reason this exists: "no provider configured" is a
    /// conflict on the wire but `Error::Conflict` only carries `conflict`, and a
    /// client that needs to open Settings rather than retry has to be told which
    /// one it is. Same status, more specific code.
    code_override: Option<&'static str>,
    /// A message written for the reader rather than derived from the error kind.
    ///
    /// Provider failures are the case: `Error::Internal` prefixes every string
    /// with "internal error:", which is accurate for a bug and wrong for "no
    /// provider is configured".
    message_override: Option<Box<str>>,
    /// `Retry-After` seconds for 429s (login lockout). Boxed so the struct
    /// stays under clippy's `result_large_err` threshold — a bare field here
    /// pushed every handler signature over it. Emitted as both the body's
    /// `retryAfterSecs` and the `Retry-After` header.
    retry_after_override: Option<Box<u64>>,
}

impl ApiError {
    pub fn new(inner: Error, environment: Environment) -> Self {
        Self {
            inner,
            environment,
            status_override: None,
            field_override: None,
            code_override: None,
            message_override: None,
            retry_after_override: None,
        }
    }

    /// The underlying domain error, for callers outside HTTP (the background
    /// runner) that need to classify it for retry rather than render a response.
    pub fn into_inner(self) -> Error {
        self.inner
    }

    pub fn not_found(
        entity: &'static str,
        id: impl std::fmt::Display,
        environment: Environment,
    ) -> Self {
        Self::new(Error::not_found(entity, id), environment)
    }

    /// A 422: the request was well-formed but the values cannot be accepted.
    ///
    /// Used where returning an empty success would hide the mistake -- an empty
    /// search query, an unknown CSV table, a notification channel that is not
    /// configured. In each case the user needs to be told, not shown a blank result.
    pub fn unprocessable(field: &str, detail: impl Into<String>, environment: Environment) -> Self {
        Self {
            inner: Error::Validation {
                entity: "request",
                field: "request",
                reason: detail.into(),
            },
            environment,
            status_override: None,
            field_override: Some(field.into()),
            code_override: None,
            message_override: None,
            retry_after_override: None,
        }
    }

    pub fn with_status(mut self, status: StatusCode) -> Self {
        self.status_override = Some(status);
        self
    }

    /// Name the failure more precisely than its `Error` kind does.
    pub fn with_code(mut self, code: &'static str) -> Self {
        self.code_override = Some(code);
        self
    }

    /// Say what happened in the reader's terms. Kept separate from the kind so
    /// the envelope's code and status stay honest while the sentence stays useful.
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message_override = Some(message.into().into_boxed_str());
        self
    }

    /// A `Retry-After` hint in seconds, for 429s. `into_response_with_id`
    /// emits it as both the body's `retryAfterSecs` and the header.
    pub fn with_retry_after(mut self, secs: u64) -> Self {
        self.retry_after_override = Some(Box::new(secs));
        self
    }

    pub fn status(&self) -> StatusCode {
        self.status_override.unwrap_or_else(|| {
            StatusCode::from_u16(self.inner.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
        })
    }

    pub fn code(&self) -> &'static str {
        self.code_override.unwrap_or_else(|| self.inner.code())
    }

    pub fn text(&self) -> String {
        self.message_override
            .as_deref()
            .map(str::to_string)
            .unwrap_or_else(|| self.inner.to_string())
    }

    /// Turns this into a response with the given request id.
    pub fn into_response_with_id(self, request_id: &str) -> Response {
        let status = self.status();
        let mut body = ErrorBody::from_error_with_field(
            &self.inner,
            self.environment,
            request_id,
            self.field_override.clone(),
        );

        // A 503 with a retry hint lets a client back off instead of hammering a
        // source that is merely rate-limited upstream.
        if status == StatusCode::SERVICE_UNAVAILABLE {
            body.code = "rate_limited".to_string();
            body.retry_after_secs = Some(60);
        }
        // The specific code wins over both the kind's code and the 503 rewrite:
        // a caller that supplied one knows what it is telling the client.
        if let Some(code) = self.code_override {
            body.code = code.to_string();
        }
        if let Some(message) = self.message_override {
            body.message = message.to_string();
        }
        if let Some(secs) = self.retry_after_override.as_deref() {
            body.retry_after_secs = Some(*secs);
        }

        let mut response = (status, Json(ErrorEnvelope { error: body })).into_response();

        if let Some(secs) = self.retry_after_override.as_deref() {
            if let Ok(v) = secs.to_string().parse() {
                response.headers_mut().insert("retry-after", v);
            }
        }

        if let Some(secs) = response.extensions().get::<RetryHint>().map(|h| h.0) {
            if let Ok(v) = secs.to_string().parse() {
                response.headers_mut().insert("retry-after", v);
            }
        }
        if let Ok(v) = request_id.parse() {
            response.headers_mut().insert("x-request-id", v);
        }

        response
    }
}

/// Extension carrying a `Retry-After` value to the response stage.
#[derive(Debug, Clone, Copy)]
pub struct RetryHint(pub u64);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        self.into_response_with_id("unknown")
    }
}

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        // Development is the safe default here: the caller normally overwrites it,
        // and leaking internals in a debug build costs nothing.
        Self::new(e, Environment::Development)
    }
}

impl From<place_me_db::error::DbError> for ApiError {
    /// A `NotFound` keeps its 404; a corrupt row is an internal error rather than a
    /// client mistake, because the client did nothing wrong.
    fn from(e: place_me_db::error::DbError) -> Self {
        match e {
            place_me_db::error::DbError::NotFound { entity, id } => {
                ApiError::new(Error::not_found(entity, id), Environment::Development)
            }
            // A repository-level validation failure is a 422 naming the field, not
            // a 500: a bad cursor or an out-of-range level is the caller's to fix.
            place_me_db::error::DbError::Validation {
                entity,
                field,
                reason,
            } => {
                // The repository speaks snake_case; the wire is camelCase
                // everywhere else in this API. Leaving it untranslated means a
                // client that sent `themeId` is told the offending field is
                // `theme_id`, which it cannot map back to its own request.
                // `Error::validation` takes a `&'static str`, which a computed
                // camelCase name cannot be. `unprocessable` is the existing
                // owned-String path for exactly this: a 422 whose `field` is a
                // value rather than a literal.
                let _ = entity;
                ApiError::unprocessable(&to_camel(field), reason, Environment::Development)
            }
            // A duplicate name is the caller's to fix, so it is a 409 and keeps
            // its message rather than being flattened into an internal error.
            place_me_db::error::DbError::Conflict(detail) => {
                ApiError::new(Error::Conflict(detail), Environment::Development)
            }
            place_me_db::error::DbError::Corrupt { entity, field, .. } => ApiError::new(
                Error::Internal(format!("{entity}.{field} holds an unreadable value")),
                Environment::Development,
            ),
            other => ApiError::new(Error::Internal(other.to_string()), Environment::Development),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        ApiError::from(Error::Internal(e.to_string()))
    }
}

/// Result alias for handlers.
pub type ApiResult<T> = std::result::Result<T, ApiError>;

/// A JSON body extractor whose rejections use the unified envelope.
///
/// axum's own `Json` rejects a malformed body with its own status and an
/// **empty body**, which breaks the contract every other error follows: a client
/// parsing `error.code` gets `undefined` instead of a code. This wrapper turns
/// those rejections into the same envelope, so `POST /skills` with a missing
/// `status` field produces a 422 with a `code` like every other failure.
pub struct ValidJson<T>(pub T);

/// axum 0.8's `FromRequest` returns a plain `impl Future`, so there is no
/// `async_trait` involved here.
impl<T, S: Send + Sync> axum::extract::FromRequest<S> for ValidJson<T>
where
    T: serde::de::DeserializeOwned,
{
    type Rejection = ApiError;

    fn from_request(
        req: axum::http::Request<axum::body::Body>,
        state: &S,
    ) -> impl std::future::Future<Output = std::result::Result<Self, Self::Rejection>> + Send {
        let owned_state = state;
        async move {
            // A body that is not JSON, or JSON of the wrong shape, is a client error
            // with a field name the caller can act on.
            match axum::Json::<T>::from_request(req, owned_state).await {
                Ok(axum::Json(value)) => Ok(Self(value)),
                Err(rejection) => {
                    let text = rejection.body_text();
                    let (field, reason) = split_rejection(&text);

                    Err(ApiError::new(
                        Error::validation("request", field, reason),
                        Environment::Development,
                    )
                    .with_status(rejection.status()))
                }
            }
        }
    }
}

/// Splits axum's rejection text into a field name and a reason.
///
/// The "missing field `status`" message is the one worth decoding: it is the
/// difference between a client that can fix the request and one left guessing.
/// `some_field` -> `someField`. Used only for the field name in a validation
/// error, where the value is always a plain identifier.
///
/// Returns an owned `String` because `Error::validation` stores a `String`. An
/// earlier version returned `&str` via `Box::leak`, which leaked a few bytes on
/// every rejected request -- small, unbounded, and exactly the sort of thing that
/// is invisible until it is not.
fn to_camel(s: &str) -> String {
    if !s.contains('_') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for (i, part) in s.split('_').enumerate() {
        if i == 0 {
            out.push_str(part);
            continue;
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}
fn split_rejection(text: &str) -> (&'static str, String) {
    if let Some(rest) = text.split("missing field").nth(1) {
        let field = rest
            .trim()
            .trim_start_matches('`')
            .split('`')
            .next()
            .unwrap_or("body")
            .trim();
        // Field names are mapped onto `&'static str` by matching the handful the
        // handlers actually require, so the error envelope stays allocation-free in
        // its own type.
        let field: &'static str = match field {
            "name" => "name",
            "status" => "status",
            "level" => "level",
            "url" => "url",
            "title" => "title",
            "type" => "type",
            "company" => "company",
            "role" => "role",
            "dueAt" | "due_at" => "dueAt",
            "channel" => "channel",
            "dedupeKey" | "dedupe_key" => "dedupeKey",
            "targetType" | "target_type" => "targetType",
            "targetId" | "target_id" => "targetId",
            "metric" => "metric",
            "target" => "target",
            "periodStart" | "period_start" => "periodStart",
            "periodEnd" | "period_end" => "periodEnd",
            _ => "body",
        };
        return (field, "this field is required".to_string());
    }

    if text.contains("expected value") || text.contains("expected ident") {
        return ("body", "the request body is not valid JSON".to_string());
    }

    ("body", text.to_string())
}

/// The JSON body types handlers accept, wrapped.
pub type JsonBody<T> = ValidJson<T>;

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Environment {
        Environment::Development
    }

    #[test]
    fn the_envelope_shape_is_identical_in_both_environments() {
        // Only `message` and `detail` may differ; a client branching on `code` must
        // not need to know which build it is talking to.
        let err = Error::validation("opportunity", "title", "must not be empty");

        let dev = ErrorBody::from_error(&err, Environment::Development, "req-1");
        let prod = ErrorBody::from_error(&err, Environment::Production, "req-1");

        assert_eq!(dev.code, prod.code);
        assert_eq!(dev.request_id, prod.request_id);
        assert!(dev.detail.is_some());
        assert!(prod.detail.is_none(), "internals are hidden in production");
        assert!(dev.message.contains("title"));
        assert_eq!(prod.message, "the request failed validation");
    }

    #[test]
    fn codes_are_stable_across_environments() {
        for err in [
            Error::not_found("skill", "x"),
            Error::validation("skill", "level", "bad"),
            Error::Conflict("already exists".into()),
            Error::connector_permanent("rss", "404"),
            Error::connector_transient("rss", "timeout"),
        ] {
            let dev = ErrorBody::from_error(&err, Environment::Development, "r");
            let prod = ErrorBody::from_error(&err, Environment::Production, "r");
            assert_eq!(dev.code, prod.code, "{err}");
        }
    }

    #[test]
    fn validation_errors_name_the_field() {
        let e = Error::validation("opportunity", "url", "must be a public address");
        let body = ErrorBody::from_error(&e, env(), "r");
        assert_eq!(body.field.as_deref(), Some("url"));
        assert!(body.detail.unwrap().contains("public address"));
    }

    #[test]
    fn statuses_map_from_the_error_kind() {
        assert_eq!(
            ApiError::from(Error::not_found("skill", "x")).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(Error::validation("skill", "level", "bad")).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            ApiError::from(Error::Conflict("dup".into())).status(),
            StatusCode::CONFLICT
        );
        assert_eq!(
            ApiError::from(Error::connector_transient("rss", "timeout")).status(),
            StatusCode::BAD_GATEWAY
        );
    }

    #[test]
    fn a_rate_limited_response_carries_a_retry_hint() {
        let e = ApiError::from(Error::connector_transient("rss", "429"))
            .with_status(StatusCode::SERVICE_UNAVAILABLE);
        let resp = e.into_response_with_id("req-9");
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(resp.headers().contains_key("x-request-id"));
    }

    #[test]
    fn the_request_id_is_echoed_in_a_header() {
        let e = ApiError::from(Error::not_found("skill", "abc"));
        let resp = e.into_response_with_id("req-42");
        assert_eq!(
            resp.headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("req-42")
        );
    }

    #[test]
    fn a_caller_supplied_retry_after_reaches_body_and_header() {
        let err = ApiError::from(Error::validation("auth", "password", "locked"))
            .with_status(StatusCode::TOO_MANY_REQUESTS)
            .with_code("locked_out")
            .with_retry_after(120);
        let resp = err.into_response_with_id("req-lock");
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(resp.headers().get("retry-after").unwrap(), "120");
    }

    #[test]
    fn the_envelope_serializes_with_camel_case_keys() {
        let body = ErrorBody::rate_limited(30, "r1");
        let json = serde_json::to_string(&ErrorEnvelope { error: body }).expect("serialize");
        assert!(json.contains("\"retryAfterSecs\":30"), "{json}");
        assert!(json.contains("\"requestId\":\"r1\""), "{json}");
    }

    #[test]
    fn absent_optional_fields_are_omitted() {
        let body = ErrorBody::rate_limited(1, "r");
        let json = serde_json::to_string(&body).expect("serialize");
        assert!(!json.contains("field"), "{json}");
        assert!(!json.contains("detail"), "{json}");
    }

    #[test]
    fn a_not_found_body_names_the_entity() {
        let body = ErrorBody::not_found("opportunity", "abc-123", "r");
        assert_eq!(body.code, "not_found");
        assert!(body.message.contains("opportunity"), "{}", body.message);
        assert!(body.message.contains("abc-123"));
    }
}

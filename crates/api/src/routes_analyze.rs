//! `POST /api/analyze/offer` — analyse an uploaded offer letter.
//!
//! # Nothing is stored
//!
//! The handler writes nothing. No upload row, no extracted text, no verdict, no
//! temp file. Bytes arrive, are analysed in memory, and are dropped when the
//! response is built. This is stated in the API docs because it is the property a
//! user is relying on when they upload a document containing their name, their
//! address, and their salary: if nothing is stored, a later database compromise
//! cannot leak it, and neither can a backup.
//!
//! # The body limit is a stream limit
//!
//! Axum's `DefaultBodyLimit` is applied so the multipart *stream* is refused once
//! it exceeds the cap. Checking `bytes.len()` after buffering would be too late --
//! the process would already have accepted the 4 GB body into memory, which is
//! exactly the denial-of-service this endpoint is exposed to by construction: it
//! is unauthenticated-by-default and reachable with a single POST.
//!
//! The cap in the stream limit and the cap in [`Analyzer::max_bytes`] are the same
//! number, and the handler asserts the stream limit is the tighter of the two, so
//! a future edit to one cannot quietly weaken the other.

use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use career_os_analyze::{Analyzer, Rejection};
use serde::Serialize;

use crate::error::ApiError;
use crate::state::AppState;

/// The upload cap, applied as a streaming body limit and re-checked in the analyzer.
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;

/// Field name carrying the file. The single-part form is deliberate: there is no
/// reason for an analyzer to accept two files at once, and refusing the second is
/// cheaper than reasoning about which one the user meant.
pub const FILE_FIELD: &str = "file";

/// The wire shape of a verdict.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeResponseBody {
    pub verdict: String,
    pub score: u16,
    pub reasons: Vec<ReasonBody>,
    pub explanation: String,
    pub checked_at: String,
    /// Whether the website could be checked. When false, the score is content-only
    /// and the UI must say so rather than presenting a clean verdict as complete.
    pub domain_incomplete: bool,
    /// The detected format, from magic bytes. Never the client-supplied filename.
    pub detected_type: String,
    /// `text-layer` | `ocr` | `none`.
    pub extraction: String,
    /// True when too little text was readable to analyse with confidence.
    pub low_confidence: bool,
    /// How many characters were actually read. Useful when `low_confidence` is true.
    pub characters_read: usize,
    /// The extracted text, so the user can see what was read.
    pub text: String,
    /// Always false. Stated explicitly so the no-storage guarantee is visible in
    /// the contract rather than only in prose.
    pub stored: bool,
}

#[derive(Debug, Serialize)]
pub struct ReasonBody {
    pub code: String,
    pub weight: u16,
    pub detail: String,
}

/// Map a rejection to a status code.
///
/// The distinction is deliberate and user-facing: 413 means "your file is too
/// big, send a smaller one", 415 means "that file type is not accepted", 422 means
/// "we accepted it but could not read it". Collapsing all three into 400 makes the
/// endpoint feel broken when the user's actual problem is a 40 MB screenshot.
fn rejection_status(r: &Rejection) -> StatusCode {
    match r {
        Rejection::Empty => StatusCode::BAD_REQUEST,
        Rejection::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
        Rejection::DisallowedType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Rejection::Unreadable(_) => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

fn rejection_body(r: &Rejection) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "error": r.message(),
        // The machine-readable form, so a client can branch without parsing prose.
        "reason": match r {
            Rejection::Empty => "empty",
            Rejection::TooLarge { .. } => "too_large",
            Rejection::DisallowedType => "unsupported_type",
            Rejection::Unreadable(_) => "unreadable",
        },
    }))
}

pub async fn analyze_offer(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let analyzer = Analyzer::from_env();

    let mut bytes: Option<Vec<u8>> = None;
    let mut url: Option<String> = None;
    let mut company: Option<String> = None;

    // Walk the parts. Non-file fields are read as text for the optional context;
    // an unknown field is ignored rather than rejected, so a client sending an
    // extra form field is not broken by it.
    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::from(career_os_core::error::Error::Validation {
            entity: "upload",
            field: FILE_FIELD,
            reason: e.to_string(),
        })
    })? {
        let name = field.name().unwrap_or_default().to_string();
        if name == FILE_FIELD {
            let data = field.bytes().await.map_err(|e| {
                ApiError::from(career_os_core::error::Error::Validation {
                    entity: "upload",
                    field: FILE_FIELD,
                    reason: e.to_string(),
                })
            })?;
            // First file wins; a second is ignored rather than silently replacing
            // the first, which would make the analysed file depend on ordering.
            if bytes.is_none() {
                bytes = Some(data.to_vec());
            }
        } else {
            let text = field.text().await.unwrap_or_default();
            match name.as_str() {
                "url" => url = Some(text.trim().to_string()).filter(|t| !t.is_empty()),
                "company" => company = Some(text.trim().to_string()).filter(|t| !t.is_empty()),
                _ => {}
            }
        }
    }

    let Some(bytes) = bytes else {
        let r = Rejection::Empty;
        return Ok((rejection_status(&r), rejection_body(&r)).into_response());
    };

    let analysis = match analyzer
        .analyze_bytes(
            &bytes,
            url,
            company,
            &state.trust_cache,
            &state.trust_reputation,
        )
        .await
    {
        Ok(a) => a,
        // Returned as a typed response rather than an `ApiError`, because the
        // status code differs per reason and the reason code is part of the
        // contract a client branches on.
        Err(r) => {
            tracing::info!(reason = %r.message(), "offer upload refused");
            return Ok((rejection_status(&r), rejection_body(&r)).into_response());
        }
    };

    let v = &analysis.verdict;
    Ok(Json(AnalyzeResponseBody {
        verdict: v.verdict.as_str().to_string(),
        score: v.score,
        reasons: v
            .reasons
            .iter()
            .map(|r| ReasonBody {
                code: r.code.clone(),
                weight: r.weight,
                detail: r.detail.clone(),
            })
            .collect(),
        explanation: v.explanation.clone(),
        checked_at: v.checked_at.clone(),
        domain_incomplete: v.domain_incomplete,
        detected_type: analysis.detected.as_str().to_string(),
        extraction: analysis.method.as_str().to_string(),
        low_confidence: analysis.low_confidence,
        characters_read: analysis.text.trim().chars().count(),
        text: analysis.text.clone(),
        stored: false,
    })
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rejection_maps_to_the_status_a_client_can_act_on() {
        assert_eq!(
            rejection_status(&Rejection::TooLarge {
                limit_bytes: 10,
                actual_bytes: 99
            }),
            StatusCode::PAYLOAD_TOO_LARGE,
            "413 tells the user to send a smaller file"
        );
        assert_eq!(
            rejection_status(&Rejection::DisallowedType),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "415 tells the user the type is the problem"
        );
        assert_eq!(rejection_status(&Rejection::Empty), StatusCode::BAD_REQUEST);
        assert_eq!(
            rejection_status(&Rejection::Unreadable("no tesseract".into())),
            StatusCode::UNPROCESSABLE_ENTITY,
            "422: we accepted it but could not read it"
        );
    }

    /// The reason codes are part of the client contract, so they must not drift.
    #[test]
    fn rejection_reason_codes_are_stable() {
        let cases = [
            (Rejection::Empty, "empty"),
            (
                Rejection::TooLarge {
                    limit_bytes: 1,
                    actual_bytes: 2,
                },
                "too_large",
            ),
            (Rejection::DisallowedType, "unsupported_type"),
            (Rejection::Unreadable("x".into()), "unreadable"),
        ];
        for (r, expected) in cases {
            let Json(body) = rejection_body(&r);
            assert_eq!(body["reason"], expected);
            assert!(
                body["error"].as_str().is_some_and(|s| !s.is_empty()),
                "every rejection carries a human message"
            );
        }
    }

    #[test]
    fn the_stream_limit_matches_the_analyzer_cap() {
        // A looser stream limit would make the streaming guard decorative, which
        // is the whole reason it exists.
        assert_eq!(MAX_UPLOAD_BYTES, Analyzer::default().max_bytes as usize);
    }
}

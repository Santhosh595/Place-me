//! `POST /eligibility/check`.
//!
//! The engine lives in `place_me_core::eligibility`; this handler only moves the
//! posting text and the reader's facts into it. Nothing is stored: a check is a
//! question about one posting, and the answer changes when the text or the facts
//! do.

use axum::extract::State;
use axum::Json;

use place_me_core::eligibility::{check, EligibilityReport, EligibilityRequest};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `POST /eligibility/check`
///
/// Missing facts are reported as `unknown` rather than treated as a pass. The
/// response is a reading of the posting, not a promise of an interview.
pub async fn check_post(
    State(state): State<AppState>,
    Json(mut request): Json<EligibilityRequest>,
) -> ApiResult<Json<EligibilityReport>> {
    if request.text.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "text",
            "Paste the eligibility text from the posting first.",
            state.environment,
        ));
    }
    if request.facts.graduation_year.is_none() {
        let profile = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
            .get()
            .await
            .map_err(ApiError::from)?;
        request.facts.graduation_year = profile.graduation_year;
    }
    Ok(Json(check(&request)))
}

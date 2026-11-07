//! `GET /analytics/outcomes`.
//!
//! No projection table: the funnel is computed from the application rows on
//! every request. A stored copy would need invalidation on every status move and
//! would eventually disagree with the pipeline page.

use axum::extract::State;
use axum::Json;

use place_me_core::outcomes::OutcomeAnalytics;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `GET /analytics/outcomes`
pub async fn outcomes(State(state): State<AppState>) -> ApiResult<Json<OutcomeAnalytics>> {
    let applications = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(place_me_core::outcomes::build(
        &applications,
        state.today(),
    )))
}

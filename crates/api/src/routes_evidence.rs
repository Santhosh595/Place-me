//! The Evidence Ledger endpoint.
//!
//! A projection, not another table: growth proof records, skill-tagged learning
//! resources and the reader's skill list already contain the facts. Re-storing
//! them would create two versions of the same claim that could disagree.

use axum::extract::State;
use axum::Json;

use place_me_core::evidence::EvidenceLedger;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `GET /evidence/ledger`
///
/// Everything the reader can point at, with the skills those items support. A
/// tracked skill marked done and linked to no proof is returned as `unsupported`
/// rather than silently omitted.
pub async fn ledger(State(state): State<AppState>) -> ApiResult<Json<EvidenceLedger>> {
    let growth = place_me_db::repo_growth::SqliteGrowthRepo::new(state.pool.clone())
        .list(None, None)
        .await
        .map_err(ApiError::from)?;
    let resources = place_me_db::repo_learning::SqliteResourceRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(place_me_core::evidence::build(
        &growth, &resources, &skills,
    )))
}

//! Trust engine endpoints.
//!
//! One route: `POST /api/trust/analyze`. It is mounted twice -- once at the
//! literal path in the requirement and once unprefixed -- because every other
//! route in this router is unprefixed and a single exception would quietly force
//! the frontend to learn two conventions. See `router.rs`.

use axum::extract::State;
use axum::Json;

use place_me_trust::{AnalyzeRequest, AnalyzeResponse, DomainCache, ReputationProviders};

use crate::error::ApiResult;
use crate::state::AppState;

/// `POST /api/trust/analyze` (and `/trust/analyze`).
///
/// Always `200` on a well-formed body, including when the domain check is blocked
/// or fails -- see `place_me_trust::analyze` for why failing the request would let
/// a scammer neuter the strongest signal by supplying an unfetchable URL.
///
/// `400` is reserved for a body that is not an `AnalyzeRequest` at all.
pub async fn analyze(
    State(state): State<AppState>,
    Json(req): Json<AnalyzeRequest>,
) -> ApiResult<Json<AnalyzeResponse>> {
    // The cache and the provider list live on the state, so they are shared across
    // requests: the 24h TTL only means something if the map is process-wide, and
    // reading the env per request would make a key change invisible to running
    // servers.
    let resp = place_me_trust::analyze(&req, &state.trust_cache, &state.trust_reputation).await;

    // The scored outcome is worth recording even when nothing fired: an audit trail
    // of what the user was shown is the thing that makes a quarantine decision
    // explainable later.
    tracing::info!(
        verdict = %resp.verdict,
        score = resp.score,
        reasons = resp.reasons.len(),
        domain_incomplete = resp.domain_incomplete,
        "trust analyze"
    );

    crate::routes::record_activity(
        &state,
        "trust_analyze",
        &place_me_core::ids::EventId::new().0.to_string(),
        format!(
            "Checked a message with Trust: {} at {}/100.",
            resp.verdict, resp.score
        ),
    )
    .await;

    Ok(Json(resp))
}

/// Build the shared provider list. Exposed so tests can construct one without an env.
pub fn providers_from_env() -> ReputationProviders {
    ReputationProviders::from_env()
}

/// Convenience re-export so the api crate does not need its own cache type in tests.
pub type TrustCache = DomainCache;

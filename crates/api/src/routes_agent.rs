//! Provider configuration and the two agents' HTTP surface.
//!
//! The handlers are thin on purpose: validation lives in `core::agent` so create
//! and update cannot disagree, and the HTTP call lives in `career-os-agent` so
//! this file never touches a provider's wire format. What is left here is the
//! translation between those and the API envelope.
//!
//! Mounted twice -- `/agent/*` and `/api/agent/*` -- like `/trust/*` and
//! `/pipeline/*`. The browser reaches the bare path through Next's proxy; the
//! prefixed path exists because the contract names it and other callers use it.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};

use career_os_agent::{AgentError, Client as AgentClient};
use career_os_core::agent::types::{
    apply_patch, resolve_create, AgentSettings, AgentSettingsInput, AgentUsage, ProviderConfig,
    ProviderInput, ProviderPatch,
};
use career_os_core::agent::{ProviderPreset, PRESETS};
use career_os_core::config::Environment;
use career_os_core::error::Error;
use career_os_core::ids::ProviderId;

use crate::error::{ApiError, ApiResult, ValidJson};
use crate::state::AppState;

/// The agent routes, mounted under both prefixes by the router.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/providers", get(list_providers).post(create_provider))
        .route("/providers/presets", get(list_presets))
        .route(
            "/providers/{id}",
            axum::routing::patch(update_provider).delete(delete_provider),
        )
        .route("/providers/{id}/test", post(test_provider))
        .route("/providers/{id}/models", get(list_models))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/usage", get(get_usage))
}

/// `GET /agent/usage`: today's reserved calls and the cap, for the setup card
/// and the status chip. It counts reservations, including failed attempts, so
/// the number can only be higher than the calls that produced output.
pub async fn get_usage(State(state): State<AppState>) -> ApiResult<Json<AgentUsage>> {
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let settings = repo.settings().await?;
    let day = state.today().to_string();
    let calls = repo.calls_today(&day).await?;
    Ok(Json(AgentUsage {
        day,
        calls,
        cap: settings.daily_call_cap,
    }))
}

fn parse_provider_id(raw: &str, state: &AppState) -> ApiResult<ProviderId> {
    ProviderId::parse(raw).map_err(|_| ApiError::not_found("provider", raw, state.environment))
}

pub(crate) fn config_of(secret: &career_os_core::agent::ProviderSecret) -> ProviderConfig {
    ProviderConfig {
        preset: secret.provider.preset.clone(),
        label: secret.provider.label.clone(),
        base_url: secret.provider.base_url.clone(),
        model: secret.provider.model.clone(),
        api_key: secret.api_key.clone(),
        is_local: secret.provider.is_local,
        enabled: secret.provider.enabled,
        fallback_models: secret.provider.fallback_models.clone(),
    }
}

/// The message shown when today's ceiling is reached. One wording, because the
/// setup card and a finished run should not disagree.
pub(crate) const CALL_CAP_MESSAGE: &str =
    "daily model-call cap reached; raise it in the Copilot setup card";

/// Reserve one model call, or report that the cap is used up.
///
/// `Ok(false)` is the cap; `Err` is a database failure. Every model call goes
/// through here, so a new caller cannot quietly spend past the ceiling.
pub(crate) async fn reserve_call(state: &AppState, settings: &AgentSettings) -> ApiResult<bool> {
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let day = state.today().to_string();
    Ok(repo
        .try_record_call(&day, settings.daily_call_cap, state.now())
        .await?)
}

pub(crate) fn cap_reached(state: &AppState, settings: &AgentSettings) -> ApiError {
    ApiError::new(
        Error::Internal(CALL_CAP_MESSAGE.to_string()),
        state.environment,
    )
    .with_status(StatusCode::TOO_MANY_REQUESTS)
    .with_code("agent_call_cap_reached")
    .with_message(format!(
        "{CALL_CAP_MESSAGE} (cap {})",
        settings.daily_call_cap
    ))
}

/// Turn a provider failure into the envelope, keeping its specific code.
pub(crate) fn provider_error(err: AgentError, environment: Environment) -> ApiError {
    let status = match err {
        AgentError::NotConfigured | AgentError::ConsentRequired => StatusCode::CONFLICT,
        _ => StatusCode::BAD_GATEWAY,
    };
    ApiError::new(Error::Internal(err.to_string()), environment)
        .with_status(status)
        .with_code(err.code())
        .with_message(err.to_string())
}

/// The active provider, gated by consent.
///
/// Both agents call this so "no provider" and "no consent" cannot be spelled
/// two ways, and so a new agent cannot forget the consent rule.
pub(crate) async fn require_provider(
    state: &AppState,
) -> ApiResult<(
    career_os_core::agent::ProviderSecret,
    career_os_core::agent::AgentSettings,
)> {
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let settings = repo.settings().await?;
    let secret = repo
        .active_provider()
        .await?
        .ok_or_else(|| provider_error(AgentError::NotConfigured, state.environment))?;
    if !secret.provider.is_local && !settings.external_consent {
        return Err(provider_error(
            AgentError::ConsentRequired,
            state.environment,
        ));
    }
    Ok((secret, settings))
}

// ---------------------------------------------------------------- providers

/// `GET /agent/providers/presets`
pub async fn list_presets() -> Json<&'static [ProviderPreset]> {
    Json(PRESETS)
}

/// `GET /agent/providers`
pub async fn list_providers(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<career_os_core::agent::Provider>>> {
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    Ok(Json(repo.list_providers().await?))
}

/// `POST /agent/providers`
pub async fn create_provider(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<ProviderInput>,
) -> ApiResult<(StatusCode, Json<career_os_core::agent::Provider>)> {
    let cfg = resolve_create(&input).map_err(ApiError::from)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let provider = repo.create_provider(&cfg, state.now()).await?;
    Ok((StatusCode::CREATED, Json(provider)))
}

/// `PATCH /agent/providers/{id}`
pub async fn update_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
    ValidJson(patch): ValidJson<ProviderPatch>,
) -> ApiResult<Json<career_os_core::agent::Provider>> {
    let id = parse_provider_id(&id, &state)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let current = repo.get_provider(id).await?;
    let next = apply_patch(&config_of(&current), &patch).map_err(ApiError::from)?;
    Ok(Json(repo.update_provider(id, &next, state.now()).await?))
}

/// `DELETE /agent/providers/{id}`
pub async fn delete_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = parse_provider_id(&id, &state)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    if !repo.delete_provider(id).await? {
        return Err(ApiError::not_found("provider", id, state.environment));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /agent/providers/{id}/test`
///
/// Always 200: the body's `ok` is the answer, so "your key is wrong" is a
/// result a form can render rather than an error path that loses the reason.
pub async fn test_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<career_os_agent::TestOutcome>> {
    let id = parse_provider_id(&id, &state)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let secret = repo.get_provider(id).await?;
    let client = AgentClient::new(state.http.clone());
    let settings = repo.settings().await?;
    let timeout = std::time::Duration::from_secs(u64::from(settings.timeout_secs.max(5)));
    Ok(Json(client.test(&config_of(&secret), timeout).await))
}

/// `GET /agent/providers/{id}/models`
pub async fn list_models(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let id = parse_provider_id(&id, &state)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    let secret = repo.get_provider(id).await?;
    let client = AgentClient::new(state.http.clone());
    let models = client
        .list_models(&config_of(&secret))
        .await
        .map_err(|e| provider_error(e, state.environment))?;
    // `fetchedAt` lets the picker say when the list was read rather than
    // implying the provider's catalogue is fixed.
    Ok(Json(serde_json::json!({
        "models": models,
        "fetchedAt": state.now(),
    })))
}

// ----------------------------------------------------------------- settings

/// `GET /agent/settings`
pub async fn get_settings(State(state): State<AppState>) -> ApiResult<Json<AgentSettings>> {
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());
    Ok(Json(repo.settings().await?))
}

/// `PUT /agent/settings`
pub async fn put_settings(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<AgentSettingsInput>,
) -> ApiResult<Json<AgentSettings>> {
    input.validate().map_err(ApiError::from)?;
    let provider_id = input.provider_id().map_err(ApiError::from)?;
    let repo = career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone());

    // Checked here rather than left to the foreign key: a 404 that names the
    // missing provider is actionable, while a constraint failure is a 500 with
    // SQLite's wording.
    if let Some(id) = provider_id {
        repo.get_provider(id).await?;
    }

    let settings = repo
        .put_settings(
            &AgentSettings {
                active_provider_id: provider_id,
                external_consent: input.external_consent,
                share_personal_details: input.share_personal_details,
                timeout_secs: input.timeout_secs,
                daily_call_cap: input.daily_call_cap,
            },
            state.now(),
        )
        .await?;
    Ok(Json(settings))
}

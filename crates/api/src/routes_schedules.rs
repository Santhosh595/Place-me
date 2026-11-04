use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;

use career_os_core::error::Error;
use career_os_core::ids::AgentScheduleId;
use career_os_core::schedule::{self, AgentSchedule};

use crate::error::{ApiError, ApiResult, ValidJson};
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/schedules", get(list).post(create))
        .route("/schedules/{id}", patch(update).delete(remove))
        .route("/schedules/{id}/run", post(run_now))
}

fn parse_id(raw: &str, state: &AppState) -> ApiResult<AgentScheduleId> {
    AgentScheduleId::parse(raw).map_err(|_| ApiError::not_found("schedule", raw, state.environment))
}

/// Every scheduled run is prepare-only, even if the prompt asks for more.
///
/// The approval gate already stops writes, but the instruction keeps the model
/// from spending the run pretending it submitted something. Submissions stay a
/// manual action in the visible browser.
pub fn background_prompt(schedule: &AgentSchedule) -> String {
    format!(
        "Background scheduled task \"{}\". Prepare only: research, profile checks, and application preparation. Do not submit applications. Queue any write for approval.\n\n{}",
        schedule.name, schedule.prompt
    )
}

fn repo(state: &AppState) -> career_os_db::repo_schedule::SqliteScheduleRepo {
    career_os_db::repo_schedule::SqliteScheduleRepo::new(state.pool.clone())
}

fn parse_exclude(raw: Option<&[String]>, state: &AppState) -> ApiResult<Vec<String>> {
    let raw = raw.unwrap_or(&[]);
    career_os_core::agent::tools::resolve_exclude(raw).map_err(|bad| {
        ApiError::new(
            Error::validation(
                "schedule",
                "exclude",
                format!("`{bad}` is not an access group"),
            ),
            state.environment,
        )
    })
}

fn next_for(
    state: &AppState,
    cron: &str,
    enabled: bool,
) -> ApiResult<Option<chrono::DateTime<chrono::Utc>>> {
    if !enabled {
        return Ok(None);
    }
    schedule::next_run(cron, state.now(), state.timezone)
        .map(Some)
        .ok_or_else(|| {
            ApiError::new(
                Error::validation("schedule", "cron", "this expression never fires"),
                state.environment,
            )
        })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateInput {
    pub name: String,
    pub prompt: String,
    pub cron: String,
    #[serde(default)]
    pub exclude: Option<Vec<String>>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<Vec<AgentSchedule>>> {
    Ok(Json(repo(&state).list().await?))
}

pub async fn create(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<CreateInput>,
) -> ApiResult<(StatusCode, Json<AgentSchedule>)> {
    let draft = schedule::resolve(&input.name, &input.prompt, &input.cron)?;
    let exclude = parse_exclude(input.exclude.as_deref(), &state)?;
    let enabled = input.enabled.unwrap_or(true);
    let next = next_for(&state, &draft.cron, enabled)?;
    let created = repo(&state)
        .create(&draft, enabled, &exclude, next, state.now())
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub cron: Option<String>,
    #[serde(default)]
    pub exclude: Option<Vec<String>>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

pub async fn update(
    State(state): State<AppState>,
    Path(raw): Path<String>,
    ValidJson(input): ValidJson<PatchInput>,
) -> ApiResult<Json<AgentSchedule>> {
    let id = parse_id(&raw, &state)?;
    let current = repo(&state)
        .get(id)
        .await?
        .ok_or_else(|| ApiError::not_found("schedule", &raw, state.environment))?;
    let name = input.name.as_deref().unwrap_or(&current.name);
    let prompt = input.prompt.as_deref().unwrap_or(&current.prompt);
    let cron = input.cron.as_deref().unwrap_or(&current.cron);
    let draft = schedule::resolve(name, prompt, cron)?;
    let exclude = match input.exclude {
        Some(value) => parse_exclude(Some(&value), &state)?,
        None => current.exclude.clone(),
    };
    let enabled = input.enabled.unwrap_or(current.enabled);
    let clock = state.now();
    let next = if !enabled {
        None
    } else if !current.enabled || draft.cron != current.cron || current.next_run_at.is_none() {
        schedule::next_run(&draft.cron, clock, state.timezone)
            .ok_or_else(|| {
                ApiError::new(
                    Error::validation("schedule", "cron", "this expression never fires"),
                    state.environment,
                )
            })?
            .into()
    } else {
        current
            .next_run_at
            .as_deref()
            .and_then(|value| value.parse::<chrono::DateTime<chrono::Utc>>().ok())
    };
    let updated = repo(&state)
        .update(id, &draft, enabled, &exclude, next, clock)
        .await?
        .ok_or_else(|| ApiError::not_found("schedule", &raw, state.environment))?;
    Ok(Json(updated))
}

pub async fn remove(
    State(state): State<AppState>,
    Path(raw): Path<String>,
) -> ApiResult<StatusCode> {
    let id = parse_id(&raw, &state)?;
    if !repo(&state).delete(id).await? {
        return Err(ApiError::not_found("schedule", &raw, state.environment));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn run_now(
    State(state): State<AppState>,
    Path(raw): Path<String>,
) -> ApiResult<Json<AgentSchedule>> {
    let id = parse_id(&raw, &state)?;
    let schedule = repo(&state)
        .get(id)
        .await?
        .ok_or_else(|| ApiError::not_found("schedule", &raw, state.environment))?;
    let input = crate::routes_copilot::AgentRunInput {
        message: background_prompt(&schedule),
        session_id: None,
        auto_approve: false,
        exclude: schedule.exclude.clone(),
        background: true,
    };
    match crate::routes_copilot::run_task(&state, input).await {
        Ok(Json(run)) => {
            repo(&state)
                .record_run(id, &run.id.to_string(), state.now())
                .await?;
            Ok(Json(repo(&state).get(id).await?.ok_or_else(|| {
                ApiError::not_found("schedule", &raw, state.environment)
            })?))
        }
        Err(error) => {
            repo(&state)
                .record_error(id, &error.text(), state.now())
                .await?;
            Err(error)
        }
    }
}

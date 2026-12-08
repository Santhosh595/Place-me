//! The Project Doctor: what the installation is doing, and the four things it
//! may be asked to do about it.
//!
//! The report is assembled from repositories that already exist rather than from
//! new queries with new notions of "health": `verify` is the same verify the CLI
//! and `GET /verify` run, the source list is the one Settings reads, and the job
//! list is the one the worker writes. A doctor that disagreed with its own app
//! would be worse than no doctor.

use std::path::PathBuf;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

use place_me_agent::Client as AgentClient;
use place_me_core::agent::doctor::{
    system_prompt, tail_log_file, ActionInput, ActionOutcome, ChatInput, DoctorJob, DoctorReport,
    DoctorSource, LogQuery, LogTail,
};
use place_me_core::agent::types::{redact, AgentKind, AgentRun, RunStatus};
use place_me_core::agent::{DoctorAction, LogLevel};
use place_me_core::config::Environment;
use place_me_core::dates::to_wire;
use place_me_core::enums::{JobState, SourceHealth};
use place_me_core::error::Error;
use place_me_core::ids::{AgentRunId, SourceId};
use place_me_core::paths::backend_log_path;
use place_me_db::repo_ops::{SqliteJobRepo, SqliteSourceRepo};
use place_me_jobs::JobPayload;

use crate::error::{ApiError, ApiResult, ValidJson};
use crate::routes_agent::config_of;
use crate::state::AppState;

/// Room for a real diagnosis. Passing the timeout constant here by mistake
/// used to cap every answer at 60 tokens and cut it mid-sentence.
const CHAT_MAX_TOKENS: u32 = 1_200;

/// How many log lines the report embeds. Smaller than the logs endpoint's
/// default: the report is one screen, and the endpoint exists for reading further.
const REPORT_LOG_LINES: u32 = 50;

/// How many problem rows the report embeds before it stops listing.
const REPORT_ISSUE_LIMIT: u32 = 20;

/// How many failed jobs one retry action will requeue.
const RETRY_LIMIT_MAX: u32 = 100;

/// The doctor routes, mounted under both prefixes by the router.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/doctor", get(report))
        .route("/doctor/logs", get(logs))
        .route("/doctor/chat", post(chat))
        .route("/doctor/actions", post(actions))
        .route("/runs", get(list_runs))
        .route("/runs/{id}", get(get_run))
}

/// Read the log tail, treating "no file" as an empty tail.
fn read_tail(level: LogLevel, limit: u32, environment: Environment) -> ApiResult<LogTail> {
    tail_log_file(&backend_log_path(), level, limit).map_err(|e| {
        ApiError::new(
            Error::Internal(format!("could not read the log: {e}")),
            environment,
        )
    })
}

/// Which external OCR binaries are missing from PATH, measured by
/// spawning `<tool> --version` (exit code ignored: presence is the
/// signal, version text varies by build). OCR needs all three:
/// pdftotext (text layer), pdftoppm (rasterise), tesseract (recognise).
fn missing_ocr_tools() -> Vec<String> {
    ["tesseract", "pdftotext", "pdftoppm"]
        .into_iter()
        .filter(|tool| {
            std::process::Command::new(tool)
                .arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_err()
        })
        .map(str::to_string)
        .collect()
}

/// Assemble the measured report. Shared by the report route and the chat route,
/// so what the model is told and what the screen shows cannot be two answers.
pub(crate) async fn build_report(state: &AppState) -> ApiResult<DoctorReport> {
    let database_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    let migrations_current = place_me_db::pool::migrations_current(&state.pool)
        .await
        .unwrap_or(false);

    let verify = place_me_db::verify::verify(&state.pool, state.now()).await;
    let counts = serde_json::to_value(&verify.counts).unwrap_or(serde_json::Value::Null);

    let sources = SqliteSourceRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    // A disabled source is a decision, not a problem, so it is left out. Stale,
    // degraded and failing are the three that mean someone has to look.
    let source_issues = sources
        .iter()
        .filter(|s| {
            matches!(
                s.health,
                SourceHealth::Stale | SourceHealth::Degraded | SourceHealth::Failing
            )
        })
        .take(REPORT_ISSUE_LIMIT as usize)
        .map(|s| DoctorSource {
            id: s.id.to_string(),
            name: s.name.clone(),
            health: format!("{:?}", s.health).to_lowercase(),
            last_error: s.last_error.clone(),
            consecutive_failures: s.consecutive_failures,
        })
        .collect();

    let jobs = SqliteJobRepo::new(state.pool.clone())
        .list_by_states(&[JobState::Failed, JobState::Running], REPORT_ISSUE_LIMIT)
        .await
        .map_err(ApiError::from)?;
    let job_issues = jobs
        .iter()
        .map(|j| DoctorJob {
            id: j.id.to_string(),
            kind: j.kind.as_str().to_string(),
            state: j.state.as_str().to_string(),
            attempts: j.attempts,
            last_error: j.last_error.clone(),
        })
        .collect();

    let log = read_tail(LogLevel::Warn, REPORT_LOG_LINES, state.environment)?;

    Ok(DoctorReport {
        generated_at: to_wire(state.now()),
        database_ok,
        migrations_current,
        verify_ok: verify.ok,
        verify_problems: verify.problems.clone(),
        counts,
        source_issues,
        job_issues,
        missing_ocr_tools: missing_ocr_tools(),
        log,
    })
}

/// `GET /agent/doctor`
pub async fn report(State(state): State<AppState>) -> ApiResult<Json<DoctorReport>> {
    Ok(Json(build_report(&state).await?))
}

/// `GET /agent/doctor/logs?level=&limit=`
pub async fn logs(
    State(state): State<AppState>,
    Query(query): Query<LogQuery>,
) -> ApiResult<Json<LogTail>> {
    let (level, limit) = query.resolved().map_err(ApiError::from)?;
    Ok(Json(read_tail(level, limit, state.environment)?))
}

/// The attached database file, or `None` when the installation runs in memory.
///
/// Read from SQLite rather than rebuilt from the config, because a `--db`
/// override at start time is not necessarily the config's path. What `VACUUM
/// INTO` can reach is what this returns.
async fn attached_db_path(state: &AppState) -> ApiResult<Option<PathBuf>> {
    let row = sqlx::query("SELECT file FROM pragma_database_list WHERE name = 'main'")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let file: String = sqlx::Row::try_get(&row, "file")
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    Ok(if file.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(file))
    })
}

/// `POST /agent/doctor/actions`
pub async fn actions(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<ActionInput>,
) -> ApiResult<Json<ActionOutcome>> {
    let action = input.resolved().map_err(ApiError::from)?;
    let now = state.now();

    match action {
        DoctorAction::Verify => {
            let report = place_me_db::verify::verify(&state.pool, now).await;
            let detail = if report.ok {
                "verify found no problems".to_string()
            } else {
                format!(
                    "verify found {} problem(s): {}",
                    report.problems.len(),
                    report.problems.join("; ")
                )
            };
            Ok(Json(ActionOutcome {
                ok: report.ok,
                detail,
            }))
        }

        DoctorAction::Backup => {
            let Some(path) = attached_db_path(&state).await? else {
                return Ok(Json(ActionOutcome::refused(
                    "this installation runs in memory, so there is no file to copy",
                )));
            };
            match place_me_db::pool::backup(&path).await {
                Ok(destination) => Ok(Json(ActionOutcome::ok(format!(
                    "backed up to {}",
                    destination.display()
                )))),
                Err(e) => Ok(Json(ActionOutcome::refused(format!("backup failed: {e}")))),
            }
        }

        DoctorAction::SyncSource => {
            let raw = input.source_id.as_deref().unwrap_or("").trim();
            if raw.is_empty() {
                return Err(ApiError::new(
                    Error::validation("agent_action", "sourceId", "sync_source needs a source id"),
                    state.environment,
                ));
            }
            let id = SourceId::parse(raw)
                .map_err(|_| ApiError::not_found("source", raw, state.environment))?;
            // 404 rather than queueing work for a source that does not exist.
            SqliteSourceRepo::new(state.pool.clone())
                .get(id)
                .await
                .map_err(ApiError::from)?;
            let jobs = SqliteJobRepo::new(state.pool.clone());
            let job_id = jobs
                .enqueue_at_for(
                    place_me_core::enums::JobKind::Sync,
                    serde_json::to_value(JobPayload::manual(Some(id)))
                        .unwrap_or(serde_json::Value::Null),
                    now,
                    id.0.to_string(),
                )
                .await
                .map_err(ApiError::from)?;
            Ok(Json(ActionOutcome::ok(format!(
                "queued sync job {}",
                job_id.0
            ))))
        }

        DoctorAction::RetryFailedJobs => {
            let limit = input.limit.unwrap_or(20).clamp(1, RETRY_LIMIT_MAX);
            let jobs = SqliteJobRepo::new(state.pool.clone())
                .list_by_states(&[JobState::Failed], limit)
                .await
                .map_err(ApiError::from)?;
            let repo = SqliteJobRepo::new(state.pool.clone());
            let mut requeued = 0usize;
            for job in &jobs {
                let note = job
                    .last_error
                    .as_deref()
                    .unwrap_or("retried by the Project Doctor");
                // Requeued immediately: the worker's own backoff applies from the
                // next claim, so a retry now is a retry now rather than in an hour.
                repo.retry_later(job.id, now, note)
                    .await
                    .map_err(ApiError::from)?;
                requeued += 1;
            }
            Ok(Json(ActionOutcome::ok(if requeued == 0 {
                "no failed jobs to requeue".to_string()
            } else {
                format!("requeued {requeued} failed job(s)")
            })))
        }
    }
}

/// `POST /agent/doctor/chat`
///
/// Returns the `AgentRun` either way. A provider failure is a run with
/// `status: "error"` and the provider's redacted message -- never a fabricated
/// answer, and never a 200 with invented content.
pub async fn chat(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<ChatInput>,
) -> ApiResult<Json<AgentRun>> {
    input.validate().map_err(ApiError::from)?;

    let (secret, settings) = crate::routes_agent::require_provider(&state).await?;
    if !crate::routes_agent::reserve_call(&state, &settings).await? {
        return Err(crate::routes_agent::cap_reached(&state, &settings));
    }
    let repo = state.agent_repo();

    let report = build_report(&state).await?;
    let system = system_prompt(&report);
    let user = input.transcript();
    let timeout = Duration::from_secs(u64::from(settings.timeout_secs.max(5)));
    let model = secret.provider.model.clone();
    let now = state.now();

    let run_id = repo
        .start_run(
            AgentKind::Doctor,
            "chat",
            None,
            Some(secret.provider.id),
            Some(&model),
            &json!({ "messages": &input.messages }),
            now,
        )
        .await?;

    let client = AgentClient::new(state.http.clone());
    let reply = client
        .chat(
            &config_of(&secret),
            timeout,
            &model,
            &system,
            &user,
            CHAT_MAX_TOKENS,
        )
        .await;

    // Whatever the outcome, any occurrence of the key is stripped before the text
    // is stored or returned.
    let key = secret.api_key.clone().unwrap_or_default();
    let secrets: Vec<&str> = if key.is_empty() {
        Vec::new()
    } else {
        vec![key.as_str()]
    };

    match reply {
        Ok(reply) => {
            let content = redact(&reply.content, &secrets);
            repo.finish_run(
                run_id,
                RunStatus::Done,
                Some(&json!({ "content": content, "model": reply.model })),
                None,
                now,
            )
            .await?;
            if let Ok(question) = input.last_user_message() {
                repo.append_message(AgentKind::Doctor, "user", question, now)
                    .await?;
            }
            repo.append_message(AgentKind::Doctor, "assistant", &content, now)
                .await?;
        }
        Err(e) => {
            let message = redact(&e.to_string(), &secrets);
            repo.finish_run(run_id, RunStatus::Error, None, Some(&message), now)
                .await?;
        }
    }

    let run = repo.get_run(run_id).await?.ok_or_else(|| {
        ApiError::new(
            Error::Internal("the run vanished".into()),
            state.environment,
        )
    })?;
    Ok(Json(run))
}

/// `GET /agent/runs?agent=&limit=`
pub async fn list_runs(
    State(state): State<AppState>,
    Query(query): Query<RunQuery>,
) -> ApiResult<Json<Vec<AgentRun>>> {
    let repo = state.agent_repo();
    let agent = query
        .agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            AgentKind::parse(raw).ok_or_else(|| {
                ApiError::new(
                    Error::validation("agent_run", "agent", "must be doctor or copilot"),
                    state.environment,
                )
            })
        })
        .transpose()?;
    let limit = i64::from(query.limit.unwrap_or(20).clamp(1, 100));
    Ok(Json(repo.list_runs(agent, limit).await?))
}

/// `GET /agent/runs/{id}`
pub async fn get_run(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<AgentRun>> {
    let id =
        AgentRunId::parse(&id).map_err(|_| ApiError::not_found("run", &id, state.environment))?;
    let repo = state.agent_repo();
    repo.get_run(id)
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("run", id, state.environment))
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunQuery {
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

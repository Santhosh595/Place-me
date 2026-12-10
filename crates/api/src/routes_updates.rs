//! Update status and the opt-in self-update trigger.
//!
//! The update itself is a platform script (`update.sh` or `update.ps1`) because
//! it has to stop the running stack, pull, rebuild and start it again. This
//! module only reports what a checkout knows and, when explicitly enabled,
//! starts that script.
//!
//! Automatic updates are OFF by default (fresh installs start empty and
//! stay off). Opt in via the Updates-page toggle (persisted) or
//! `PLACE_ME_AUTO_UPDATE=1` for the timer in `scripts/auto-update.sh`;
//! the API never applies an update on its own.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use place_me_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const FETCH_TIMEOUT: Duration = Duration::from_secs(25);
const GIT_TIMEOUT: Duration = Duration::from_secs(10);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/updates/status", get(status))
        .route("/updates/check", post(check))
        .route("/updates/apply", post(apply))
        .route("/updates/progress", get(progress))
        .route("/updates/auto-update", post(set_auto_update))
        .route("/updates/self-update", post(set_self_update))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub available: bool,
    pub repo: String,
    pub version: String,
    pub commit: Option<String>,
    pub latest: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub dirty: bool,
    pub behind: u32,
    pub ahead: u32,
    pub commits: Vec<String>,
    pub checked_at: String,
    pub auto_update: bool,
    pub self_update: bool,
    pub update_command: String,
    pub error: Option<String>,
}

fn repo_dir() -> PathBuf {
    std::env::var_os("PLACE_ME_REPO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub fn env_self_update() -> bool {
    enabled("PLACE_ME_SELF_UPDATE")
}

fn enabled(name: &str) -> bool {
    matches!(
        std::env::var(name).ok().as_deref(),
        Some("1") | Some("true") | Some("yes")
    )
}

fn update_script(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "update.ps1"
    } else {
        "update.sh"
    })
}

fn update_command() -> String {
    if cfg!(windows) {
        "powershell -ExecutionPolicy Bypass -File .\\update.ps1".to_string()
    } else {
        "./update.sh --yes".to_string()
    }
}

async fn git(repo: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let output = tokio::time::timeout(
        timeout,
        tokio::process::Command::new("git")
            .current_dir(repo)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output(),
    )
    .await
    .map_err(|_| format!("git {} timed out", args.join(" ")))?
    .map_err(|e| format!("git {} could not start: {e}", args.join(" ")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim().chars().take(240).collect::<String>()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub(crate) async fn collect(fetch: bool, state: &AppState) -> UpdateStatus {
    let mut status = UpdateStatus {
        available: false,
        repo: repo_dir().display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: None,
        latest: None,
        branch: None,
        upstream: None,
        dirty: false,
        behind: 0,
        ahead: 0,
        commits: Vec::new(),
        checked_at: place_me_core::dates::to_wire(state.now()),
        auto_update: enabled("PLACE_ME_AUTO_UPDATE"), // refined below from the DB
        self_update: state.self_update.load(std::sync::atomic::Ordering::Relaxed),
        update_command: update_command(),
        error: None,
    };

    // Persisted Updates-page toggle: in-memory cache is authoritative
    // (boot-seeded from the DB, synced by the toggle handler); env is an
    // OR override for headless installs.
    if state.auto_update.load(std::sync::atomic::Ordering::Relaxed) {
        status.auto_update = true;
    } else if let Ok(persisted) =
        place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
            .auto_update()
            .await
    {
        status.auto_update = status.auto_update || persisted;
        if persisted {
            state
                .auto_update
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    let repo = repo_dir();
    let root = match git(&repo, &["rev-parse", "--show-toplevel"], GIT_TIMEOUT).await {
        Ok(root) => PathBuf::from(root),
        Err(error) => {
            status.error = Some(format!(
                "{error}. Updates need a git checkout; this install is not one."
            ));
            return status;
        }
    };
    status.repo = root.display().to_string();
    status.available = true;

    if fetch {
        if let Err(error) = git(&root, &["fetch", "--prune", "--quiet"], FETCH_TIMEOUT).await {
            status.error = Some(error);
        }
    }

    status.commit = git(&root, &["rev-parse", "--short", "HEAD"], GIT_TIMEOUT)
        .await
        .ok();
    status.branch = git(&root, &["rev-parse", "--abbrev-ref", "HEAD"], GIT_TIMEOUT)
        .await
        .ok()
        .filter(|branch| branch != "HEAD");
    status.dirty = git(
        &root,
        &["status", "--porcelain", "--untracked-files=no"],
        GIT_TIMEOUT,
    )
    .await
    .map(|out| !out.is_empty())
    .unwrap_or(false);

    status.upstream = git(
        &root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        GIT_TIMEOUT,
    )
    .await
    .ok();

    if status.upstream.is_some() {
        if let Ok(counts) = git(
            &root,
            &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
            GIT_TIMEOUT,
        )
        .await
        {
            let mut parts = counts.split_whitespace();
            status.ahead = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            status.behind = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        }
        status.latest = git(&root, &["rev-parse", "--short", "@{u}"], GIT_TIMEOUT)
            .await
            .ok();
        if status.behind > 0 {
            status.commits = git(
                &root,
                &["log", "--oneline", "--no-decorate", "HEAD..@{u}", "-8"],
                GIT_TIMEOUT,
            )
            .await
            .map(|out| out.lines().map(str::to_string).collect())
            .unwrap_or_default();
        }
    }

    status
}

async fn status(State(state): State<AppState>) -> ApiResult<Json<UpdateStatus>> {
    Ok(Json(collect(false, &state).await))
}

async fn check(State(state): State<AppState>) -> ApiResult<Json<UpdateStatus>> {
    Ok(Json(collect(true, &state).await))
}

/// What the Updates page polls while an update runs: the durable progress
/// file `update.sh` rewrites at each phase (it survives the restart, which
/// is the whole point — the server that dies mid-update is the old one, and
/// the new one must be able to report how it went), plus the tail of the
/// update log for detail.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub run_id: String,
    pub state: String,
    pub phase: String,
    pub pct: f64,
    pub commit: String,
    pub message: String,
    pub error: String,
    pub lines: Vec<String>,
    pub log: String,
    pub started_at: String,
    pub finished_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgressFile {
    #[serde(default)]
    run_id: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    phase: String,
    #[serde(default)]
    pct: f64,
    #[serde(default)]
    commit: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    started_at: String,
    #[serde(default)]
    finished_at: String,
}

fn tail_lines(path: &Path, limit: usize) -> Vec<String> {
    std::fs::read_to_string(path)
        .map(|content| {
            content
                .lines()
                .rev()
                .take(limit)
                .map(str::to_string)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect()
        })
        .unwrap_or_default()
}

async fn progress(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> ApiResult<Json<UpdateProgress>> {
    let data_dir = state.config.resolve_data_dir().map_err(ApiError::from)?;
    let progress_path = data_dir.join("update-progress.json");
    let log_path = data_dir.join("update.log");
    let run_id = query
        .get("runId")
        .cloned()
        .unwrap_or_else(|| "latest".to_string());
    let file = std::fs::read_to_string(&progress_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<ProgressFile>(&raw).ok())
        .unwrap_or_else(|| ProgressFile {
            // Echo the caller's runId: a missing/corrupt file must not report
            // a different run than the one the Updates page is polling for.
            run_id: run_id.clone(),
            state: "idle".to_string(),
            phase: "idle".to_string(),
            pct: 0.0,
            commit: String::new(),
            message: "No update has been started in this install.".to_string(),
            error: String::new(),
            started_at: String::new(),
            finished_at: String::new(),
        });
    Ok(Json(UpdateProgress {
        run_id: file.run_id,
        state: file.state,
        phase: file.phase,
        pct: file.pct,
        commit: file.commit,
        message: file.message,
        error: file.error,
        lines: tail_lines(&log_path, 40),
        log: log_path.display().to_string(),
        started_at: file.started_at,
        finished_at: file.finished_at,
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyAccepted {
    pub started: bool,
    pub run_id: String,
    pub log: String,
    pub message: String,
}

async fn apply(State(state): State<AppState>) -> ApiResult<(StatusCode, Json<ApplyAccepted>)> {
    if !state.self_update.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(ApiError::new(
            Error::validation(
                "update",
                "selfUpdate",
                format!(
                    "self-update is disabled. Run {} in the checkout, or set PLACE_ME_SELF_UPDATE=1 before starting the app.",
                    update_command()
                ),
            ),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("self_update_disabled"));
    }

    match apply_inner(&state).await {
        Ok(run_id) => Ok((
            StatusCode::ACCEPTED,
            Json(ApplyAccepted {
                started: true,
                run_id: run_id.clone(),
                log: state
                    .config
                    .resolve_data_dir()
                    .map(|d| d.join("update.log").display().to_string())
                    .unwrap_or_default(),
                message: "The updater started. Watch the progress below; this page will reconnect after the restart.".into(),
            }),
        )),
        Err(error) => Err(error),
    }
}

pub(crate) async fn apply_inner(state: &AppState) -> Result<String, ApiError> {
    let repo = repo_dir();
    let root = git(&repo, &["rev-parse", "--show-toplevel"], GIT_TIMEOUT)
        .await
        .map(PathBuf::from)
        .map_err(|error| {
            ApiError::new(Error::Internal(error), state.environment)
                .with_status(StatusCode::CONFLICT)
                .with_code("not_a_git_checkout")
        })?;

    let script = update_script(&root);
    if !script.is_file() {
        return Err(ApiError::new(
            Error::Internal(format!("{} is missing", script.display())),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("update_script_missing"));
    }

    let data_dir = state.config.resolve_data_dir().map_err(ApiError::from)?;
    let _ = std::fs::create_dir_all(&data_dir);
    // The progress file is the durable hand-off: update.sh rewrites it at
    // every phase, and because it lives in the data dir (not process memory)
    // the restarted server can report the outcome of the run that killed it.
    let run_id = format!("run-{}", state.now().timestamp_millis());
    let progress_path = data_dir.join("update-progress.json");
    let initial = serde_json::json!({
        "runId": run_id,
        "state": "running",
        "phase": "starting",
        "pct": 0.01,
        "commit": "",
        "message": "Update requested",
        "error": "",
        "startedAt": place_me_core::dates::to_wire(state.now()),
        "finishedAt": ""
    });
    std::fs::write(&progress_path, initial.to_string())
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    let log_path = data_dir.join("update.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    let log_err = log
        .try_clone()
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;

    // Detached where the platform allows it: a plain child of this process
    // would be killed when the stack stops mid-update (the old server is
    // the one stopping). systemd-run --user survives that on Linux; every
    // other host falls back to a direct spawn, which still works when the
    // stop only kills the run.sh supervisor tree.
    let mut updater = if cfg!(windows) {
        let mut command = tokio::process::Command::new("powershell.exe");
        command
            .arg("-NoProfile")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(&script);
        command
    } else if std::process::Command::new("systemd-run")
        .arg("--version")
        .output()
        .is_ok()
    {
        let unit = format!("place-me-update-{}", run_id.replace([' ', '/'], "-"));
        let mut command = tokio::process::Command::new("systemd-run");
        command
            .arg("--user")
            .arg(format!("--unit={unit}"))
            .arg("--collect")
            .arg(format!("--property=WorkingDirectory={}", root.display()))
            .arg(format!("--setenv=PLACE_ME_DATA_DIR={}", data_dir.display()))
            .arg(format!("--setenv=PLACE_ME_UPDATE_RUN_ID={run_id}"))
            .arg("--setenv=PLACE_ME_UPDATE_FROM_API=1")
            .arg("--")
            .arg("bash")
            .arg(&script)
            .arg("--yes")
            .arg("--quiet");
        command
    } else {
        let mut command = tokio::process::Command::new("bash");
        command.arg(&script).arg("--yes").arg("--quiet");
        command
    };
    updater
        .current_dir(&root)
        .env("PLACE_ME_UPDATE_FROM_API", "1")
        .env("PLACE_ME_UPDATE_RUN_ID", &run_id)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|e| {
            ApiError::new(
                Error::Internal(format!("could not start {}: {e}", script.display())),
                state.environment,
            )
        })?;

    Ok(run_id)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutoUpdateInput {
    pub enabled: bool,
}

/// `POST /updates/auto-update` — the Updates-page toggle. Persisted in
/// `user_preferences`; off by default. The timer script reads the same
/// row indirectly via status on its next tick (see auto-update.sh).
pub async fn set_auto_update(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<AutoUpdateInput>,
) -> ApiResult<Json<serde_json::Value>> {
    place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
        .set_auto_update(input.enabled)
        .await
        .map_err(ApiError::from)?;
    state
        .auto_update
        .store(input.enabled, std::sync::atomic::Ordering::Relaxed);
    Ok(Json(serde_json::json!({ "autoUpdate": input.enabled })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelfUpdateInput {
    pub enabled: bool,
}

/// `POST /updates/self-update` — the Updates-page "allow Update now"
/// toggle. In-memory only (a restart returns to the boot env value):
/// granting yourself update permission from the page you are looking
/// at is the whole point of the button.
pub async fn set_self_update(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<SelfUpdateInput>,
) -> ApiResult<Json<serde_json::Value>> {
    state
        .self_update
        .store(input.enabled, std::sync::atomic::Ordering::Relaxed);
    Ok(Json(serde_json::json!({ "selfUpdate": input.enabled })))
}

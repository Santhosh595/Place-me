//! Update status and the opt-in self-update trigger.
//!
//! The update itself is a platform script (`update.sh` or `update.ps1`) because
//! it has to stop the running stack, pull, rebuild and start it again. This
//! module only reports what a checkout knows and, when explicitly enabled,
//! starts that script.
//!
//! Automatic updates are off by default. `CAREER_OS_AUTO_UPDATE=1` is the
//! documented opt-in for the timer in `scripts/auto-update.sh`; the API never
//! applies an update on its own.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use career_os_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const FETCH_TIMEOUT: Duration = Duration::from_secs(25);
const GIT_TIMEOUT: Duration = Duration::from_secs(10);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/updates/status", get(status))
        .route("/updates/check", post(check))
        .route("/updates/apply", post(apply))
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
    std::env::var_os("CAREER_OS_REPO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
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

async fn collect(fetch: bool, state: &AppState) -> UpdateStatus {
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
        checked_at: career_os_core::dates::to_wire(state.now()),
        auto_update: enabled("CAREER_OS_AUTO_UPDATE"),
        self_update: enabled("CAREER_OS_SELF_UPDATE"),
        update_command: update_command(),
        error: None,
    };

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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyAccepted {
    pub started: bool,
    pub log: String,
    pub message: String,
}

async fn apply(State(state): State<AppState>) -> ApiResult<(StatusCode, Json<ApplyAccepted>)> {
    if !enabled("CAREER_OS_SELF_UPDATE") {
        return Err(ApiError::new(
            Error::validation(
                "update",
                "selfUpdate",
                format!(
                    "self-update is disabled. Run {} in the checkout, or set CAREER_OS_SELF_UPDATE=1 before starting the app.",
                    update_command()
                ),
            ),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("self_update_disabled"));
    }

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

    let data_dir = career_os_core::paths::data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let log_path = data_dir.join("update.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    let log_err = log
        .try_clone()
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;

    let mut updater = if cfg!(windows) {
        let mut command = tokio::process::Command::new("powershell.exe");
        command
            .arg("-NoProfile")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(&script);
        command
    } else {
        let mut command = tokio::process::Command::new("bash");
        command.arg(&script).arg("--yes").arg("--quiet");
        command
    };
    updater
        .current_dir(&root)
        .env("CAREER_OS_UPDATE_FROM_API", "1")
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

    Ok((
        StatusCode::ACCEPTED,
        Json(ApplyAccepted {
            started: true,
            log: log_path.display().to_string(),
            message: "The updater started. The app will restart; this page will reconnect when it is back.".into(),
        }),
    ))
}

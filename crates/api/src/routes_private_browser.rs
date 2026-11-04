use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{ApiError, ApiResult, ValidJson};
use crate::state::AppState;

const SITES: [(&str, &str, &str); 2] = [
    ("linkedin", "LinkedIn", "https://www.linkedin.com/login"),
    ("x", "X", "https://x.com/i/flow/login"),
];

const ACTIONS: [&str; 6] = ["read", "navigate", "click", "type", "press", "scroll"];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sites", get(sites))
        .route("/status", get(status))
        .route("/audit", get(audit))
        .route("/login/start", post(login_start))
        .route("/login/complete", post(login_complete))
        .route("/disconnect", post(disconnect))
        .route("/runs", post(open_run))
        .route("/runs/{id}", get(get_run))
        .route("/runs/{id}/act", post(act))
        .route("/runs/{id}/agent-access", post(agent_access))
        .route("/runs/{id}/actions/{action_id}/approve", post(approve))
        .route("/runs/{id}/close", post(close))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LoginInput {
    pub site: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SiteInput {
    pub site: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunInput {
    pub site: String,
    pub url: String,
    #[serde(default)]
    pub agent_access: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActInput {
    pub action: String,
    #[serde(default)]
    pub selector: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub amount: Option<i64>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentAccessInput {
    pub enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApproveInput {
    pub approve: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuditQuery {
    #[serde(default)]
    pub limit: Option<u32>,
}

fn site_row(site: &str) -> Option<(&'static str, &'static str)> {
    SITES
        .iter()
        .find(|(id, _, _)| *id == site)
        .map(|(_, label, start_url)| (*label, *start_url))
}

fn site_allows(site: &str, raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https" || url.username() != "" || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    match site {
        "linkedin" => matches!(host.as_str(), "www.linkedin.com" | "linkedin.com"),
        "x" => matches!(
            host.as_str(),
            "x.com" | "www.x.com" | "twitter.com" | "www.twitter.com"
        ),
        _ => false,
    }
}

fn checked_site(state: &AppState, site: &str) -> ApiResult<(&'static str, &'static str)> {
    site_row(site).ok_or_else(|| {
        ApiError::unprocessable("site", "that site is not supported here", state.environment)
    })
}

fn checked_url(state: &AppState, site: &str, raw: &str) -> ApiResult<String> {
    if !site_allows(site, raw) {
        return Err(ApiError::unprocessable(
            "url",
            "the URL is not on that site",
            state.environment,
        ));
    }
    Ok(raw.to_string())
}

fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
}

fn checked_id(state: &AppState, kind: &'static str, id: &str) -> ApiResult<()> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(ApiError::not_found(kind, id, state.environment))
    }
}

fn withdraw_run_screenshot(run: &mut Value) {
    if let Some(path) = run.get("screenshot").and_then(Value::as_str) {
        let name = path.rsplit('/').next().unwrap_or(path);
        run["screenshotUrl"] = json!(format!("/api/browser/screenshots/{name}"));
    }
}

fn withdraw_screenshot_paths(value: &mut Value) {
    if let Some(runs) = value.get_mut("runs").and_then(Value::as_array_mut) {
        for run in runs.iter_mut() {
            withdraw_run_screenshot(run);
        }
    }
    if let Some(run) = value.get_mut("run") {
        withdraw_run_screenshot(run);
    }
    if let Some(run) = value.pointer_mut("/snapshot/run") {
        withdraw_run_screenshot(run);
    }
}

fn empty_status(environment: career_os_core::config::Environment, message: String) -> Value {
    json!({
        "running": false,
        "keySource": "not running",
        "headless": false,
        "error": message,
        "sites": SITES
            .iter()
            .map(|(id, label, start_url)| json!({
                "id": id,
                "label": label,
                "startUrl": start_url,
                "connected": false,
                "origin": null,
                "savedAt": null,
                "loginOpen": false,
            }))
            .collect::<Vec<_>>(),
        "runs": [],
        "audit": [],
        "environment": environment.as_str(),
    })
}

pub async fn sites() -> Json<Value> {
    Json(json!({
        "sites": SITES
            .iter()
            .map(|(id, label, start_url)| json!({
                "id": id,
                "label": label,
                "startUrl": start_url,
            }))
            .collect::<Vec<_>>()
    }))
}

pub async fn status(State(state): State<AppState>) -> Json<Value> {
    match state
        .browser
        .call(&state.config, "GET", "/private/status", None)
        .await
    {
        Ok(mut value) => {
            withdraw_screenshot_paths(&mut value);
            Json(value)
        }
        Err(error) => Json(empty_status(state.environment, error.to_string())),
    }
}

pub async fn audit(
    State(state): State<AppState>,
    Query(query): Query<AuditQuery>,
) -> ApiResult<Json<Value>> {
    let limit = query.limit.unwrap_or(20).clamp(1, 50);
    let value = state
        .browser
        .call(
            &state.config,
            "GET",
            &format!("/private/audit?limit={limit}"),
            None,
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn login_start(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<LoginInput>,
) -> ApiResult<Json<Value>> {
    checked_site(&state, &input.site)?;
    let url = checked_url(&state, &input.site, &input.url)?;
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/private/login/start",
            Some(json!({"site": input.site, "url": url})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn login_complete(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<SiteInput>,
) -> ApiResult<Json<Value>> {
    checked_site(&state, &input.site)?;
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/private/login/complete",
            Some(json!({"site": input.site})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn disconnect(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<SiteInput>,
) -> ApiResult<Json<Value>> {
    checked_site(&state, &input.site)?;
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/private/disconnect",
            Some(json!({"site": input.site})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn open_run(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<RunInput>,
) -> ApiResult<Json<Value>> {
    checked_site(&state, &input.site)?;
    let url = checked_url(&state, &input.site, &input.url)?;
    let mut value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/private/runs",
            Some(json!({
                "site": input.site,
                "url": url,
                "agentAccess": input.agent_access,
            })),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    Ok(Json(value))
}

pub async fn get_run(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    checked_id(&state, "run", &id)?;
    let mut value = state
        .browser
        .call(&state.config, "GET", &format!("/private/runs/{id}"), None)
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    Ok(Json(value))
}

fn checked_action(state: &AppState, input: &ActInput) -> ApiResult<Value> {
    let action = input.action.trim().to_ascii_lowercase();
    if !ACTIONS.contains(&action.as_str()) {
        return Err(ApiError::unprocessable(
            "action",
            "that browser action is not supported",
            state.environment,
        ));
    }
    let reason = input.reason.as_deref().unwrap_or("").trim();
    if reason.len() > 200 {
        return Err(ApiError::unprocessable(
            "reason",
            "keep the reason under 200 characters",
            state.environment,
        ));
    }
    if action != "read" && reason.is_empty() {
        return Err(ApiError::unprocessable(
            "reason",
            "a reason is required for every browser action",
            state.environment,
        ));
    }
    let selector = input.selector.as_deref().unwrap_or("").trim();
    let text = input.text.as_deref().unwrap_or("").trim();
    if selector.len() > 300 || text.len() > 300 {
        return Err(ApiError::unprocessable(
            "target",
            "the selector or text is too long",
            state.environment,
        ));
    }
    if matches!(action.as_str(), "click" | "type") && selector.is_empty() && text.is_empty() {
        return Err(ApiError::unprocessable(
            "target",
            "click and type need a selector or text",
            state.environment,
        ));
    }
    if action == "type" {
        let Some(value) = input.value.as_deref() else {
            return Err(ApiError::unprocessable(
                "value",
                "type needs a value",
                state.environment,
            ));
        };
        if value.len() > 4000 {
            return Err(ApiError::unprocessable(
                "value",
                "the typed value is too long",
                state.environment,
            ));
        }
    }
    if action == "press" {
        let key = input.key.as_deref().unwrap_or("").trim();
        if key.is_empty() || key.len() > 40 {
            return Err(ApiError::unprocessable(
                "key",
                "press needs a key under 40 characters",
                state.environment,
            ));
        }
    }
    if action == "scroll" {
        let amount = input.amount.unwrap_or(700);
        if !(-10000..=10000).contains(&amount) {
            return Err(ApiError::unprocessable(
                "amount",
                "the scroll amount is out of range",
                state.environment,
            ));
        }
    }
    if action == "navigate" {
        let url = input.url.as_deref().unwrap_or("").trim();
        if url.is_empty() || url.len() > 2048 {
            return Err(ApiError::unprocessable(
                "url",
                "navigate needs a URL",
                state.environment,
            ));
        }
    }
    Ok(json!({
        "action": action,
        "selector": input.selector,
        "text": input.text,
        "value": input.value,
        "key": input.key,
        "amount": input.amount,
        "reason": reason,
        "url": input.url,
    }))
}

pub async fn act(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    ValidJson(input): ValidJson<ActInput>,
) -> ApiResult<Json<Value>> {
    checked_id(&state, "run", &id)?;
    let body = checked_action(&state, &input)?;
    let mut value = state
        .browser
        .call(
            &state.config,
            "POST",
            &format!("/private/runs/{id}/act"),
            Some(body),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    Ok(Json(value))
}

pub async fn agent_access(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    ValidJson(input): ValidJson<AgentAccessInput>,
) -> ApiResult<Json<Value>> {
    checked_id(&state, "run", &id)?;
    let mut value = state
        .browser
        .call(
            &state.config,
            "POST",
            &format!("/private/runs/{id}/agent-access"),
            Some(json!({"enabled": input.enabled})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    Ok(Json(value))
}

pub async fn approve(
    State(state): State<AppState>,
    AxumPath((id, action_id)): AxumPath<(String, String)>,
    ValidJson(input): ValidJson<ApproveInput>,
) -> ApiResult<Json<Value>> {
    checked_id(&state, "run", &id)?;
    checked_id(&state, "action", &action_id)?;
    let mut value = state
        .browser
        .call(
            &state.config,
            "POST",
            &format!("/private/runs/{id}/actions/{action_id}/approve"),
            Some(json!({"approve": input.approve})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    Ok(Json(value))
}

pub async fn close(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    checked_id(&state, "run", &id)?;
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            &format!("/private/runs/{id}/close"),
            Some(json!({})),
        )
        .await
        .map_err(|error| crate::routes_browser::bridge_error(error, state.environment))?;
    Ok(Json(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_sites_only_accept_their_own_hosts() {
        assert!(site_allows("linkedin", "https://www.linkedin.com/feed/"));
        assert!(site_allows("linkedin", "https://linkedin.com/in/ada"));
        assert!(site_allows("x", "https://x.com/home"));
        assert!(site_allows("x", "https://twitter.com/home"));
        assert!(!site_allows(
            "linkedin",
            "https://www.linkedin.com.evil.example/"
        ));
        assert!(!site_allows("linkedin", "http://www.linkedin.com/"));
        assert!(!site_allows("x", "https://user:pass@x.com/"));
        assert!(!site_allows("x", "https://x.com.evil.example/"));
    }

    #[test]
    fn run_ids_are_narrow() {
        assert!(valid_id("018f7c4a-0000-7000-8000-000000000000"));
        assert!(!valid_id("../../etc/passwd"));
        assert!(!valid_id("not-a-run"));
    }

    #[tokio::test]
    async fn mutating_actions_need_a_reason_and_a_target() {
        let state = AppState::new(
            std::sync::Arc::new(career_os_core::config::Config::default()),
            career_os_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        );
        assert!(checked_action(
            &state,
            &ActInput {
                action: "click".into(),
                selector: Some("button".into()),
                text: None,
                value: None,
                key: None,
                amount: None,
                reason: None,
                url: None,
            }
        )
        .is_err());
        assert!(checked_action(
            &state,
            &ActInput {
                action: "read".into(),
                selector: None,
                text: None,
                value: None,
                key: None,
                amount: None,
                reason: None,
                url: None,
            }
        )
        .is_ok());
    }
}

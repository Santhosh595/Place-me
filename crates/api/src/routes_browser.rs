use std::path::{Path, PathBuf};

use axum::extract::{Path as AxumPath, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use career_os_core::error::Error;
use career_os_core::ids::ApplicationId;
use career_os_core::models::Application;
use career_os_core::profile_doc::ProfileDoc;
use career_os_core::resume_doc::{build_resume, LearnedSkill, ResumeOptions};

use crate::browser::BridgeError;
use crate::error::{ApiError, ApiResult, ValidJson};
use crate::state::AppState;

const SITES: [(&str, &str, bool); 4] = [
    ("greenhouse", "Greenhouse", true),
    ("lever", "Lever", true),
    ("ashby", "Ashby", true),
    ("workday", "Workday", false),
];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/sites", get(sites))
        .route("/status", get(status))
        .route("/login/start", post(login_start))
        .route("/login/complete", post(login_complete))
        .route("/disconnect", post(disconnect))
        .route("/drafts", get(list_drafts).post(prepare))
        .route("/queue", get(list_queue).post(queue_prepare))
        .route("/drafts/{id}", delete(discard))
        .route("/drafts/{id}/submit", post(submit))
        .route("/screenshots/{name}", get(screenshot))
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
pub struct PrepareInput {
    pub application_id: String,
    pub site: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub include_phone: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitInput {
    pub application_id: String,
    pub confirm: bool,
}

fn label_for(site: &str) -> Option<&'static str> {
    SITES
        .iter()
        .find(|(id, _, _)| *id == site)
        .map(|(_, label, _)| *label)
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
        "greenhouse" => matches!(
            host.as_str(),
            "boards.greenhouse.io" | "job-boards.greenhouse.io" | "boards.eu.greenhouse.io"
        ),
        "lever" => matches!(host.as_str(), "jobs.lever.co" | "jobs.eu.lever.co"),
        "ashby" => host == "jobs.ashbyhq.com",
        "workday" => host == "myworkdayjobs.com" || host.ends_with(".myworkdayjobs.com"),
        _ => false,
    }
}

pub(crate) fn bridge_error(
    error: BridgeError,
    environment: career_os_core::config::Environment,
) -> ApiError {
    match error {
        BridgeError::Unavailable(message) => {
            ApiError::new(Error::Internal(message.clone()), environment)
                .with_status(StatusCode::SERVICE_UNAVAILABLE)
                .with_code("browser_unavailable")
                .with_message(message)
        }
        BridgeError::Message(message) => ApiError::unprocessable("browser", message, environment),
    }
}

fn worker_path(path: &str) -> String {
    path.to_string()
}

pub async fn sites() -> Json<Value> {
    Json(json!({
        "sites": SITES
            .iter()
            .map(|(id, label, submit)| json!({"id": id, "label": label, "submitSupported": submit}))
            .collect::<Vec<_>>()
    }))
}

pub async fn status(State(state): State<AppState>) -> Json<Value> {
    match state
        .browser
        .call(&state.config, "GET", "/status", None)
        .await
    {
        Ok(mut value) => {
            value["sites"] = json!(sites_with_status(&value));
            withdraw_screenshot_paths(&mut value);
            Json(value)
        }
        Err(error) => {
            let message = error.to_string();
            Json(json!({
                "running": false,
                "keySource": "not running",
                "headless": false,
                "error": message,
                "sites": SITES
                    .iter()
                    .map(|(id, label, submit)| json!({
                        "id": id,
                        "label": label,
                        "submitSupported": submit,
                        "connected": false,
                        "origin": null,
                        "savedAt": null,
                        "loginOpen": false,
                    }))
                    .collect::<Vec<_>>(),
                "drafts": [],
            }))
        }
    }
}

fn sites_with_status(value: &Value) -> Vec<Value> {
    let reported = value
        .get("sites")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    SITES
        .iter()
        .map(|(id, label, submit)| {
            let row = reported
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(*id));
            json!({
                "id": id,
                "label": label,
                "submitSupported": submit,
                "connected": row.and_then(|item| item.get("connected")).and_then(Value::as_bool).unwrap_or(false),
                "origin": row.and_then(|item| item.get("origin")).cloned().unwrap_or(Value::Null),
                "savedAt": row.and_then(|item| item.get("savedAt")).cloned().unwrap_or(Value::Null),
                "loginOpen": row.and_then(|item| item.get("loginOpen")).and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

fn withdraw_screenshot_paths(value: &mut Value) {
    if let Some(drafts) = value.get_mut("drafts").and_then(Value::as_array_mut) {
        for draft in drafts.iter_mut() {
            if let Some(path) = draft.get("screenshot").and_then(Value::as_str) {
                let name = path.rsplit('/').next().unwrap_or(path);
                draft["screenshotUrl"] = json!(format!("/api/browser/screenshots/{name}"));
            }
        }
    }
}

pub async fn login_start(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<LoginInput>,
) -> ApiResult<Json<Value>> {
    if label_for(&input.site).is_none() {
        return Err(ApiError::unprocessable(
            "site",
            "that site is not supported",
            state.environment,
        ));
    }
    if !site_allows(&input.site, &input.url) {
        return Err(ApiError::unprocessable(
            "url",
            "the login URL is not on that site",
            state.environment,
        ));
    }
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/login/start",
            Some(json!({"site": input.site, "url": input.url})),
        )
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn login_complete(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<SiteInput>,
) -> ApiResult<Json<Value>> {
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/login/complete",
            Some(json!({"site": input.site})),
        )
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn disconnect(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<SiteInput>,
) -> ApiResult<Json<Value>> {
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/disconnect",
            Some(json!({"site": input.site})),
        )
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    Ok(Json(value))
}

pub async fn list_drafts(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let mut value = state
        .browser
        .call(&state.config, "GET", "/status", None)
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    withdraw_screenshot_paths(&mut value);
    let repo = career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    if let Some(drafts) = value.get_mut("drafts").and_then(Value::as_array_mut) {
        for draft in drafts.iter_mut() {
            let Some(id) = draft.get("ref").and_then(Value::as_str) else {
                continue;
            };
            let Ok(id) = ApplicationId::parse(id) else {
                continue;
            };
            if let Ok(app) = repo.get(id).await {
                draft["application"] = json!({
                    "id": app.id.to_string(),
                    "company": app.company,
                    "role": app.role,
                    "status": app.status.as_str(),
                });
            }
        }
        drafts.reverse();
    }
    Ok(Json(value))
}

pub async fn prepare(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<PrepareInput>,
) -> ApiResult<Json<Value>> {
    Ok(Json(prepare_draft(&state, input).await?))
}

/// The one implementation used by the synchronous route and the background job.
pub async fn prepare_draft(state: &AppState, input: PrepareInput) -> ApiResult<Value> {
    let resolved = resolve_prepare_target(state, &input).await?;
    let application = resolved.application;
    let application_id = application.id;
    let target = resolved.target;

    let profile_repo = crate::routes_profile::profile_repo(state)?;
    let profile = profile_repo.get().await?;
    let fields = fields_from_profile(
        &profile,
        &resolved.opportunity_location,
        input.include_phone,
    );
    validate_profile_fields(&fields, state.environment)?;
    let resume = write_resume(state, &profile, application_id).await?;

    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/prepare",
            Some(json!({
                "site": input.site,
                "url": target,
                "ref": application_id.to_string(),
                "fields": fields,
                "resumePath": resume,
            })),
        )
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    let mut value = value;
    if value.get("blocked").and_then(Value::as_bool) == Some(true) {
        let reason = value
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("the site stopped the browser");
        return Err(ApiError::unprocessable(
            "browser",
            format!(
                "{reason}. Finish this application by hand; the browser did not submit anything"
            ),
            state.environment,
        )
        .with_code("browser_blocked"));
    }
    if let Some(draft) = value.get_mut("draft") {
        draft["application"] = json!({
            "id": application.id.to_string(),
            "company": application.company,
            "role": application.role,
        });
        if let Some(path) = draft.get("screenshot").and_then(Value::as_str) {
            let name = path.rsplit('/').next().unwrap_or(path);
            draft["screenshotUrl"] = json!(format!("/api/browser/screenshots/{name}"));
        }
    }
    Ok(value)
}

/// Queue one preparation for the background runner. It still opens the same
/// visible browser and never submits; this only moves the wait out of the request.
pub async fn queue_prepare(
    State(state): State<AppState>,
    ValidJson(input): ValidJson<PrepareInput>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let resolved = resolve_prepare_target(&state, &input).await?;
    let profile_repo = crate::routes_profile::profile_repo(&state)?;
    let profile = profile_repo.get().await?;
    let fields = fields_from_profile(
        &profile,
        &resolved.opportunity_location,
        input.include_phone,
    );
    validate_profile_fields(&fields, state.environment)?;

    let application_id = resolved.application.id;
    let payload = career_os_jobs::JobPayload::prepare_application(
        application_id,
        input.site,
        input.url,
        input.include_phone,
    );
    let payload = serde_json::to_value(payload).map_err(|error| {
        ApiError::new(
            Error::Internal(format!("prepare job payload: {error}")),
            state.environment,
        )
    })?;
    let jobs = career_os_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
    let job_id = jobs
        .enqueue_at_for(
            career_os_core::enums::JobKind::PrepareApplication,
            payload,
            state.now(),
            format!("prepare_application:{application_id}"),
        )
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "jobId": job_id.to_string(),
            "state": "queued",
            "applicationId": application_id.to_string(),
        })),
    ))
}

pub async fn list_queue(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let jobs = career_os_db::repo_ops::SqliteJobRepo::new(state.pool.clone())
        .list_by_kind(career_os_core::enums::JobKind::PrepareApplication, 25)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(json!({ "jobs": jobs })))
}

struct ResolvedPrepare {
    application: Application,
    target: String,
    opportunity_location: String,
}

async fn resolve_prepare_target(
    state: &AppState,
    input: &PrepareInput,
) -> ApiResult<ResolvedPrepare> {
    let Some(label) = label_for(&input.site) else {
        return Err(ApiError::unprocessable(
            "site",
            "that site is not supported",
            state.environment,
        ));
    };
    let application_id = ApplicationId::parse(&input.application_id).map_err(|_| {
        ApiError::not_found("application", &input.application_id, state.environment)
    })?;
    let repo = career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    let application = repo.get(application_id).await.map_err(ApiError::from)?;

    let mut target = input.url.clone();
    let mut opportunity_location = String::new();
    let mut opportunity_url = None;
    if let Some(opportunity_id) = application.opportunity_id {
        let opportunity =
            career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone())
                .get_one(opportunity_id)
                .await
                .map_err(ApiError::from)?;
        opportunity_location = opportunity.location.unwrap_or_default();
        opportunity_url = Some(opportunity.url);
    }
    if target.is_none() {
        target = application
            .links
            .iter()
            .find(|link| site_allows(&input.site, link))
            .cloned()
            .or(opportunity_url);
    }
    let Some(target) = target else {
        return Err(ApiError::unprocessable(
            "url",
            "this application has no job URL; add one or pass the application form URL",
            state.environment,
        ));
    };
    if !site_allows(&input.site, &target) {
        return Err(ApiError::unprocessable(
            "url",
            format!("the URL is not on {label}; open the application form and copy its address"),
            state.environment,
        ));
    }
    Ok(ResolvedPrepare {
        application,
        target,
        opportunity_location,
    })
}

fn validate_profile_fields(
    fields: &Value,
    environment: career_os_core::config::Environment,
) -> ApiResult<()> {
    if fields["email"].as_str().unwrap_or_default().is_empty()
        || fields["fullName"].as_str().unwrap_or_default().is_empty()
    {
        return Err(ApiError::unprocessable(
            "profile",
            "add your name and email to the profile before preparing an application",
            environment,
        ));
    }
    Ok(())
}

fn fields_from_profile(profile: &ProfileDoc, location: &str, include_phone: bool) -> Value {
    let name = profile.contact.name.trim();
    let mut parts = name.split_whitespace();
    let first = parts.next().unwrap_or_default();
    let last = parts.collect::<Vec<_>>().join(" ");
    let links = &profile.contact.links;
    let linkedin = links
        .iter()
        .find(|link| link.to_ascii_lowercase().contains("linkedin.com"))
        .cloned()
        .unwrap_or_default();
    let github = links
        .iter()
        .find(|link| link.to_ascii_lowercase().contains("github.com"))
        .cloned()
        .unwrap_or_default();
    let website = links
        .iter()
        .find(|link| {
            let lower = link.to_ascii_lowercase();
            !lower.contains("linkedin.com") && !lower.contains("github.com")
        })
        .cloned()
        .unwrap_or_default();
    json!({
        "fullName": name,
        "firstName": first,
        "lastName": last,
        "email": profile.contact.email.trim(),
        "phone": if include_phone { profile.contact.phone.trim() } else { "" },
        "linkedin": linkedin,
        "github": github,
        "website": website,
        "location": location,
        "coverLetter": "",
    })
}

async fn write_resume(
    state: &AppState,
    profile: &ProfileDoc,
    application_id: ApplicationId,
) -> ApiResult<PathBuf> {
    let skills = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    let learned: Vec<LearnedSkill> = skills
        .into_iter()
        .filter(|skill| skill.status == career_os_core::enums::SkillStatus::Done)
        .map(|skill| LearnedSkill {
            name: skill.name,
            completed_at: skill.completed_at,
        })
        .collect();
    let resume = build_resume(
        profile,
        &learned,
        ResumeOptions {
            include_phone: profile.contact.phone_include,
            include_marks: false,
            include_photo: false,
        },
        &state.today().to_string(),
    );
    let bytes = career_os_core::resume_export::to_pdf(&resume).map_err(|error| {
        ApiError::new(
            Error::Internal(format!("resume PDF: {error}")),
            state.environment,
        )
    })?;
    let data_dir = state.config.resolve_data_dir().map_err(|error| {
        ApiError::new(
            Error::Internal(format!("data directory: {error}")),
            state.environment,
        )
    })?;
    let dir = data_dir.join("browser").join("resumes");
    std::fs::create_dir_all(&dir).map_err(|error| {
        ApiError::new(
            Error::Internal(format!("resume directory: {error}")),
            state.environment,
        )
    })?;
    restrict_dir(&dir);
    let path = dir.join(format!("{application_id}.pdf"));
    std::fs::write(&path, bytes).map_err(|error| {
        ApiError::new(
            Error::Internal(format!("resume file: {error}")),
            state.environment,
        )
    })?;
    restrict_file(&path);
    Ok(path)
}

fn restrict_dir(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

fn restrict_file(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

pub async fn discard(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> ApiResult<Json<Value>> {
    if !valid_draft_id(&id) {
        return Err(ApiError::not_found("draft", &id, state.environment));
    }
    let value = state
        .browser
        .call(&state.config, "DELETE", &format!("/drafts/{id}"), None)
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    Ok(Json(value))
}

fn valid_draft_id(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
}

pub async fn submit(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
    ValidJson(input): ValidJson<SubmitInput>,
) -> ApiResult<Json<Value>> {
    if !input.confirm {
        return Err(ApiError::unprocessable(
            "confirm",
            "submitting an application needs explicit confirmation",
            state.environment,
        ));
    }
    let application_id = ApplicationId::parse(&input.application_id).map_err(|_| {
        ApiError::not_found("application", &input.application_id, state.environment)
    })?;
    let repo = career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    repo.get(application_id).await.map_err(ApiError::from)?;
    let value = state
        .browser
        .call(
            &state.config,
            "POST",
            "/submit",
            Some(json!({"draftId": id, "ref": application_id.to_string()})),
        )
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    let mut value = value;
    for key in ["screenshot", "beforeScreenshot"] {
        if let Some(path) = value.get(key).and_then(Value::as_str) {
            let name = path.rsplit('/').next().unwrap_or(path);
            value[format!("{key}Url")] = json!(format!("/api/browser/screenshots/{name}"));
        }
    }
    let confirmed = value.get("confirmed").and_then(Value::as_bool) == Some(true);
    if confirmed {
        let patch = career_os_core::models::ApplicationPatch {
            status: Some(career_os_core::enums::ApplicationStatus::Applied),
            force: Some(true),
            ..Default::default()
        };
        let updated = repo
            .patch(application_id, &patch)
            .await
            .map_err(ApiError::from)?;
        value["application"] = json!({
            "id": updated.id.to_string(),
            "status": updated.status.as_str(),
        });
        return Ok(Json(value));
    }
    Ok(Json(value))
}

pub async fn screenshot(
    State(state): State<AppState>,
    AxumPath(name): AxumPath<String>,
) -> ApiResult<Response> {
    if !valid_screenshot_name(&name) {
        return Err(ApiError::not_found("screenshot", name, state.environment));
    }
    let bytes = state
        .browser
        .bytes(&state.config, &worker_path(&format!("/screenshots/{name}")))
        .await
        .map_err(|error| bridge_error(error, state.environment))?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}

fn valid_screenshot_name(name: &str) -> bool {
    let stem = name.trim_end_matches(".jpg");
    name.ends_with(".jpg")
        && !stem.is_empty()
        && stem.chars().all(|ch| ch.is_ascii_hexdigit() || ch == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_hosts_are_offered() {
        assert!(site_allows(
            "greenhouse",
            "https://boards.greenhouse.io/acme/jobs/123"
        ));
        assert!(site_allows("lever", "https://jobs.lever.co/acme/123"));
        assert!(site_allows(
            "workday",
            "https://acme.wd1.myworkdayjobs.com/en-US/jobs/123"
        ));
        assert!(!site_allows("greenhouse", "https://evil.example/acme"));
        assert!(!site_allows(
            "greenhouse",
            "http://boards.greenhouse.io/acme"
        ));
        assert!(!site_allows(
            "lever",
            "https://jobs.lever.co.evil.example/1"
        ));
        assert!(!site_allows(
            "workday",
            "https://myworkdayjobs.com.evil.example/1"
        ));
    }

    #[test]
    fn profile_fields_are_deterministic_and_do_not_invent_answers() {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "Ada Lovelace".into();
        profile.contact.email = "ada@example.com".into();
        profile.contact.phone = "+1 555 0100".into();
        profile.contact.links = vec![
            "https://linkedin.com/in/ada".into(),
            "https://github.com/ada".into(),
        ];
        let fields = fields_from_profile(&profile, "London", false);
        assert_eq!(fields["firstName"], "Ada");
        assert_eq!(fields["lastName"], "Lovelace");
        assert_eq!(fields["phone"], "");
        assert_eq!(fields["linkedin"], "https://linkedin.com/in/ada");
        assert_eq!(fields["github"], "https://github.com/ada");
        assert_eq!(fields["location"], "London");
        assert_eq!(fields["coverLetter"], "");
    }

    #[test]
    fn screenshot_names_are_narrow() {
        assert!(valid_screenshot_name("a1b2c3.jpg"));
        assert!(!valid_screenshot_name("../secret.jpg"));
        assert!(!valid_screenshot_name("a1b2c3.png"));
    }
}

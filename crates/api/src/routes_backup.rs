//! Settings → Backup: encrypted backups in the user's own Google Drive.
//!
//! The design in one paragraph: a backup is a small portable bundle —
//! the database and `secret.key`, packed into a minimal archive and
//! encrypted under a passphrase the user chooses (see
//! `place_me_core::backup`). The bundle is uploaded to a
//! `Place Me Backups` folder in the user's Drive through the Drive
//! `appDataFolder` scope, so the app can only ever see files it created
//! and revoking the app in Google's account settings cuts off all
//! access. Restore downloads a bundle, checks its manifest, and hands
//! the files to `restore.sh`, which swaps the database while the stack
//! is stopped and restarts it — the same stop/swap/start discipline the
//! self-updater uses, because swapping a live SQLite file under a
//! running pool is how databases get corrupted.
//!
//! Google login is OAuth2 with a user-supplied client (Google requires
//! every app to register its own client id/secret; there is no generic
//! "sign in with Google" a local app can borrow). The authorization
//! code flow runs against a loopback redirect on this server, exactly
//! like the desktop-app flow Google documents: the browser signs in at
//! `accounts.google.com`, Google redirects to
//! `http://127.0.0.1:<port>/settings/backup/callback`, and this server
//! exchanges the code for a refresh token. The refresh token is stored
//! sealed with the other settings; the status endpoint returns only
//! derived state, never a credential.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::str::FromStr;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use place_me_core::backup::{BackupSettings, BUNDLE_FORMAT};
use place_me_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DRIVE_FILES_URL: &str = "https://www.googleapis.com/drive/v3/files";
const DRIVE_UPLOAD_URL: &str = "https://www.googleapis.com/upload/drive/v3/files";
const DRIVE_SCOPE_APPDATA: &str = "https://www.googleapis.com/auth/drive.appdata";
const DRIVE_FOLDER_NAME: &str = "Place Me Backups";
const BACKUP_FILE_PREFIX: &str = "place-me-backup-";
const BACKUP_FILE_SUFFIX: &str = ".pmbak";
/// Backups kept in Drive. Older ones are deleted after a successful
/// upload, so the folder stays a recovery tool rather than an archive
/// of every week forever.
const KEEP_BACKUPS: usize = 5;
const DRIVE_TIMEOUT: Duration = Duration::from_secs(120);
const MIN_PASSPHRASE_CHARS: usize = 8;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/settings/backup", get(status).post(save_settings))
        .route("/settings/backup/connect", get(connect_url))
        .route("/settings/backup/callback", get(oauth_callback))
        .route("/settings/backup/disconnect", post(disconnect))
        .route("/settings/backup/now", post(backup_now))
        .route("/settings/backup/list", get(list_backups))
        .route("/settings/backup/download/{id}", get(download_backup))
        .route("/settings/backup/restore", post(restore_backup))
        .route("/settings/backup/restore/apply", post(apply_restore))
        .route("/settings/backup/restore-file", post(restore_file))
}

/// What the Settings → Backup panel shows. Derived state only: no
/// client secret, no refresh token, ever.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub has_credentials: bool,
    pub connected: bool,
    pub account_email: Option<String>,
    pub cadence: String,
    pub last_backup_at: Option<String>,
    pub last_backup_file: Option<String>,
    pub last_error: Option<String>,
    /// Set when a staged restore is waiting to be applied (or failed
    /// staging). Shown as a banner so a restart is never a surprise.
    pub pending_restore: Option<PendingRestoreInfo>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRestoreInfo {
    pub file: String,
    pub created_at: String,
    pub app_version: String,
    pub staged_at: String,
}

fn status_body(state: &AppState, settings: &BackupSettings) -> BackupStatus {
    BackupStatus {
        has_credentials: settings.has_client_credentials(),
        connected: settings.is_connected(),
        account_email: settings.google_account_email.clone(),
        cadence: settings.cadence.as_str().to_string(),
        last_backup_at: settings.last_backup_at.map(|s| {
            chrono::DateTime::from_timestamp(s, 0)
                .map(place_me_core::dates::to_wire)
                .unwrap_or_default()
        }),
        last_backup_file: settings.last_backup_file.clone(),
        last_error: settings.last_error.clone(),
        pending_restore: pending_restore_info(state),
    }
}

async fn status(State(state): State<AppState>) -> ApiResult<Json<BackupStatus>> {
    let settings = state.effective_backup();
    Ok(Json(status_body(&state, &settings)))
}

/// Loads the sealed backup blob and decodes it. `None` when nothing
/// valid is stored (never configured, or a blob sealed under a
/// different `secret.key` — which reads as "not configured" rather
/// than an error, so a restored database without its key file still
/// boots).
pub async fn load_sealed_backup(state: &AppState) -> Option<BackupSettings> {
    let sealed = place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
        .backup_settings_sealed()
        .await
        .ok()
        .flatten()?;
    let plain = place_me_db::secret_box::open(&state.secret_key, &sealed).ok()?;
    serde_json::from_str(&plain).ok()
}

/// Seal + persist + apply immediately. The single writer every backup
/// settings change goes through, so the in-memory copy and the stored
/// blob can never disagree.
async fn persist_backup(state: &AppState, settings: &BackupSettings) -> Result<(), ApiError> {
    let plain = serde_json::to_string(settings)
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    let sealed =
        place_me_db::secret_box::seal(&state.secret_key, &plain).map_err(ApiError::from)?;
    place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
        .set_backup_settings_sealed(Some(&sealed))
        .await
        .map_err(ApiError::from)?;
    state.set_backup(settings.clone());
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupSettingsInput {
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub cadence: Option<String>,
}

/// `POST /settings/backup` — save the Google client credentials and/or
/// the cadence. Absent fields keep current values; sending null (or a
/// blank) for a credential clears it, and clearing the secret revokes
/// the connection too (a refresh token without its client is dead).
#[allow(clippy::too_many_lines)]
async fn save_settings(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<BackupSettingsInput>,
) -> ApiResult<Json<BackupStatus>> {
    let mut settings = state.effective_backup();
    let clears_connection = clear_credential(
        &mut settings.google_client_id,
        input.google_client_id.as_deref(),
    ) | clear_credential(
        &mut settings.google_client_secret,
        input.google_client_secret.as_deref(),
    );
    if clears_connection {
        settings.google_refresh_token = None;
        settings.google_account_email = None;
        settings.drive_folder_id = None;
        // A dead token must not be forgotten by the access-token cache.
        if let Ok(mut access) = state.google_access.lock() {
            *access = None;
        }
    }
    if let Some(cadence_raw) = input
        .cadence
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        settings.cadence =
            place_me_core::backup::BackupCadence::parse(cadence_raw).ok_or_else(|| {
                ApiError::new(
                    Error::validation(
                        "backup",
                        "cadence",
                        format!(
                            "unknown cadence `{cadence_raw}`; expected manual, weekly or monthly"
                        ),
                    ),
                    state.environment,
                )
                .with_status(StatusCode::UNPROCESSABLE_ENTITY)
            })?;
    }
    persist_backup(&state, &settings).await?;
    Ok(Json(status_body(&state, &settings)))
}

/// Applies one credential field from the request: `Some(non-empty)`
/// replaces, `Some("")`/null clears, `None` (absent) keeps. Returns
/// true when a previously-set value was cleared so the caller can drop
/// the dependent connection state.
fn clear_credential(slot: &mut Option<String>, incoming: Option<&str>) -> bool {
    match incoming {
        Some(v) if v.trim().is_empty() => {
            let had = slot.is_some();
            *slot = None;
            had
        }
        Some(v) => {
            *slot = Some(v.trim().to_string());
            false
        }
        None => false,
    }
}

fn loopback_origin(state: &AppState) -> String {
    // The redirect URI must name the address the browser can reach this
    // server at. Loopback bind (the default) makes that the bind
    // address. Behind Tailscale Serve the public origin is the one
    // Google can reach back… it cannot: Google redirects the *browser*,
    // so any origin the browser can open works, including the public
    // one. Prefer the public origin when set, else loopback.
    if let Some(origin) = state.effective_public_origin() {
        return origin.trim_end_matches('/').to_string();
    }
    format!("http://127.0.0.1:{}", state.config.bind.port())
}

fn redirect_uri(state: &AppState) -> String {
    format!("{}/settings/backup/callback", loopback_origin(state))
}

/// `GET /settings/backup/connect` — build the Google sign-in URL.
/// Requires saved client credentials; the `state` value is single-use
/// and consumed by the callback, so a stale or forged callback cannot
/// attach an account.
async fn connect_url(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let settings = state.effective_backup();
    let Some(client_id) = settings
        .google_client_id
        .clone()
        .filter(|v| !v.trim().is_empty())
    else {
        return Err(ApiError::new(
            Error::validation(
                "backup",
                "googleClientId",
                "save your Google client ID and secret first (see the setup steps in this panel)",
            ),
            state.environment,
        )
        .with_status(StatusCode::UNPROCESSABLE_ENTITY)
        .with_code("backup_credentials_missing"));
    };

    let mut state_bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut state_bytes).map_err(
        |_| {
            ApiError::new(
                Error::Internal("system random source unavailable".into()),
                state.environment,
            )
        },
    )?;
    let oauth_state = hex_encode(&state_bytes);
    if let Ok(mut set) = state.oauth_states.lock() {
        set.insert(oauth_state.clone());
        if set.len() > 16 {
            // Keep the set tiny: an abandoned connect click must not
            // accumulate forever. FIFO is fine for a single-user app.
            let oldest = set.iter().next().cloned();
            if let Some(oldest) = oldest {
                set.remove(&oldest);
            }
        }
    }

    let mut params = [
        ("client_id".to_string(), client_id),
        ("redirect_uri".to_string(), redirect_uri(&state)),
        ("response_type".to_string(), "code".to_string()),
        ("scope".to_string(), DRIVE_SCOPE_APPDATA.to_string()),
        ("access_type".to_string(), "offline".to_string()),
        ("prompt".to_string(), "consent".to_string()),
        ("state".to_string(), oauth_state),
    ];
    params.sort_by(|a, b| a.0.cmp(&b.0));
    let query = params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    Ok(Json(serde_json::json!({
        "url": format!("{GOOGLE_AUTH_URL}?{query}"),
    })))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// `GET /settings/backup/callback` — Google redirects the browser here
/// after sign-in. Exchanges the code, stores the refresh token sealed,
/// and answers a small human page (not JSON: the reader landing here
/// from Google is a person, and the panel polls status for the truth).
async fn oauth_callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> impl IntoResponse {
    match finish_oauth_callback(&state, &query).await {
        Ok(()) => Html(callback_page(
            "Google Drive connected",
            "Place Me is connected. You can close this tab and go back to Settings → Backup.",
        )),
        Err(message) => Html(callback_page(
            "Connection failed",
            &format!("{message} Close this tab and try again from Settings → Backup."),
        )),
    }
}

async fn finish_oauth_callback(state: &AppState, query: &CallbackQuery) -> Result<(), String> {
    if let Some(error) = &query.error {
        return Err(format!("Google reported: {error}."));
    }
    let Some(code) = query.code.clone() else {
        return Err("Google did not return a code.".into());
    };
    let Some(oauth_state) = query.state.clone() else {
        return Err("missing state; start the connection again from Settings.".into());
    };
    let consumed = {
        let mut set = state
            .oauth_states
            .lock()
            .map_err(|_| "internal state lock failed".to_string())?;

        set.remove(&oauth_state)
    };
    if !consumed {
        return Err(
            "this sign-in link is stale or was already used; start again from Settings.".into(),
        );
    }

    let mut settings = state.effective_backup();
    let client_id = settings
        .google_client_id
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("no client ID is saved; paste one in Settings first.")?;
    let client_secret = settings
        .google_client_secret
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("no client secret is saved; paste one in Settings first.")?;

    let tokens = exchange_code(
        state,
        &client_id,
        &client_secret,
        &code,
        &redirect_uri(state),
    )
    .await?;
    let refresh = tokens
        .refresh_token
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("Google did not return a refresh token; remove the app from your Google account and connect again.")?;

    settings.google_refresh_token = Some(refresh);
    settings.drive_folder_id = None;
    settings.last_error = None;
    // The best email we can offer without another scope: the token
    // response has none, so look it up with the new access token when
    // Google cooperates, and leave it unset otherwise.
    if let Some(access) = &tokens.access_token {
        if let Some(email) = fetch_account_email(state, access).await {
            settings.google_account_email = Some(email);
        }
        if let Ok(mut slot) = state.google_access.lock() {
            *slot = Some((access.clone(), state.now().timestamp() + 50 * 60));
        }
    }
    persist_backup(state, &settings)
        .await
        .map_err(|e| e.text())?;
    Ok(())
}

fn callback_page(title: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>{title} · Place Me</title></head>\
         <body style=\"font-family:system-ui,sans-serif;max-width:34rem;margin:4rem auto;padding:0 1rem;line-height:1.5\">\
         <h1 style=\"font-size:1.25rem\">{title}</h1><p>{}</p></body></html>",
        html_escape(body)
    )
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

async fn exchange_code(
    state: &AppState,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect: &str,
) -> Result<TokenResponse, String> {
    let form = [
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("code", code),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect),
    ]
    .iter()
    .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
    .collect::<Vec<_>>()
    .join("&");
    let response = state
        .http
        .post(GOOGLE_TOKEN_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .timeout(DRIVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not reach Google to finish sign-in: {e}"))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| format!("could not read Google's sign-in reply: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "Google refused the sign-in exchange (HTTP {}). Check the client ID and secret in Settings.",
            status.as_u16()
        ));
    }
    serde_json::from_str(&body).map_err(|_| "Google's reply was not understood.".to_string())
}

async fn refresh_access_token(
    state: &AppState,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<TokenResponse, String> {
    let form = [
        ("client_id", client_id),
        ("client_secret", client_secret),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ]
    .iter()
    .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
    .collect::<Vec<_>>()
    .join("&");
    let response = state
        .http
        .post(GOOGLE_TOKEN_URL)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form)
        .timeout(DRIVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not reach Google: {e}"))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| format!("could not read Google's reply: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "Google refused to refresh the connection (HTTP {}). Sign in again from Settings → Backup.",
            status.as_u16()
        ));
    }
    serde_json::from_str(&body).map_err(|_| "Google's reply was not understood.".to_string())
}

async fn fetch_account_email(state: &AppState, access_token: &str) -> Option<String> {
    let response = state
        .http
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(access_token)
        .timeout(DRIVE_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let body = response.text().await.ok()?;
    let value: serde_json::Value = serde_json::from_str(&body).ok()?;
    value
        .get("email")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// A usable Google access token: the in-memory one while it is fresh,
/// else a fresh mint from the refresh token (cached the same way).
/// The refresh token itself never leaves this function by value.
async fn access_token(state: &AppState, settings: &BackupSettings) -> Result<String, String> {
    {
        let guard = state
            .google_access
            .lock()
            .map_err(|_| "internal state lock failed".to_string())?;
        if let Some((token, expires_at)) = &*guard {
            if *expires_at > state.now().timestamp() + 60 {
                return Ok(token.clone());
            }
        }
    }
    let client_id = settings
        .google_client_id
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("no Google client ID is saved")?;
    let client_secret = settings
        .google_client_secret
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("no Google client secret is saved")?;
    let refresh = settings
        .google_refresh_token
        .clone()
        .filter(|v| !v.trim().is_empty())
        .ok_or("Google Drive is not connected")?;
    let tokens = refresh_access_token(state, &client_id, &client_secret, &refresh).await?;
    let access = tokens
        .access_token
        .filter(|v| !v.trim().is_empty())
        .ok_or("Google did not return an access token")?;
    let ttl = tokens.expires_in.unwrap_or(3600).clamp(60, 7200);
    if let Ok(mut slot) = state.google_access.lock() {
        *slot = Some((access.clone(), state.now().timestamp() + ttl - 60));
    }
    Ok(access)
}

/// `POST /settings/backup/disconnect` — forget the Google connection.
/// The app's grant in the user's Google account should also be revoked
/// there; this only drops what this install stored.
async fn disconnect(State(state): State<AppState>) -> ApiResult<Json<BackupStatus>> {
    let mut settings = state.effective_backup();
    settings.google_refresh_token = None;
    settings.google_account_email = None;
    settings.drive_folder_id = None;
    settings.last_error = None;
    if let Ok(mut access) = state.google_access.lock() {
        *access = None;
    }
    persist_backup(&state, &settings).await?;
    Ok(Json(status_body(&state, &settings)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupNowInput {
    pub passphrase: String,
}

/// `POST /settings/backup/now` — one encrypted bundle to Drive, now.
/// The passphrase is used only to encrypt this bundle; it is never
/// stored, so a scheduler-run backup still needs the user's manual
/// action unless they keep the passphrase in a password manager and
/// run it on demand. (Automatic backups by cadence use the same
/// endpoint logic but require a remembered passphrase — see the
/// scheduler note in `backup_scheduler`.)
async fn backup_now(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<BackupNowInput>,
) -> ApiResult<Json<serde_json::Value>> {
    check_passphrase(&input.passphrase, &state)?;
    match run_backup(&state, &input.passphrase, true).await {
        Ok(summary) => Ok(Json(summary)),
        Err(message) => Err(backup_error(&state, &message)),
    }
}

fn check_passphrase(passphrase: &str, state: &AppState) -> ApiResult<()> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(ApiError::new(
            Error::validation(
                "backup",
                "passphrase",
                format!("choose a backup passphrase of at least {MIN_PASSPHRASE_CHARS} characters; you will need it to restore"),
            ),
            state.environment,
        )
        .with_status(StatusCode::UNPROCESSABLE_ENTITY));
    }
    Ok(())
}

fn backup_error(state: &AppState, message: &str) -> ApiError {
    ApiError::new(Error::Internal(message.to_string()), state.environment)
        .with_status(StatusCode::BAD_GATEWAY)
        .with_code("backup_failed")
}

/// Runs one backup end to end: pack, encrypt, upload, prune, record.
/// `manual` distinguishes the settings button from the scheduler only
/// for the response shape; the work is identical. The semaphore makes
/// the two callers mutually exclusive without a lock held across I/O.
pub(crate) async fn run_backup(
    state: &AppState,
    passphrase: &str,
    _manual: bool,
) -> Result<serde_json::Value, String> {
    let permit = state
        .backup_running
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| "backup lock closed".to_string())?;

    let settings = state.effective_backup();
    if !settings.is_connected() {
        return Err("Google Drive is not connected. Connect it above first.".into());
    }
    // Stamp "started" before the upload so a crash mid-upload cannot
    // make the scheduler retry every minute.
    let started_at = state.now().timestamp();
    let mut updating = settings.clone();
    updating.last_backup_started_at = Some(started_at);
    persist_backup(state, &updating)
        .await
        .map_err(|e| e.text())?;

    let bundle = match build_bundle(state).await {
        Ok(bundle) => bundle,
        Err(message) => {
            record_backup_error(state, &message).await;
            return Err(message);
        }
    };
    let encrypted = match place_me_core::backup::encrypt_bundle(passphrase, &bundle) {
        Ok(bytes) => bytes,
        Err(message) => {
            record_backup_error(state, &message).await;
            return Err(message);
        }
    };

    let file_name = format!(
        "{BACKUP_FILE_PREFIX}{}{BACKUP_FILE_SUFFIX}",
        state.now().format("%Y%m%dT%H%M%SZ")
    );
    let result = match upload_bundle(state, &encrypted, &file_name).await {
        Ok(()) => {
            let mut done = state.effective_backup();
            done.last_backup_at = Some(state.now().timestamp());
            done.last_backup_file = Some(file_name.clone());
            done.last_error = None;
            done.last_backup_started_at = Some(started_at);
            let _ = persist_backup(state, &done).await;
            // Prune best-effort: a failed prune never un-does a good backup.
            let _ = prune_drive_backups(state).await;
            Ok(serde_json::json!({
                "ok": true,
                "file": file_name,
                "bytes": encrypted.len(),
                "at": place_me_core::dates::to_wire(state.now()),
            }))
        }
        Err(message) => {
            record_backup_error(state, &message).await;
            Err(message)
        }
    };
    // `permit` drops here, releasing the next caller.
    drop(permit);
    result
}

async fn record_backup_error(state: &AppState, message: &str) {
    let mut settings = state.effective_backup();
    settings.last_error = Some(message.chars().take(300).collect());
    let _ = persist_backup(state, &settings).await;
}

/// Packs `place-me.db` (a consistent VACUUM INTO copy) and `secret.key`
/// into the minimal archive the bundle format wraps:
///
/// ```text
/// manifest_len (4, BE) | manifest JSON | entry(name_len,name,data_len,data)…
/// ```
async fn build_bundle(state: &AppState) -> Result<Vec<u8>, String> {
    let data_dir = state
        .data_dir
        .clone()
        .or_else(|| state.config.resolve_data_dir().ok())
        .ok_or("no data directory is configured")?;
    let db_path = data_dir.join("place-me.db");
    if !db_path.is_file() {
        return Err("there is no database to back up yet".into());
    }
    let staging = data_dir.join("backups").join("staging");
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("could not prepare backup staging: {e}"))?;
    let copy_path = staging.join("place-me.db");
    let _ = std::fs::remove_file(&copy_path);
    // VACUUM INTO on a fresh one-connection pool over the live file:
    // same technique as the pre-migration backup, so the copy is a
    // consistent snapshot even while the server is running.
    let url = format!("sqlite://{}", db_path.display());
    let options = sqlx::sqlite::SqliteConnectOptions::from_str(&url)
        .map_err(|e| format!("invalid database path: {e}"))?
        .create_if_missing(false);
    let _ = &options;
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|e| format!("could not open the database for backup: {e}"))?;
    let target = copy_path.display().to_string();
    sqlx::query("VACUUM INTO ?")
        .bind(&target)
        .execute(&pool)
        .await
        .map_err(|e| format!("database copy for backup failed: {e}"))?;
    pool.close().await;

    let key_path = data_dir.join("secret.key");
    let key_bytes = std::fs::read(&key_path)
        .map_err(|e| format!("could not read secret.key for backup: {e}"))?;

    let manifest = place_me_core::backup::BackupManifest {
        format: BUNDLE_FORMAT,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: place_me_core::dates::to_wire(state.now()),
        files: vec!["place-me.db".into(), "secret.key".into()],
    };
    let manifest_json = serde_json::to_vec(&manifest)
        .map_err(|e| format!("could not write backup manifest: {e}"))?;

    let db_bytes =
        std::fs::read(&copy_path).map_err(|e| format!("could not read the database copy: {e}"))?;
    let _ = std::fs::remove_file(&copy_path);

    let mut out = Vec::new();
    out.extend_from_slice(&(manifest_json.len() as u32).to_be_bytes());
    out.extend_from_slice(&manifest_json);
    write_entry(&mut out, "place-me.db", &db_bytes);
    write_entry(&mut out, "secret.key", &key_bytes);
    Ok(out)
}

fn write_entry(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    out.extend_from_slice(&(name.len() as u32).to_be_bytes());
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
}

/// Unpacks a decrypted bundle. Returns the manifest and the file bytes
/// keyed by entry name. Length-prefixed parsing with checked bounds:
/// every length in a hostile file is a claim, not a fact.
fn unpack_bundle(
    bytes: &[u8],
) -> Result<
    (
        place_me_core::backup::BackupManifest,
        HashMap<String, Vec<u8>>,
    ),
    String,
> {
    let mut pos = 0usize;
    let read_u32 = |pos: &mut usize| -> Result<u32, String> {
        if bytes.len() < *pos + 4 {
            return Err("backup archive is truncated".into());
        }
        let value = u32::from_be_bytes([
            bytes[*pos],
            bytes[*pos + 1],
            bytes[*pos + 2],
            bytes[*pos + 3],
        ]);
        *pos += 4;
        Ok(value)
    };
    let manifest_len = read_u32(&mut pos)? as usize;
    if bytes.len() < pos + manifest_len {
        return Err("backup archive is truncated".into());
    }
    let manifest: place_me_core::backup::BackupManifest =
        serde_json::from_slice(&bytes[pos..pos + manifest_len])
            .map_err(|_| "backup manifest is unreadable".to_string())?;
    pos += manifest_len;

    let mut files = HashMap::new();
    while pos < bytes.len() {
        let name_len = read_u32(&mut pos)? as usize;
        if name_len == 0 || name_len > 255 || bytes.len() < pos + name_len {
            return Err("backup archive entry is corrupt".into());
        }
        let name = String::from_utf8_lossy(&bytes[pos..pos + name_len]).into_owned();
        pos += name_len;
        // Only the two known entries are ever read back. Anything else
        // is skipped by length — never written to disk by name.
        let data_len = read_u32(&mut pos)? as usize;
        if bytes.len() < pos + data_len {
            return Err("backup archive is truncated".into());
        }
        let data = bytes[pos..pos + data_len].to_vec();
        pos += data_len;
        if name == "place-me.db" || name == "secret.key" {
            files.insert(name, data);
        }
    }
    Ok((manifest, files))
}

async fn upload_bundle(state: &AppState, encrypted: &[u8], file_name: &str) -> Result<(), String> {
    let settings = state.effective_backup();
    let token = access_token(state, &settings).await?;
    let folder_id = ensure_drive_folder(state, &token, &settings).await?;

    let boundary = format!("place-me-backup-{}", state.now().timestamp_millis());
    let metadata = serde_json::json!({
        "name": file_name,
        "parents": [folder_id],
    });
    let mut body: Vec<u8> = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"content-type: application/json; charset=utf-8\r\n\r\n");
    body.extend_from_slice(
        serde_json::to_string(&metadata)
            .expect("static json")
            .as_bytes(),
    );
    body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
    body.extend_from_slice(b"content-type: application/octet-stream\r\n\r\n");
    body.extend_from_slice(encrypted);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let url = format!("{DRIVE_UPLOAD_URL}?uploadType=multipart");
    let response = state
        .http
        .post(&url)
        .bearer_auth(&token)
        .header(
            "content-type",
            format!("multipart/related; boundary={boundary}"),
        )
        .body(body)
        .timeout(DRIVE_TIMEOUT * 4)
        .send()
        .await
        .map_err(|e| format!("upload to Google Drive failed: {e}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Google Drive refused the upload (HTTP {}): {}",
            status.as_u16(),
            drive_error_detail(&text)
        ));
    }
    Ok(())
}

/// Finds (or creates) the `Place Me Backups` folder in appData, and
/// remembers its id so later runs skip the search.
async fn ensure_drive_folder(
    state: &AppState,
    token: &str,
    settings: &BackupSettings,
) -> Result<String, String> {
    if let Some(id) = settings.drive_folder_id.clone().filter(|v| !v.is_empty()) {
        return Ok(id);
    }
    let query = "name='Place Me Backups' and mimeType='application/vnd.google-apps.folder' and trashed=false";
    let url = format!(
        "{DRIVE_FILES_URL}?spaces=appDataFolder&q={}&fields=files(id,name)",
        url_encode(query)
    );
    let found = drive_get_json(state, token, &url).await?;
    if let Some(files) = found.get("files").and_then(serde_json::Value::as_array) {
        if let Some(first) = files.first() {
            if let Some(id) = first.get("id").and_then(serde_json::Value::as_str) {
                let mut updated = state.effective_backup();
                updated.drive_folder_id = Some(id.to_string());
                let _ = persist_backup(state, &updated).await;
                return Ok(id.to_string());
            }
        }
    }
    let response = state
        .http
        .post(DRIVE_FILES_URL)
        .bearer_auth(token)
        .json(&serde_json::json!({
            "name": DRIVE_FOLDER_NAME,
            "mimeType": "application/vnd.google-apps.folder",
            "parents": ["appDataFolder"],
        }))
        .timeout(DRIVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not create the Drive backup folder: {e}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Google Drive refused to create the backup folder (HTTP {}): {}",
            status.as_u16(),
            drive_error_detail(&text)
        ));
    }
    let created: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| "Google's reply was not understood.".to_string())?;
    let id = created
        .get("id")
        .and_then(serde_json::Value::as_str)
        .ok_or("Google did not return a folder id")?
        .to_string();
    let mut updated = state.effective_backup();
    updated.drive_folder_id = Some(id.clone());
    let _ = persist_backup(state, &updated).await;
    Ok(id)
}

async fn drive_get_json(
    state: &AppState,
    token: &str,
    url: &str,
) -> Result<serde_json::Value, String> {
    let response = state
        .http
        .get(url)
        .bearer_auth(token)
        .timeout(DRIVE_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("could not reach Google Drive: {e}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Google Drive refused the request (HTTP {}): {}",
            status.as_u16(),
            drive_error_detail(&text)
        ));
    }
    serde_json::from_str(&text).map_err(|_| "Google's reply was not understood.".to_string())
}

fn drive_error_detail(body: &str) -> String {
    // Google error bodies carry a human message; surface a trimmed
    // slice so the Settings panel can say what actually happened.
    // The body never contains our tokens (they travel in headers).
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(message) = value
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str)
        {
            return message.chars().take(240).collect();
        }
    }
    body.chars().take(240).collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveBackupFile {
    pub id: String,
    pub name: String,
    pub created_at: Option<String>,
    pub size: Option<u64>,
}

/// `GET /settings/backup/list` — the backups in the app folder, newest
/// first. Empty (not an error) when nothing has been uploaded yet.
async fn list_backups(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let settings = state.effective_backup();
    if !settings.is_connected() {
        return Ok(Json(serde_json::json!({ "files": [] })));
    }
    match list_drive_backups(&state).await {
        Ok(files) => Ok(Json(serde_json::json!({ "files": files }))),
        Err(message) => Err(backup_error(&state, &message)),
    }
}

async fn list_drive_backups(state: &AppState) -> Result<Vec<DriveBackupFile>, String> {
    let settings = state.effective_backup();
    let token = access_token(state, &settings).await?;
    let folder_id = ensure_drive_folder(state, &token, &settings).await?;
    let query = format!("'{folder_id}' in parents and trashed=false");
    let url = format!(
        "{DRIVE_FILES_URL}?spaces=appDataFolder&q={}&orderBy=createdTime desc&pageSize=50&fields=files(id,name,createdTime,size)",
        url_encode(&query)
    );
    let body = drive_get_json(state, &token, &url).await?;
    let mut files = Vec::new();
    if let Some(items) = body.get("files").and_then(serde_json::Value::as_array) {
        for item in items {
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            if !name.starts_with(BACKUP_FILE_PREFIX) {
                continue;
            }
            files.push(DriveBackupFile {
                id: item
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                name,
                created_at: item
                    .get("createdTime")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                size: item
                    .get("size")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|v| v.parse().ok()),
            });
        }
    }
    Ok(files)
}

async fn prune_drive_backups(state: &AppState) -> Result<(), String> {
    let files = list_drive_backups(state).await?;
    if files.len() <= KEEP_BACKUPS {
        return Ok(());
    }
    let settings = state.effective_backup();
    let token = access_token(state, &settings).await?;
    for victim in files.iter().skip(KEEP_BACKUPS) {
        let _ = state
            .http
            .delete(format!("{DRIVE_FILES_URL}/{}", url_encode(&victim.id)))
            .bearer_auth(&token)
            .timeout(DRIVE_TIMEOUT)
            .send()
            .await;
    }
    Ok(())
}

/// `GET /settings/backup/download/{id}` — streams one encrypted bundle
/// down (still encrypted; the passphrase is asked at restore-apply).
async fn download_backup(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> ApiResult<axum::response::Response> {
    let settings = state.effective_backup();
    if !settings.is_connected() {
        return Err(backup_error(&state, "Google Drive is not connected"));
    }
    let token = access_token(&state, &settings)
        .await
        .map_err(|message| backup_error(&state, &message))?;
    let url = format!("{DRIVE_FILES_URL}/{}?alt=media", url_encode(&id));
    let response = state
        .http
        .get(&url)
        .bearer_auth(&token)
        .timeout(DRIVE_TIMEOUT * 4)
        .send()
        .await
        .map_err(|e| backup_error(&state, &format!("download from Google Drive failed: {e}")))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(backup_error(
            &state,
            &format!(
                "Google Drive refused the download (HTTP {}): {}",
                status.as_u16(),
                drive_error_detail(&text)
            ),
        ));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| backup_error(&state, &format!("could not read the download: {e}")))?;
    let mut response = axum::response::Response::new(axum::body::Body::from(bytes));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/octet-stream".parse().expect("static header"),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        format!("attachment; filename=\"place-me-backup-{id}.pmbak\"")
            .parse()
            .expect("static header"),
    );
    Ok(response)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreInput {
    /// Drive file id from the backup list.
    pub file_id: String,
    pub passphrase: String,
}

/// `POST /settings/backup/restore` — download + decrypt + verify, then
/// stage. Nothing about the running app changes yet: staging writes
/// the two files beside the live ones and records a progress file the
/// panel can show. Applying is the separate, explicit step.
async fn restore_backup(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<RestoreInput>,
) -> ApiResult<Json<serde_json::Value>> {
    check_passphrase(&input.passphrase, &state)?;
    let settings = state.effective_backup();
    if !settings.is_connected() {
        return Err(backup_error(&state, "Google Drive is not connected"));
    }
    let token = access_token(&state, &settings)
        .await
        .map_err(|message| backup_error(&state, &message))?;
    let url = format!("{DRIVE_FILES_URL}/{}?alt=media", url_encode(&input.file_id));
    let response = state
        .http
        .get(&url)
        .bearer_auth(&token)
        .timeout(DRIVE_TIMEOUT * 4)
        .send()
        .await
        .map_err(|e| backup_error(&state, &format!("download from Google Drive failed: {e}")))?;
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        return Err(backup_error(
            &state,
            &format!(
                "Google Drive refused the download (HTTP {}): {}",
                status.as_u16(),
                drive_error_detail(&text)
            ),
        ));
    }
    let encrypted = response
        .bytes()
        .await
        .map_err(|e| backup_error(&state, &format!("could not read the download: {e}")))?;
    stage_restore(&state, &encrypted, &input.passphrase)
        .await
        .map(Json)
        .map_err(|message| backup_error(&state, &message))
}

/// `POST /settings/backup/restore-file` — same staging, but from an
/// uploaded bundle file (the offline path: a backup downloaded earlier,
/// or carried on a USB stick). The body is the raw `.pmbak` file.
async fn restore_file(
    State(state): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<HashMap<String, String>>,
    body: axum::body::Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let passphrase = query.get("passphrase").cloned().unwrap_or_default();
    check_passphrase(&passphrase, &state)?;
    if body.len() > place_me_core::backup::MAX_BUNDLE_BYTES {
        return Err(ApiError::new(
            Error::validation("backup", "file", "the backup file is too large"),
            state.environment,
        )
        .with_status(StatusCode::PAYLOAD_TOO_LARGE));
    }
    stage_restore(&state, &body, &passphrase)
        .await
        .map(Json)
        .map_err(|message| backup_error(&state, &message))
}

fn restore_dir(state: &AppState) -> Result<PathBuf, String> {
    let data_dir = state
        .data_dir
        .clone()
        .or_else(|| state.config.resolve_data_dir().ok())
        .ok_or("no data directory is configured")?;
    Ok(data_dir.join("restore-staging"))
}

fn pending_restore_info(state: &AppState) -> Option<PendingRestoreInfo> {
    let dir = restore_dir(state).ok()?;
    let manifest_path = dir.join("manifest.json");
    let raw = std::fs::read_to_string(&manifest_path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    Some(PendingRestoreInfo {
        file: value.get("file")?.as_str()?.to_string(),
        created_at: value.get("createdAt")?.as_str()?.to_string(),
        app_version: value.get("appVersion")?.as_str()?.to_string(),
        staged_at: value.get("stagedAt")?.as_str()?.to_string(),
    })
}

/// Decrypts, verifies, and stages a bundle for the apply step. The
/// database copy is opened once to prove it is a real Place Me
/// database at the current schema before anything is staged — a
/// restore that fails here fails cheaply, with the app untouched.
async fn stage_restore(
    state: &AppState,
    encrypted: &[u8],
    passphrase: &str,
) -> Result<serde_json::Value, String> {
    let plain = place_me_core::backup::decrypt_bundle(passphrase, encrypted)?;
    let (manifest, files) = unpack_bundle(&plain)?;
    if manifest.format != BUNDLE_FORMAT {
        return Err(format!(
            "this backup uses format {}, but this app reads format {BUNDLE_FORMAT}",
            manifest.format
        ));
    }
    let db_bytes = files
        .get("place-me.db")
        .ok_or("the backup does not contain a database".to_string())?;
    let key_bytes = files
        .get("secret.key")
        .ok_or("the backup does not contain secret.key".to_string())?;
    if key_bytes.len() != 64 {
        return Err("the backup's secret.key is the wrong size; refusing to stage it".into());
    }

    let dir = restore_dir(state)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not prepare restore staging: {e}"))?;
    let staged_db = dir.join("place-me.db");
    std::fs::write(&staged_db, db_bytes)
        .map_err(|e| format!("could not stage the restored database: {e}"))?;

    // Prove the staged copy opens and carries the current schema.
    // `pool::open` migrates, so an older-format backup still stages —
    // the first post-restore boot runs the same migrations it would
    // on any upgrade.
    let pool = place_me_db::pool::open(&format!("sqlite://{}", staged_db.display()), 1)
        .await
        .map_err(|e| format!("the backup database could not be opened: {e}"))?;
    let current = place_me_db::pool::migrations_current(&pool).await;
    pool.close().await;
    if !current.unwrap_or(false) && manifest.format == BUNDLE_FORMAT {
        // An older schema is fine (migrations run on boot); a file that
        // is not a Place Me database at all is not. The discriminator
        // is whether the migrations table exists after open.
        let probe = sqlx::SqlitePool::connect(&format!("sqlite://{}", staged_db.display()))
            .await
            .map_err(|e| format!("could not verify the backup database: {e}"))?;
        let has_schema: bool = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='_sqlx_migrations'",
        )
        .fetch_one(&probe)
        .await
        .unwrap_or(0)
            > 0;
        probe.close().await;
        if !has_schema {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("this file is not a Place Me database".into());
        }
    }

    std::fs::write(dir.join("secret.key"), key_bytes)
        .map_err(|e| format!("could not stage secret.key: {e}"))?;
    let record = serde_json::json!({
        "file": format!("place-me-backup-{}.pmbak", manifest.created_at),
        "createdAt": manifest.created_at,
        "appVersion": manifest.app_version,
        "stagedAt": place_me_core::dates::to_wire(state.now()),
    });
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_string(&record).expect("static json"),
    )
    .map_err(|e| format!("could not record the staged restore: {e}"))?;

    Ok(serde_json::json!({
        "staged": true,
        "createdAt": manifest.created_at,
        "appVersion": manifest.app_version,
        "files": manifest.files,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyRestoreInput {
    /// Must be exactly "RESTORE MY DATA" — the same typed-confirmation
    /// discipline as the data reset, because apply replaces the
    /// database wholesale (after taking a pre-restore copy).
    pub confirmation: String,
}

pub const RESTORE_CONFIRMATION: &str = "RESTORE MY DATA";

/// `POST /settings/backup/restore/apply` — starts the detached restore
/// script, which stops the stack, backs up the current database
/// beside it, swaps in the staged files, and starts everything again.
/// The response comes back before the restart; the panel polls status
/// until the new server answers.
async fn apply_restore(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<ApplyRestoreInput>,
) -> ApiResult<(StatusCode, Json<serde_json::Value>)> {
    if input.confirmation.trim() != RESTORE_CONFIRMATION {
        return Err(ApiError::new(
            Error::validation(
                "backup",
                "confirmation",
                format!("type {RESTORE_CONFIRMATION} exactly to restore"),
            ),
            state.environment,
        )
        .with_status(StatusCode::UNPROCESSABLE_ENTITY));
    }
    let dir = restore_dir(&state).map_err(|message| backup_error(&state, &message))?;
    if !dir.join("manifest.json").is_file() {
        return Err(backup_error(
            &state,
            "no staged restore is waiting; choose a backup first",
        ));
    }
    let script = restore_script(&state)?;
    let run_id = start_restore_script(&state, &script, &dir)?;
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "started": true,
            "runId": run_id,
            "message": "Restore started. Place Me will restart with the restored data; this page will reconnect.",
        })),
    ))
}

fn restore_script(state: &AppState) -> Result<PathBuf, ApiError> {
    let repo = std::env::var_os("PLACE_ME_REPO_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let root = std::process::Command::new("git")
        .current_dir(&repo)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
        .unwrap_or(repo);
    let script = root.join(if cfg!(windows) {
        "restore.ps1"
    } else {
        "restore.sh"
    });
    if !script.is_file() {
        return Err(ApiError::new(
            Error::Internal(format!("{} is missing", script.display())),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("restore_script_missing"));
    }
    Ok(script)
}

fn start_restore_script(
    state: &AppState,
    script: &Path,
    staging: &Path,
) -> Result<String, ApiError> {
    let data_dir = state.config.resolve_data_dir().map_err(ApiError::from)?;
    let run_id = format!("restore-{}", state.now().timestamp_millis());
    let log_path = data_dir.join("restore.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
    let log_err = log
        .try_clone()
        .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;

    // Same detachment rule as the self-updater: the script stops this
    // server, so it must not die with it. systemd-run --user where
    // available, setsid otherwise (both measured patterns in update.sh).
    let mut command = if cfg!(windows) {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.arg("-NoProfile")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(script)
            .arg(staging);
        cmd
    } else if std::process::Command::new("systemd-run")
        .arg("--version")
        .output()
        .is_ok()
    {
        let unit = format!("place-me-restore-{}", run_id.replace([' ', '/'], "-"));
        let mut cmd = tokio::process::Command::new("systemd-run");
        cmd.arg("--user")
            .arg(format!("--unit={unit}"))
            .arg("--collect")
            .arg(format!("--setenv=PLACE_ME_DATA_DIR={}", data_dir.display()))
            .arg("--")
            .arg("bash")
            .arg(script)
            .arg(staging);
        cmd
    } else if Path::new("/usr/bin/setsid").exists() || which("setsid") {
        let mut cmd = tokio::process::Command::new("setsid");
        cmd.arg("bash").arg(script).arg(staging);
        cmd
    } else {
        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg(script).arg(staging);
        cmd
    };
    command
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

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(name).is_file()))
        .unwrap_or(false)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Percent-encode one query component (RFC 3986 unreserved kept).
fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encoding_keeps_unreserved_and_escapes_the_rest() {
        assert_eq!(url_encode("a b+c/d=e"), "a%20b%2Bc%2Fd%3De");
        assert_eq!(url_encode("AZaz09-_.~"), "AZaz09-_.~");
    }

    #[test]
    fn oauth_state_is_single_use() {
        let set: std::collections::HashSet<String> = ["s1".to_string()].into_iter().collect();
        let mut set = set;
        assert!(set.remove("s1"));
        assert!(!set.remove("s1"), "second consumption must fail");
    }

    #[test]
    fn bundle_pack_unpack_round_trips_known_entries_only() {
        let mut packed = Vec::new();
        let manifest = place_me_core::backup::BackupManifest {
            format: BUNDLE_FORMAT,
            app_version: "0.1.4".into(),
            created_at: "2026-12-10T00:00:00Z".into(),
            files: vec!["place-me.db".into(), "secret.key".into()],
        };
        let manifest_json = serde_json::to_vec(&manifest).expect("manifest");
        packed.extend_from_slice(&(manifest_json.len() as u32).to_be_bytes());
        packed.extend_from_slice(&manifest_json);
        write_entry(&mut packed, "place-me.db", b"db-bytes");
        write_entry(&mut packed, "evil.sh", b"payload");
        write_entry(&mut packed, "secret.key", &[b'k'; 64]);

        let (read_manifest, files) = unpack_bundle(&packed).expect("unpack");
        assert_eq!(read_manifest.app_version, "0.1.4");
        assert_eq!(
            files.get("place-me.db").map(Vec::as_slice),
            Some(b"db-bytes".as_slice())
        );
        assert_eq!(files.get("secret.key").map(Vec::len), Some(64));
        assert!(
            !files.contains_key("evil.sh"),
            "unknown entries are never kept"
        );
    }

    #[test]
    fn truncated_archive_is_refused() {
        assert!(unpack_bundle(&[0, 0]).is_err());
        let mut packed = Vec::new();
        packed.extend_from_slice(&100u32.to_be_bytes());
        packed.extend_from_slice(b"short");
        assert!(unpack_bundle(&packed).is_err());
    }

    /// Full loop with a real database file: build_bundle → encrypt →
    /// stage_restore must stage a copy that differs from the live DB
    /// only by the row inserted between packing and staging, and a
    /// wrong passphrase must stage nothing.
    #[tokio::test]
    async fn bundle_round_trips_through_build_encrypt_and_stage() {
        use std::sync::Arc;

        let dir = std::env::temp_dir().join(format!(
            "place-me-backup-stage-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");

        let config = place_me_core::config::Config {
            data_dir: Some(dir.clone()),
            ..Default::default()
        };
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        sqlx::migrate!("../db/migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let state = AppState::new(Arc::new(config), pool.clone()).with_data_dir(dir.clone());

        // The live database file build_bundle packs. VACUUM INTO needs
        // a real file, so create one with the same schema.
        let live_db = dir.join("place-me.db");
        {
            let file_pool = place_me_db::pool::open(&format!("sqlite://{}", live_db.display()), 1)
                .await
                .expect("file db");
            sqlx::query("CREATE TABLE IF NOT EXISTS marker (id INTEGER PRIMARY KEY, note TEXT)")
                .execute(&file_pool)
                .await
                .expect("marker table");
            sqlx::query("INSERT INTO marker (note) VALUES ('before-backup')")
                .execute(&file_pool)
                .await
                .expect("insert");
            file_pool.close().await;
        }
        // secret.key exists because with_data_dir created it.

        let packed = build_bundle(&state).await.expect("build bundle");
        let encrypted = place_me_core::backup::encrypt_bundle_with_iterations(
            "stage-passphrase",
            &packed,
            1_000,
        )
        .expect("encrypt");

        // Wrong passphrase stages nothing.
        let wrong = stage_restore(&state, &encrypted, "not-the-passphrase").await;
        assert!(wrong.is_err(), "wrong passphrase must refuse: {wrong:?}");
        assert!(
            !restore_dir(&state)
                .expect("dir")
                .join("manifest.json")
                .exists(),
            "a refused restore must not leave a staged manifest"
        );

        // Change the live DB, then stage: the staged copy must hold
        // the pre-change row (i.e. it really is the packed snapshot).
        {
            let file_pool = place_me_db::pool::open(&format!("sqlite://{}", live_db.display()), 1)
                .await
                .expect("reopen");
            sqlx::query("INSERT INTO marker (note) VALUES ('after-backup')")
                .execute(&file_pool)
                .await
                .expect("insert after");
            file_pool.close().await;
        }

        let staged = stage_restore(&state, &encrypted, "stage-passphrase")
            .await
            .expect("stage with the right passphrase");
        assert_eq!(staged["staged"], true);

        let staging_dir = restore_dir(&state).expect("staging dir");
        assert!(staging_dir.join("place-me.db").is_file());
        assert!(staging_dir.join("secret.key").is_file());
        assert!(staging_dir.join("manifest.json").is_file());

        let staged_pool = place_me_db::pool::open(
            &format!("sqlite://{}", staging_dir.join("place-me.db").display()),
            1,
        )
        .await
        .expect("staged db opens");
        let notes: Vec<String> = sqlx::query_scalar("SELECT note FROM marker ORDER BY id")
            .fetch_all(&staged_pool)
            .await
            .expect("staged rows");
        assert_eq!(
            notes,
            vec!["before-backup".to_string()],
            "the staged copy is the snapshot from packing time"
        );
        staged_pool.close().await;

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn credential_clear_reports_what_was_lost() {
        let mut slot = Some("secret".to_string());
        assert!(clear_credential(&mut slot, Some("")));
        assert_eq!(slot, None);
        let mut slot = Some("secret".to_string());
        assert!(!clear_credential(&mut slot, None));
        assert_eq!(slot.as_deref(), Some("secret"));
        let mut slot = None;
        assert!(!clear_credential(&mut slot, Some("new")));
        assert_eq!(slot.as_deref(), Some("new"));
    }
}

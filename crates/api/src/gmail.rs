//! Gmail OAuth for the read-only integration.
//!
//! The connect flow is a desktop loopback flow: the browser opens Google's
//! consent page, Google redirects back to this API, and the tokens are sealed
//! with AES-256-GCM in the data directory. No password is read and no mail is
//! sent. Reading the inbox is a separate step and is not claimed here.
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use career_os_core::config::Environment;
use career_os_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GMAIL_API: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// Refresh a minute early so a token does not expire between the check and the
/// Gmail request it authorizes.
const CLOCK_SKEW_SECS: i64 = 60;
const MESSAGE_LIMIT_MAX: u32 = 50;
const MESSAGE_ID_MAX: usize = 128;
const TOKEN_FILE: &str = "gmail-token.bin";
const KEY_FILE: &str = "gmail-token.key";
const CREDENTIALS_FILE: &str = "gmail-credentials.bin";
const PENDING_TTL: Duration = Duration::from_secs(600);

static PENDING: OnceLock<Mutex<HashMap<String, Pending>>> = OnceLock::new();

struct Pending {
    verifier: String,
    created_at: Instant,
}

fn pending() -> &'static Mutex<HashMap<String, Pending>> {
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
struct GmailConfig {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
}

impl GmailConfig {
    fn from_env() -> Option<Self> {
        let client_id = env_nonempty("GOOGLE_CLIENT_ID")?;
        let client_secret = env_nonempty("GOOGLE_CLIENT_SECRET")?;
        let redirect_uri = env_nonempty("GOOGLE_REDIRECT_URI").unwrap_or_else(default_redirect_uri);
        Some(Self {
            client_id,
            client_secret,
            redirect_uri,
        })
    }

    fn from_stored(state: &AppState) -> Option<Self> {
        let dir = match data_dir(state) {
            Ok(dir) => dir,
            Err(error) => {
                tracing::warn!(error = %error.text(), "Gmail credential directory unavailable");
                return None;
            }
        };
        match load_credentials_at(&dir) {
            Ok(Some(stored)) => Some(Self {
                client_id: stored.client_id,
                client_secret: stored.client_secret,
                redirect_uri: stored.redirect_uri,
            }),
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(error = %error.text(), "Gmail credentials could not be read");
                None
            }
        }
    }

    fn load(state: &AppState) -> Option<Self> {
        Self::from_stored(state).or_else(Self::from_env)
    }

    fn auth_url(&self, csrf: &str, challenge: &str) -> ApiResult<String> {
        let mut url = reqwest::Url::parse(AUTH_URL)
            .map_err(|error| internal(format!("Gmail auth URL: {error}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", SCOPE)
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("include_granted_scopes", "true")
            .append_pair("state", csrf)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        Ok(url.into())
    }
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn default_redirect_uri() -> String {
    let port = env_nonempty("CAREER_OS_PORT").unwrap_or_else(|| "4000".into());
    format!("http://127.0.0.1:{port}/integrations/gmail/callback")
}

fn frontend_url() -> String {
    let url = env_nonempty("CAREER_OS_FRONTEND_URL").unwrap_or_else(|| {
        let port = env_nonempty("PORT").unwrap_or_else(|| "3000".into());
        format!("http://127.0.0.1:{port}")
    });
    url.trim_end_matches('/').to_string()
}

fn internal(message: String) -> ApiError {
    ApiError::new(Error::Internal(message), Environment::Production)
        .with_message("The Gmail integration could not complete that step.")
}

fn data_dir(state: &AppState) -> ApiResult<PathBuf> {
    let dir = state
        .config
        .resolve_data_dir()
        .map_err(|error| internal(error.to_string()))?;
    fs::create_dir_all(&dir).map_err(|error| internal(format!("data directory: {error}")))?;
    Ok(dir)
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredCredentials {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: i64,
    scope: String,
    token_type: String,
    obtained_at: i64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    token_type: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailStatus {
    pub configured: bool,
    pub connected: bool,
    pub credential_source: &'static str,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub token_storage: String,
    pub scopes: Vec<String>,
    pub env: Vec<&'static str>,
    pub message: String,
    pub expires_at: Option<String>,
}

fn status_of(state: &AppState) -> GmailStatus {
    let stored = GmailConfig::from_stored(state);
    let env = GmailConfig::from_env();
    let config = stored.clone().or(env.clone());
    let configured = config.is_some();
    let credential_source = if stored.is_some() {
        "stored"
    } else if env.is_some() {
        "environment"
    } else {
        "none"
    };
    let token = load_token(state);
    let connected = token.is_some();
    let expired = token
        .as_ref()
        .is_some_and(|token| token.expires_at <= chrono::Utc::now().timestamp());
    let message = if connected && expired {
        "Gmail is connected, but the stored access token has expired. Reconnect to refresh it."
            .to_string()
    } else if connected {
        "Gmail is connected read-only. Recent message headers can be read on demand; nothing is sent and no application is changed.".to_string()
    } else if configured {
        "OAuth credentials are present. Connect Gmail to store a read-only token on this machine."
            .to_string()
    } else {
        "Gmail is not configured. Add a Google OAuth client ID and secret below.".to_string()
    };

    GmailStatus {
        configured,
        connected,
        credential_source,
        client_id: config.as_ref().map(|config| config.client_id.clone()),
        redirect_uri: config.as_ref().map(|config| config.redirect_uri.clone()),
        token_storage: "AES-256-GCM file (0600 on Unix)".into(),
        scopes: vec![SCOPE.to_string()],
        env: vec![
            "GOOGLE_CLIENT_ID",
            "GOOGLE_CLIENT_SECRET",
            "GOOGLE_REDIRECT_URI",
        ],
        message,
        expires_at: token.and_then(|token| {
            chrono::DateTime::from_timestamp(token.expires_at, 0).map(|at| at.to_rfc3339())
        }),
    }
}

pub async fn status(State(state): State<AppState>) -> Json<GmailStatus> {
    Json(status_of(&state))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailMessage {
    pub id: String,
    pub thread_id: Option<String>,
    pub subject: String,
    pub from: String,
    pub date: Option<String>,
    pub snippet: String,
    pub received_at: Option<String>,
    pub labels: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct MessagesQuery {
    pub limit: Option<u32>,
    pub q: Option<String>,
}

/// `GET /integrations/gmail/messages`.
///
/// Reads message metadata through the read-only scope. It never fetches
/// attachments, never marks anything read, and never sends. The token is
/// refreshed first when it is about to expire, so a long-running install does
/// not need a re-connect every hour.
pub async fn messages(
    State(state): State<AppState>,
    Query(query): Query<MessagesQuery>,
) -> ApiResult<Json<Value>> {
    let Some(config) = GmailConfig::load(&state) else {
        return Err(not_configured(&state));
    };
    let limit = query.limit.unwrap_or(20).clamp(1, MESSAGE_LIMIT_MAX);
    let search = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    if let Some(search) = search {
        if search.chars().count() > 200 {
            return Err(ApiError::new(
                Error::validation("gmail", "q", "the search query is too long"),
                state.environment,
            ));
        }
    }

    let token = authorized_token(&state, &config).await?;
    let mut list_url = reqwest::Url::parse(&format!("{GMAIL_API}/messages"))
        .map_err(|error| internal(format!("Gmail list URL: {error}")))?;
    list_url
        .query_pairs_mut()
        .append_pair("maxResults", &limit.to_string());
    if let Some(search) = search {
        list_url.query_pairs_mut().append_pair("q", search);
    }

    let list = gmail_get(&state, &token, list_url.as_str()).await?;
    let mut out = Vec::new();
    for reference in list
        .get("messages")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(limit as usize)
    {
        let id = reference.get("id").and_then(Value::as_str).unwrap_or("");
        if !valid_message_id(id) {
            continue;
        }
        let mut meta_url = reqwest::Url::parse(&format!("{GMAIL_API}/messages/{id}"))
            .map_err(|error| internal(format!("Gmail message URL: {error}")))?;
        meta_url
            .query_pairs_mut()
            .append_pair("format", "metadata")
            .append_pair("metadataHeaders", "Subject")
            .append_pair("metadataHeaders", "From")
            .append_pair("metadataHeaders", "Date");
        match gmail_get(&state, &token, meta_url.as_str()).await {
            Ok(value) => out.push(parse_message_meta(&value, id)),
            Err(error) => {
                tracing::warn!(id = %id, error = %error.text(), "Gmail message metadata failed");
            }
        }
    }
    let count = out.len();
    Ok(Json(json!({ "messages": out, "count": count })))
}

fn valid_message_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MESSAGE_ID_MAX
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn not_configured(state: &AppState) -> ApiError {
    ApiError::new(
        Error::Conflict("Gmail OAuth credentials are not configured.".into()),
        state.environment,
    )
    .with_status(StatusCode::CONFLICT)
    .with_code("gmail_not_configured")
    .with_message(
        "Save a Google OAuth client ID and secret on the integrations page, then try again.",
    )
}

fn not_connected(state: &AppState) -> ApiError {
    ApiError::new(
        Error::Conflict("Gmail is not connected.".into()),
        state.environment,
    )
    .with_status(StatusCode::CONFLICT)
    .with_code("gmail_not_connected")
    .with_message("Connect Gmail on the integrations page before reading messages.")
}

fn reconnect_required(state: &AppState, detail: &str) -> ApiError {
    ApiError::new(Error::Conflict(detail.to_string()), state.environment)
        .with_status(StatusCode::CONFLICT)
        .with_code("gmail_reconnect_required")
        .with_message("The stored Gmail token can no longer be refreshed. Reconnect Gmail.")
}

/// Returns a token that is valid for at least the next minute, refreshing it
/// first when the stored one is about to expire.
async fn authorized_token(state: &AppState, config: &GmailConfig) -> ApiResult<StoredToken> {
    let token = load_token(state).ok_or_else(|| not_connected(state))?;
    if token_is_fresh(&token, chrono::Utc::now().timestamp()) {
        return Ok(token);
    }
    refresh_token(state, config, token).await
}

fn token_is_fresh(token: &StoredToken, now: i64) -> bool {
    token.expires_at > now + CLOCK_SKEW_SECS
}

async fn refresh_token(
    state: &AppState,
    config: &GmailConfig,
    previous: StoredToken,
) -> ApiResult<StoredToken> {
    let Some(refresh) = previous
        .refresh_token
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
    else {
        return Err(reconnect_required(
            state,
            "The access token expired and no refresh token is stored.",
        ));
    };

    let response = state
        .http
        .post(TOKEN_URL)
        .form(&[
            ("client_id", config.client_id.as_str()),
            ("client_secret", config.client_secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|error| internal(format!("Gmail refresh request: {error}")))?;
    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|error| internal(format!("Gmail refresh response: {error}")))?;
    if !status.is_success() {
        let reason = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("refresh_failed");
        return Err(reconnect_required(
            state,
            &format!("Gmail token refresh returned {status}: {reason}"),
        ));
    }

    let token: TokenResponse = serde_json::from_value(body)
        .map_err(|error| internal(format!("Gmail refresh shape: {error}")))?;
    let now = chrono::Utc::now().timestamp();
    let stored = StoredToken {
        access_token: token.access_token,
        refresh_token: token.refresh_token.or(Some(refresh)),
        expires_at: now + token.expires_in.unwrap_or(3600),
        scope: token.scope.unwrap_or(previous.scope),
        token_type: token.token_type.unwrap_or(previous.token_type),
        obtained_at: now,
    };
    save_token(state, &stored)?;
    Ok(stored)
}

async fn gmail_get(state: &AppState, token: &StoredToken, url: &str) -> ApiResult<Value> {
    let response = state
        .http
        .get(url)
        .bearer_auth(&token.access_token)
        .header("accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|error| internal(format!("Gmail request: {error}")))?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED {
        return Err(reconnect_required(
            state,
            "Gmail rejected the access token.",
        ));
    }
    let body: Value = response
        .json()
        .await
        .map_err(|error| internal(format!("Gmail response: {error}")))?;
    if !status.is_success() {
        let reason = body
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("request_failed");
        return Err(internal(format!("Gmail returned {status}: {reason}")));
    }
    Ok(body)
}

fn parse_message_meta(value: &Value, fallback_id: &str) -> GmailMessage {
    let header = |name: &str| {
        value
            .pointer("/payload/headers")
            .and_then(Value::as_array)
            .and_then(|headers| {
                headers.iter().find(|header| {
                    header
                        .get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|value| value.eq_ignore_ascii_case(name))
                })
            })
            .and_then(|header| header.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let received_at = value
        .get("internalDate")
        .and_then(Value::as_str)
        .and_then(millis_to_rfc3339);
    GmailMessage {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_message_id(id))
            .unwrap_or(fallback_id)
            .to_string(),
        thread_id: value
            .get("threadId")
            .and_then(Value::as_str)
            .map(str::to_string),
        subject: header("Subject"),
        from: header("From"),
        date: Some(header("Date")).filter(|value| !value.is_empty()),
        snippet: value
            .get("snippet")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        received_at,
        labels: value
            .get("labelIds")
            .and_then(Value::as_array)
            .map(|labels| {
                labels
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

fn millis_to_rfc3339(raw: &str) -> Option<String> {
    raw.parse::<i64>()
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|at| at.to_rfc3339())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialsInput {
    pub client_id: String,
    pub client_secret: String,
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

fn clean_credentials(input: CredentialsInput) -> ApiResult<StoredCredentials> {
    let client_id = input.client_id.trim().to_string();
    let client_secret = input.client_secret.trim().to_string();
    if client_id.is_empty() || client_id.chars().count() > 512 {
        return Err(ApiError::new(
            Error::validation(
                "gmail",
                "clientId",
                "client ID is required and must be at most 512 characters",
            ),
            Environment::Production,
        ));
    }
    if client_secret.is_empty() || client_secret.chars().count() > 512 {
        return Err(ApiError::new(
            Error::validation(
                "gmail",
                "clientSecret",
                "client secret is required and must be at most 512 characters",
            ),
            Environment::Production,
        ));
    }
    let redirect_uri = input
        .redirect_uri
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(default_redirect_uri);
    if redirect_uri.chars().count() > 1024 {
        return Err(ApiError::new(
            Error::validation("gmail", "redirectUri", "redirect URI is too long"),
            Environment::Production,
        ));
    }
    let parsed = reqwest::Url::parse(&redirect_uri).map_err(|_| {
        ApiError::new(
            Error::validation("gmail", "redirectUri", "redirect URI must be a valid URL"),
            Environment::Production,
        )
    })?;
    let loopback = parsed
        .host_str()
        .is_some_and(|host| host == "127.0.0.1" || host == "localhost" || host == "::1");
    if parsed.scheme() != "http"
        || !loopback
        || !parsed.path().ends_with("/integrations/gmail/callback")
    {
        return Err(ApiError::new(
            Error::validation(
                "gmail",
                "redirectUri",
                "redirect URI must be an http loopback URL ending in /integrations/gmail/callback",
            ),
            Environment::Production,
        ));
    }
    Ok(StoredCredentials {
        client_id,
        client_secret,
        redirect_uri,
    })
}

fn clean_credentials_with_previous(
    mut input: CredentialsInput,
    previous: Option<&StoredCredentials>,
) -> ApiResult<StoredCredentials> {
    if input.client_secret.trim().is_empty() {
        if let Some(previous) = previous {
            input.client_secret = previous.client_secret.clone();
        }
    }
    clean_credentials(input)
}

pub async fn save_credentials(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<CredentialsInput>,
) -> ApiResult<Json<GmailStatus>> {
    let dir = data_dir(&state)?;
    let previous = load_credentials_at(&dir).ok().flatten();
    let stored = clean_credentials_with_previous(input, previous.as_ref())?;
    save_credentials_at(&dir, &stored)?;
    Ok(Json(status_of(&state)))
}

pub async fn remove_credentials(State(state): State<AppState>) -> ApiResult<Json<GmailStatus>> {
    let dir = data_dir(&state)?;
    remove_if_exists(&dir.join(CREDENTIALS_FILE))
        .map_err(|error| internal(format!("Gmail credential removal: {error}")))?;
    remove_key_if_unused(&dir)?;
    Ok(Json(status_of(&state)))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectBody {
    pub auth_url: String,
    pub state: String,
}

pub async fn connect(State(state): State<AppState>) -> ApiResult<Json<ConnectBody>> {
    let Some(config) = GmailConfig::load(&state) else {
        return Err(ApiError::new(
            Error::Conflict("Gmail OAuth credentials are not configured.".into()),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("gmail_not_configured")
        .with_message(
            "Save a Google OAuth client ID and secret on the integrations page, then try again.",
        ));
    };

    let csrf = random_urlsafe(32)?;
    let verifier = random_urlsafe(48)?;
    let challenge = code_challenge(&verifier)?;
    let auth_url = config.auth_url(&csrf, &challenge)?;

    let now = Instant::now();
    let mut guard = pending()
        .lock()
        .map_err(|_| internal("Gmail state lock poisoned".into()))?;
    guard.retain(|_, item| now.duration_since(item.created_at) < PENDING_TTL);
    guard.insert(
        csrf.clone(),
        Pending {
            verifier,
            created_at: now,
        },
    );

    Ok(Json(ConnectBody {
        auth_url,
        state: csrf,
    }))
}

#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

pub async fn callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> Response {
    if let Some(error) = query.error {
        tracing::warn!(error = %error, "Gmail consent was refused");
        return callback_error("Google did not grant access. Nothing was stored.");
    }

    let Some(csrf) = query.state else {
        return callback_error("The callback is missing its state value.");
    };
    let Some(code) = query.code else {
        return callback_error("The callback is missing the authorization code.");
    };

    let pending = pending()
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(&csrf));
    let Some(pending) = pending else {
        return callback_error("This connection request is unknown or has expired. Start again.");
    };
    if pending.created_at.elapsed() >= PENDING_TTL {
        return callback_error("This connection request has expired. Start again.");
    }

    let Some(config) = GmailConfig::load(&state) else {
        return callback_error("Gmail OAuth credentials are no longer configured.");
    };

    let token = match exchange(&state, &config, &code, &pending.verifier).await {
        Ok(token) => token,
        Err(error) => {
            tracing::warn!(error = %error.text(), "Gmail token exchange failed");
            return callback_error("Google did not return a usable token. Check the backend log.");
        }
    };

    let mut token = token;
    if token.refresh_token.is_none() {
        token.refresh_token = load_token(&state).and_then(|old| old.refresh_token);
    }
    if let Err(error) = save_token(&state, &token) {
        tracing::warn!(error = %error.text(), "Gmail token could not be stored");
        return callback_error("The token could not be stored on this machine.");
    }

    Redirect::temporary(&format!("{}/integrations?gmail=connected", frontend_url())).into_response()
}

fn callback_error(message: &str) -> Response {
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Career OS</title>\
         <body style=\"font-family:system-ui;padding:2rem;max-width:40rem\">\
         <h1 style=\"font-size:1.25rem\">Gmail was not connected</h1>\
         <p>{message}</p><p><a href=\"{}/integrations\">Return to Career OS</a></p>",
        frontend_url()
    );
    (StatusCode::BAD_REQUEST, Html(body)).into_response()
}

async fn exchange(
    state: &AppState,
    config: &GmailConfig,
    code: &str,
    verifier: &str,
) -> ApiResult<StoredToken> {
    let response = state
        .http
        .post(TOKEN_URL)
        .form(&[
            ("code", code),
            ("client_id", config.client_id.as_str()),
            ("client_secret", config.client_secret.as_str()),
            ("redirect_uri", config.redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|error| internal(format!("Gmail token request: {error}")))?;

    let status = response.status();
    let body: Value = response
        .json()
        .await
        .map_err(|error| internal(format!("Gmail token response: {error}")))?;
    if !status.is_success() {
        let code = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("token_exchange_failed");
        return Err(internal(format!(
            "Gmail token exchange returned {status}: {code}"
        )));
    }

    let token: TokenResponse = serde_json::from_value(body)
        .map_err(|error| internal(format!("Gmail token shape: {error}")))?;
    let now = chrono::Utc::now().timestamp();
    Ok(StoredToken {
        access_token: token.access_token,
        refresh_token: token.refresh_token,
        expires_at: now + token.expires_in.unwrap_or(3600),
        scope: token.scope.unwrap_or_else(|| SCOPE.to_string()),
        token_type: token.token_type.unwrap_or_else(|| "Bearer".into()),
        obtained_at: now,
    })
}

pub async fn disconnect(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let dir = data_dir(&state)?;
    remove_if_exists(&dir.join(TOKEN_FILE))
        .map_err(|error| internal(format!("Gmail token removal: {error}")))?;
    remove_key_if_unused(&dir)?;
    Ok(Json(json!({ "connected": false })))
}

fn remove_key_if_unused(dir: &Path) -> ApiResult<()> {
    if dir.join(TOKEN_FILE).exists() || dir.join(CREDENTIALS_FILE).exists() {
        return Ok(());
    }
    remove_if_exists(&dir.join(KEY_FILE))
        .map_err(|error| internal(format!("Gmail key removal: {error}")))
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn code_challenge(verifier: &str) -> ApiResult<String> {
    let hash = digest(&SHA256, verifier.as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(hash.as_ref()))
}

fn random_urlsafe(bytes: usize) -> ApiResult<String> {
    let mut buffer = vec![0u8; bytes];
    SystemRandom::new()
        .fill(&mut buffer)
        .map_err(|_| internal("Gmail random source failed".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(buffer))
}

fn load_credentials_at(dir: &Path) -> ApiResult<Option<StoredCredentials>> {
    let Some(key) = read_key(dir).map_err(|error| internal(error.to_string()))? else {
        return Ok(None);
    };
    let sealed = match fs::read(dir.join(CREDENTIALS_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(internal(format!("Gmail credential file: {error}"))),
    };
    let plain = decrypt(&key, &sealed)?;
    serde_json::from_slice(&plain)
        .map(Some)
        .map_err(|error| internal(format!("Gmail credential shape: {error}")))
}

fn save_credentials_at(dir: &Path, credentials: &StoredCredentials) -> ApiResult<()> {
    let key = ensure_key(dir)?;
    let plain = serde_json::to_vec(credentials).map_err(|error| internal(error.to_string()))?;
    let sealed = encrypt(&key, &plain)?;
    write_private(&dir.join(CREDENTIALS_FILE), &sealed)
        .map_err(|error| internal(format!("Gmail credential file: {error}")))
}

fn load_token(state: &AppState) -> Option<StoredToken> {
    let dir = match data_dir(state) {
        Ok(dir) => dir,
        Err(error) => {
            tracing::warn!(error = %error.text(), "Gmail data directory unavailable");
            return None;
        }
    };
    match load_token_at(&dir) {
        Ok(token) => token,
        Err(error) => {
            tracing::warn!(error = %error.text(), "Gmail token could not be read");
            None
        }
    }
}

fn load_token_at(dir: &Path) -> ApiResult<Option<StoredToken>> {
    let Some(key) = read_key(dir).map_err(|error| internal(error.to_string()))? else {
        return Ok(None);
    };
    let sealed = match fs::read(dir.join(TOKEN_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(internal(format!("Gmail token file: {error}"))),
    };
    let plain = decrypt(&key, &sealed)?;
    serde_json::from_slice(&plain)
        .map(Some)
        .map_err(|error| internal(format!("Gmail token shape: {error}")))
}

fn save_token(state: &AppState, token: &StoredToken) -> ApiResult<()> {
    let dir = data_dir(state)?;
    save_token_at(&dir, token)
}

fn save_token_at(dir: &Path, token: &StoredToken) -> ApiResult<()> {
    let key = ensure_key(dir)?;
    let plain = serde_json::to_vec(token).map_err(|error| internal(error.to_string()))?;
    let sealed = encrypt(&key, &plain)?;
    write_private(&dir.join(TOKEN_FILE), &sealed)
        .map_err(|error| internal(format!("Gmail token file: {error}")))
}

fn read_key(dir: &Path) -> std::io::Result<Option<[u8; 32]>> {
    let path = dir.join(KEY_FILE);
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let key: [u8; 32] = bytes
        .try_into()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "key length"))?;
    Ok(Some(key))
}

fn ensure_key(dir: &Path) -> ApiResult<[u8; 32]> {
    if let Some(key) = read_key(dir).map_err(|error| internal(error.to_string()))? {
        return Ok(key);
    }
    let mut key = [0u8; 32];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| internal("Gmail key source failed".into()))?;
    let path = dir.join(KEY_FILE);
    match write_private_new(&path, &key) {
        Ok(()) => Ok(key),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => read_key(dir)
            .map_err(|error| internal(error.to_string()))?
            .ok_or_else(|| internal("Gmail key disappeared".into())),
        Err(error) => Err(internal(format!("Gmail key file: {error}"))),
    }
}

fn encrypt(key: &[u8; 32], plain: &[u8]) -> ApiResult<Vec<u8>> {
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| internal("Gmail nonce source failed".into()))?;
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key)
            .map_err(|_| internal("Gmail encryption key rejected".into()))?,
    );
    let mut sealed = plain.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::empty(),
        &mut sealed,
    )
    .map_err(|_| internal("Gmail token encryption failed".into()))?;
    let mut out = nonce_bytes.to_vec();
    out.extend(sealed);
    Ok(out)
}

fn decrypt(key: &[u8; 32], sealed: &[u8]) -> ApiResult<Vec<u8>> {
    if sealed.len() < NONCE_LEN {
        return Err(internal("Gmail token file is truncated".into()));
    }
    let (nonce_bytes, cipher) = sealed.split_at(NONCE_LEN);
    let nonce = Nonce::assume_unique_for_key(
        nonce_bytes
            .try_into()
            .map_err(|_| internal("Gmail token nonce is invalid".into()))?,
    );
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, key)
            .map_err(|_| internal("Gmail encryption key rejected".into()))?,
    );
    let mut buffer = cipher.to_vec();
    let plain = key
        .open_in_place(nonce, Aad::empty(), &mut buffer)
        .map_err(|_| internal("Gmail token decryption failed".into()))?;
    Ok(plain.to_vec())
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn write_private_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_the_rfc_vector() {
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").unwrap(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn a_token_round_trips_and_a_tampered_file_does_not() {
        let key = [7u8; 32];
        let sealed = encrypt(&key, b"{\"access_token\":\"secret\"}").unwrap();
        assert_eq!(
            decrypt(&key, &sealed).unwrap(),
            b"{\"access_token\":\"secret\"}"
        );

        let mut tampered = sealed;
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt(&key, &tampered).is_err());
    }

    #[test]
    fn a_short_file_is_rejected_instead_of_panicking() {
        assert!(decrypt(&[1u8; 32], &[0u8; 4]).is_err());
    }

    #[test]
    fn the_auth_url_carries_pkce_and_offline_access() {
        let config = GmailConfig {
            client_id: "client".into(),
            client_secret: "secret".into(),
            redirect_uri: "http://127.0.0.1:4000/integrations/gmail/callback".into(),
        };
        let url = reqwest::Url::parse(&config.auth_url("csrf", "challenge").unwrap()).unwrap();
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query.get("client_id").map(String::as_str), Some("client"));
        assert_eq!(query.get("state").map(String::as_str), Some("csrf"));
        assert_eq!(
            query.get("code_challenge").map(String::as_str),
            Some("challenge")
        );
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            query.get("access_type").map(String::as_str),
            Some("offline")
        );
        assert_eq!(query.get("response_type").map(String::as_str), Some("code"));
        assert!(!query.contains_key("client_secret"));
    }

    #[test]
    fn stored_credentials_round_trip_without_exposing_the_secret() {
        let dir = std::env::temp_dir().join(format!(
            "career-os-gmail-creds-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let stored = clean_credentials(CredentialsInput {
            client_id: "client.apps.googleusercontent.com".into(),
            client_secret: "secret".into(),
            redirect_uri: Some("http://127.0.0.1:4000/integrations/gmail/callback".into()),
        })
        .unwrap();
        save_credentials_at(&dir, &stored).unwrap();
        let loaded = load_credentials_at(&dir).unwrap().unwrap();
        assert_eq!(loaded.client_id, "client.apps.googleusercontent.com");
        assert_eq!(loaded.client_secret, "secret");
        assert_eq!(
            loaded.redirect_uri,
            "http://127.0.0.1:4000/integrations/gmail/callback"
        );
    }

    #[test]
    fn the_key_survives_while_credentials_or_a_token_still_need_it() {
        let dir = std::env::temp_dir().join(format!(
            "career-os-gmail-key-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(KEY_FILE), b"key").unwrap();
        fs::write(dir.join(CREDENTIALS_FILE), b"credentials").unwrap();
        remove_key_if_unused(&dir).unwrap();
        assert!(dir.join(KEY_FILE).exists());
        fs::remove_file(dir.join(CREDENTIALS_FILE)).unwrap();
        remove_key_if_unused(&dir).unwrap();
        assert!(!dir.join(KEY_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_blank_secret_keeps_the_saved_one_but_not_without_a_saved_pair() {
        let previous = clean_credentials(CredentialsInput {
            client_id: "client".into(),
            client_secret: "saved-secret".into(),
            redirect_uri: None,
        })
        .unwrap();
        let kept = clean_credentials_with_previous(
            CredentialsInput {
                client_id: "client".into(),
                client_secret: "   ".into(),
                redirect_uri: None,
            },
            Some(&previous),
        )
        .unwrap();
        assert_eq!(kept.client_secret, "saved-secret");
        assert!(clean_credentials_with_previous(
            CredentialsInput {
                client_id: "client".into(),
                client_secret: "   ".into(),
                redirect_uri: None,
            },
            None,
        )
        .is_err());
    }

    #[test]
    fn credentials_reject_non_loopback_redirects_and_empty_secrets() {
        assert!(clean_credentials(CredentialsInput {
            client_id: "client".into(),
            client_secret: "secret".into(),
            redirect_uri: Some("https://evil.example/callback".into()),
        })
        .is_err());
        assert!(clean_credentials(CredentialsInput {
            client_id: "client".into(),
            client_secret: "   ".into(),
            redirect_uri: None,
        })
        .is_err());
    }

    #[test]
    fn a_token_is_refreshed_before_it_expires() {
        let mut token = StoredToken {
            access_token: "access".into(),
            refresh_token: Some("refresh".into()),
            expires_at: 1_000,
            scope: SCOPE.into(),
            token_type: "Bearer".into(),
            obtained_at: 1,
        };
        // A hundred seconds of life is enough.
        assert!(token_is_fresh(&token, 900));
        // Fifty seconds is inside the skew window, so it is treated as stale.
        assert!(!token_is_fresh(&token, 950));
        assert!(!token_is_fresh(&token, 1_000));
        token.expires_at = 2_000;
        assert!(token_is_fresh(&token, 1_000));
    }

    #[test]
    fn message_metadata_parses_headers_snippet_and_date() {
        let value = serde_json::json!({
            "id": "18c2f0",
            "threadId": "18c2f0",
            "snippet": "We would like to invite you to interview.",
            "internalDate": "1760000000000",
            "labelIds": ["INBOX", "UNREAD"],
            "payload": {
                "headers": [
                    {"name": "Subject", "value": "Interview invitation"},
                    {"name": "From", "value": "Recruiter <jobs@example.com>"},
                    {"name": "Date", "value": "Tue, 6 Oct 2026 10:00:00 +0000"}
                ]
            }
        });
        let message = parse_message_meta(&value, "fallback");
        assert_eq!(message.id, "18c2f0");
        assert_eq!(message.subject, "Interview invitation");
        assert_eq!(message.from, "Recruiter <jobs@example.com>");
        assert_eq!(
            message.date.as_deref(),
            Some("Tue, 6 Oct 2026 10:00:00 +0000")
        );
        assert_eq!(message.snippet, "We would like to invite you to interview.");
        assert_eq!(
            message.received_at.as_deref(),
            Some("2025-10-09T08:53:20+00:00")
        );
        assert_eq!(message.labels, vec!["INBOX", "UNREAD"]);
    }

    #[test]
    fn a_missing_payload_does_not_panic_or_invent_headers() {
        let message = parse_message_meta(&serde_json::json!({"id": "abc"}), "fallback");
        assert_eq!(message.id, "abc");
        assert_eq!(message.subject, "");
        assert_eq!(message.from, "");
        assert_eq!(message.date, None);
        assert_eq!(message.received_at, None);
    }

    #[test]
    fn message_ids_cannot_carry_path_characters() {
        assert!(valid_message_id("18c2f0a1b2"));
        assert!(valid_message_id("abc_DEF-123"));
        assert!(!valid_message_id(""));
        assert!(!valid_message_id("../token"));
        assert!(!valid_message_id("a/b"));
        assert!(!valid_message_id(&"a".repeat(MESSAGE_ID_MAX + 1)));
    }

    #[test]
    fn a_token_round_trips_through_a_private_file() {
        let dir = std::env::temp_dir().join(format!(
            "career-os-gmail-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let token = StoredToken {
            access_token: "access".into(),
            refresh_token: Some("refresh".into()),
            expires_at: 42,
            scope: SCOPE.into(),
            token_type: "Bearer".into(),
            obtained_at: 1,
        };
        save_token_at(&dir, &token).unwrap();
        let loaded = load_token_at(&dir).unwrap().unwrap();
        assert_eq!(loaded.access_token, "access");
        assert_eq!(loaded.refresh_token.as_deref(), Some("refresh"));
        assert_eq!(loaded.expires_at, 42);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join(TOKEN_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
            let key_mode = fs::metadata(dir.join(KEY_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(key_mode & 0o777, 0o600);
        }

        fs::remove_dir_all(&dir).unwrap();
    }
}

//! The optional whole-app password gate.
//!
//! This is not an account system. There is one reader, one password and one
//! local database. The password exists for the case Place Me is installed on a
//! shared machine: closing the laptop or leaving the room should not hand the
//! database to the next person.
//!
//! The hash lives in `<data_dir>/app-lock.json` (mode 600), never in the repo,
//! the config file or an environment variable. Sessions are process memory, so
//! restarting the server locks the app again. Losing the password is recoverable
//! by deleting that file; that is intentionally a filesystem action, not a
//! "forgot password" email.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use place_me_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const LOCK_FILE: &str = "app-lock.json";
const SESSIONS_FILE: &str = "sessions.json";
const COOKIE: &str = "place_me_session";
const SESSION_HOURS: i64 = 12;
/// OWASP's 2023 guidance for PBKDF2-HMAC-SHA256 is 600,000 iterations.
/// Records carry their own count, so existing passwords keep verifying at
/// their stored cost until the next password change upgrades them.
const ITERATIONS: u32 = 600_000;
const SALT_BYTES: usize = 16;
const KEY_BYTES: usize = 32;
const MIN_PASSWORD: usize = 12;
const MAX_PASSWORD: usize = 256;
const MIN_PIN: usize = 4;
const MAX_PIN: usize = 6;

/// A credential is valid when it is either a 4-6 digit PIN or a password
/// of at least MIN_PASSWORD characters. Existing 12+ records keep
/// verifying unchanged (hash verification does not depend on length).
fn credential_is_valid(value: &str) -> bool {
    let len = value.chars().count();
    let is_pin = (MIN_PIN..=MAX_PIN).contains(&len)
        && !value.is_empty()
        && value.chars().all(|c| c.is_ascii_digit());
    is_pin || (MIN_PASSWORD..=MAX_PASSWORD).contains(&len)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LockFile {
    pub version: u32,
    pub algorithm: String,
    pub iterations: u32,
    pub salt: String,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    /// Absolute expiry (issue + 12h). The cookie's `Max-Age` is this bound.
    expires_at: DateTime<Utc>,
    /// Last authenticated request. Idle past the limit kills the session even
    /// though the absolute expiry is still hours away — a phone left unlocked
    /// in a bag should not stay signed in all afternoon.
    last_seen: DateTime<Utc>,
}

#[derive(Debug, Default)]
pub struct AppLock {
    record: Option<LockFile>,
    sessions: HashMap<String, Session>,
    login_attempts: HashMap<String, LoginAttempt>,
    /// Failed logins process-wide since the last success. Drives the global
    /// lockout, which works even when the attacker rotates source IPs (behind
    /// Tailscale Serve every peer is loopback, so per-IP keys alone collapse
    /// to one bucket anyway).
    failures: u64,
    /// Consecutive failures since the last successful login. Reset on success;
    /// this is what the lockout threshold reads.
    consecutive_failures: u64,
    /// When the current global lockout ends. Login attempts before this get
    /// 429 without a password check at all.
    locked_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
struct LoginAttempt {
    count: u32,
    last: DateTime<Utc>,
}

const LOGIN_BACKOFF_BASE_MS: u64 = 250;
const LOGIN_BACKOFF_MAX_MS: u64 = 30_000;
/// Idle session lifetime: 45 minutes without a request ends the session,
/// well inside the 12h absolute cap.
const SESSION_IDLE_MINUTES: i64 = 45;
/// Global lockout: this many consecutive failures triggers it …
const LOCKOUT_THRESHOLD: u64 = 5;
/// … starting at this long, doubling per further threshold crossed …
const LOCKOUT_BASE_SECS: i64 = 60;
/// … up to this cap.
const LOCKOUT_MAX_SECS: i64 = 900;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub enabled: bool,
    pub authenticated: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasswordInput {
    pub password: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewPasswordInput {
    #[serde(default)]
    pub current_password: Option<String>,
    pub new_password: String,
}

pub fn lock_path(state: &AppState) -> Option<PathBuf> {
    state.data_dir.as_ref().map(|dir| dir.join(LOCK_FILE))
}

pub fn sessions_path(state: &AppState) -> Option<PathBuf> {
    state.data_dir.as_ref().map(|dir| dir.join(SESSIONS_FILE))
}

/// SHA-256 hex of a session token — what actually rests on disk. The raw
/// cookie token never touches the file.
fn token_hash(token: &str) -> String {
    use ring::digest::{digest, SHA256};
    hex(digest(&SHA256, token.as_bytes()).as_ref())
}

fn persist_sessions(state: &AppState) {
    let (Some(path), Ok(lock)) = (sessions_path(state), state.lock.lock()) else {
        return;
    };
    let stored: std::collections::HashMap<String, Session> = lock
        .sessions
        .iter()
        .map(|(tok, sess)| (token_hash(tok), sess.clone()))
        .collect();
    if let Ok(body) = serde_json::to_string(&stored) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, body).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn load_sessions(state: &AppState) -> std::collections::HashMap<String, Session> {
    let Some(path) = sessions_path(state) else {
        return std::collections::HashMap::new();
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return std::collections::HashMap::new();
    };
    // Values written by older/other shapes are ignored wholesale: a
    // corrupt sessions file must never brick boot (worst case: re-login).
    serde_json::from_str::<std::collections::HashMap<String, Session>>(&raw).unwrap_or_default()
}

/// Reads the lock file into memory. A missing file means "no password", which
/// is the default for a fresh clone.
pub fn reload(state: &AppState) {
    let Some(path) = lock_path(state) else {
        return;
    };
    let record = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<LockFile>(&text) {
            Ok(record) => Some(record),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "app lock file is unreadable; the gate is disabled");
                None
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read the app lock file; the gate is disabled");
            None
        }
    };
    if let Ok(mut lock) = state.lock.lock() {
        lock.record = record;
        // Sessions survive restarts (e.g. self-update): loaded hashes are
        // kept alongside live raw-token keys; has_session tries both.
        lock.sessions = load_sessions(state);
    }
}

pub fn is_enabled(state: &AppState) -> bool {
    state
        .lock
        .lock()
        .map(|lock| lock.record.is_some())
        .unwrap_or(false)
}

/// Whether this request carries a live session cookie.
///
/// This is deliberately false when no lock file exists. The middleware must
/// still apply the normal loopback/API-key rule in that case; treating "no
/// password" as "authenticated" would open an unkeyed install to the network.
pub fn has_session(state: &AppState, request: &axum::extract::Request) -> bool {
    let mut lock = match state.lock.lock() {
        Ok(lock) => lock,
        Err(_) => return false,
    };
    if lock.record.is_none() {
        return false;
    }
    let Some(token) = cookie_token(request) else {
        return false;
    };
    let now = Utc::now();
    retain_live_sessions(&mut lock.sessions, now);
    let hashed = token_hash(&token);
    let live = if lock.sessions.contains_key(&token) {
        lock.sessions.get_mut(&token)
    } else {
        lock.sessions.get_mut(&hashed)
    };
    match live {
        Some(session) => {
            // Sliding idle window: activity keeps the session alive, but
            // `retain_live_sessions` has already evicted it if it sat idle
            // past the limit, so reaching here means it is still live.
            session.last_seen = now;
            true
        }
        None => false,
    }
}

/// Drops expired and idle-timed-out sessions. One place, so `has_session`
/// and login cleanup can never disagree about what "live" means.
fn retain_live_sessions(sessions: &mut HashMap<String, Session>, now: DateTime<Utc>) {
    let idle_cutoff = now - Duration::minutes(SESSION_IDLE_MINUTES);
    sessions.retain(|_, s| s.expires_at > now && s.last_seen >= idle_cutoff);
}

/// The one cookie shape. Login, set-password, logout and disable all build
/// theirs through here so the flags can never drift: a clearing cookie
/// without `Secure` would not clear a `Secure` cookie in some browsers, and
/// the lock would look removed while the session token still sat in the jar.
fn session_cookie(state: &AppState, token: &str, max_age_secs: i64) -> String {
    let mut cookie =
        format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_secs}");
    if cookie_secure_effective(state) {
        cookie.push_str("; Secure");
    }
    cookie
}

fn set_session_header(headers: &mut HeaderMap, state: &AppState, token: &str) {
    let cookie = session_cookie(state, token, SESSION_HOURS * 3600);
    headers.insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("cookie header"),
    );
}

fn clear_session_header(headers: &mut HeaderMap, state: &AppState) {
    let cookie = session_cookie(state, "", 0);
    headers.insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("cookie header"),
    );
}

/// Issues a fresh session for this browser and puts its cookie on `headers`.
fn issue_session(state: &AppState, headers: &mut HeaderMap) {
    let token = random_hex(KEY_BYTES);
    let now = Utc::now();
    if let Ok(mut lock) = state.lock.lock() {
        retain_live_sessions(&mut lock.sessions, now);
        lock.sessions.insert(
            token.clone(),
            Session {
                expires_at: now + Duration::hours(SESSION_HOURS),
                last_seen: now,
            },
        );
    }
    set_session_header(headers, state, &token);
    persist_sessions(state);
}

/// How long the global lockout lasts after `consecutive` straight failures,
/// or `None` below the threshold. Doubles per threshold crossed, capped.
/// Pure, so the schedule is testable without sleeping.
fn lockout_duration(consecutive: u64) -> Option<i64> {
    if consecutive < LOCKOUT_THRESHOLD {
        return None;
    }
    let doublings = ((consecutive - LOCKOUT_THRESHOLD) / LOCKOUT_THRESHOLD).min(10) as u32;
    Some((LOCKOUT_BASE_SECS << doublings).min(LOCKOUT_MAX_SECS))
}

/// Seconds until login is possible again, if a lockout is active.
fn lockout_remaining(lock: &AppLock, now: DateTime<Utc>) -> Option<i64> {
    let until = lock.locked_until?;
    let secs = (until - now).num_seconds();
    (secs > 0).then_some(secs)
}

/// The answer `GET /auth/status` gives: with no lock, every request is allowed.
pub fn authenticated(state: &AppState, request: &axum::extract::Request) -> bool {
    !is_enabled(state) || has_session(state, request)
}

fn cookie_token(request: &axum::extract::Request) -> Option<String> {
    let raw = request.headers().get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value.trim().to_string())
}

/// `GET /auth/status` -- safe to call while locked, so the app can show the
/// unlock screen instead of a wall of 401s.
pub async fn status(
    State(state): State<AppState>,
    request: axum::extract::Request,
) -> Json<AuthStatus> {
    let enabled = is_enabled(&state);
    Json(AuthStatus {
        enabled,
        authenticated: authenticated(&state, &request),
    })
}

async fn backoff_delay(state: &AppState, ip: &str) {
    let delay_ms = {
        let Ok(lock) = state.lock.lock() else {
            return;
        };
        let _now = Utc::now();
        let attempt = lock.login_attempts.get(ip);
        let count = attempt.map(|a| a.count).unwrap_or(0);
        if count < 3 {
            0
        } else {
            let exp = (count - 3).min(10);
            (LOGIN_BACKOFF_BASE_MS << exp).min(LOGIN_BACKOFF_MAX_MS)
        }
    };
    if delay_ms > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
    }
}

/// What the lockout schedule and idle rule do, as pure functions.
///
/// Extracted so the numbers are asserted rather than eyeballed: a lockout
/// that never triggers, or an idle timeout that silently became 12h, must
/// fail a test instead of shipping.
#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn lockout_starts_at_the_threshold_and_doubles_to_a_cap() {
        assert_eq!(lockout_duration(LOCKOUT_THRESHOLD - 1), None);
        assert_eq!(lockout_duration(LOCKOUT_THRESHOLD), Some(60));
        assert_eq!(lockout_duration(LOCKOUT_THRESHOLD * 2), Some(120));
        assert_eq!(lockout_duration(1_000_000), Some(LOCKOUT_MAX_SECS));
    }

    #[test]
    fn idle_sessions_expire_inside_the_absolute_cap() {
        let mut sessions: HashMap<String, Session> = HashMap::new();
        let issued = Utc::now();
        sessions.insert(
            "tok".into(),
            Session {
                expires_at: issued + Duration::hours(SESSION_HOURS),
                last_seen: issued,
            },
        );
        // 44 idle minutes: still live.
        retain_live_sessions(
            &mut sessions,
            issued + Duration::minutes(SESSION_IDLE_MINUTES - 1),
        );
        assert!(sessions.contains_key("tok"));
        // Past the idle limit, well before the 12h absolute expiry: gone.
        retain_live_sessions(
            &mut sessions,
            issued + Duration::minutes(SESSION_IDLE_MINUTES + 1),
        );
        assert!(!sessions.contains_key("tok"));
    }
}

/// `POST /auth/login` -- one password, no username.
pub async fn login(
    State(state): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    Json(input): Json<PasswordInput>,
) -> ApiResult<(HeaderMap, Json<AuthStatus>)> {
    let ip = peer.ip().to_string();
    backoff_delay(&state, &ip).await;
    // Global lockout first: during it, even the correct password is refused
    // (429). Checking only after verify would let an attacker keep guessing
    // at full speed until the one guess that works.
    {
        let remaining = state
            .lock
            .lock()
            .ok()
            .and_then(|lock| lockout_remaining(&lock, Utc::now()));
        if let Some(secs) = remaining {
            return Err(ApiError::new(
                Error::validation(
                    "auth",
                    "password",
                    "too many failed attempts; try again later",
                ),
                state.environment,
            )
            .with_status(StatusCode::TOO_MANY_REQUESTS)
            .with_code("locked_out")
            .with_retry_after(secs.max(1) as u64));
        }
    }
    let Some(record) = current_record(&state) else {
        return Ok((
            HeaderMap::new(),
            Json(AuthStatus {
                enabled: false,
                authenticated: true,
            }),
        ));
    };
    if !verify_password(&record, &input.password) {
        if let Ok(mut lock) = state.lock.lock() {
            lock.failures += 1;
            lock.consecutive_failures += 1;
            if let Some(secs) = lockout_duration(lock.consecutive_failures) {
                lock.locked_until = Some(Utc::now() + Duration::seconds(secs));
            }
            let entry = lock.login_attempts.entry(ip).or_insert(LoginAttempt {
                count: 0,
                last: Utc::now(),
            });
            entry.count += 1;
            entry.last = Utc::now();
        }
        return Err(ApiError::new(
            Error::validation("auth", "password", "that password is not correct"),
            state.environment,
        )
        .with_status(StatusCode::UNAUTHORIZED)
        .with_code("invalid_password"));
    }

    if let Ok(mut lock) = state.lock.lock() {
        lock.login_attempts.remove(&ip);
        lock.consecutive_failures = 0;
        lock.locked_until = None;
    }

    let mut headers = HeaderMap::new();
    issue_session(&state, &mut headers);
    Ok((
        headers,
        Json(AuthStatus {
            enabled: true,
            authenticated: true,
        }),
    ))
}

/// `POST /auth/logout` -- forget this browser's session.
pub async fn logout(
    State(state): State<AppState>,
    request: axum::extract::Request,
) -> (HeaderMap, StatusCode) {
    if let Some(token) = cookie_token(&request) {
        if let Ok(mut lock) = state.lock.lock() {
            lock.sessions.remove(&token);
            lock.sessions.remove(&token_hash(&token));
        }
        persist_sessions(&state);
    }
    let mut headers = HeaderMap::new();
    clear_session_header(&mut headers, &state);
    (headers, StatusCode::NO_CONTENT)
}

/// `POST /auth/logout-all` -- end every session, everywhere, and sign this
/// browser back in on a fresh token.
///
/// The lost-phone lever: the password must be re-entered, so a session alone
/// (e.g. tabs left open on the missing device) cannot use it. Pair with
/// removing the device from the Tailscale admin console.
pub async fn logout_all(
    State(state): State<AppState>,
    Json(input): Json<PasswordInput>,
) -> ApiResult<(HeaderMap, Json<AuthStatus>)> {
    let Some(record) = current_record(&state) else {
        return Ok((
            HeaderMap::new(),
            Json(AuthStatus {
                enabled: false,
                authenticated: true,
            }),
        ));
    };
    if !verify_password(&record, &input.password) {
        return Err(ApiError::new(
            Error::validation("auth", "password", "that password is not correct"),
            state.environment,
        )
        .with_status(StatusCode::UNAUTHORIZED)
        .with_code("invalid_password"));
    }
    if let Ok(mut lock) = state.lock.lock() {
        lock.sessions.clear();
    }
    persist_sessions(&state);
    let mut headers = HeaderMap::new();
    issue_session(&state, &mut headers);
    Ok((
        headers,
        Json(AuthStatus {
            enabled: true,
            authenticated: true,
        }),
    ))
}

/// `PUT /auth/password` -- set or change the password, and enable the gate.
pub async fn set_password(
    State(state): State<AppState>,
    Json(input): Json<NewPasswordInput>,
) -> ApiResult<(HeaderMap, Json<AuthStatus>)> {
    let new_password = input.new_password.trim();
    if !credential_is_valid(new_password) {
        return Err(ApiError::new(
            Error::validation(
                "auth",
                "newPassword",
                format!(
                    "use a {MIN_PIN}-{MAX_PIN} digit PIN, or at least {MIN_PASSWORD} characters"
                ),
            ),
            state.environment,
        ));
    }

    let path = lock_path(&state).ok_or_else(|| no_data_dir(&state))?;
    let current = current_record(&state);
    if let Some(record) = &current {
        let supplied = input.current_password.as_deref().unwrap_or("");
        if !verify_password(record, supplied) {
            return Err(ApiError::new(
                Error::validation(
                    "auth",
                    "currentPassword",
                    "the current password is not correct",
                ),
                state.environment,
            )
            .with_status(StatusCode::UNAUTHORIZED)
            .with_code("invalid_password"));
        }
    }

    let record = make_record(new_password);
    write_record(&path, &record).map_err(|error| {
        ApiError::new(
            Error::Internal(format!("could not write the app lock: {error}")),
            state.environment,
        )
    })?;
    if let Ok(mut lock) = state.lock.lock() {
        lock.record = Some(record);
        lock.sessions.clear();
    }
    // Setting a password signs this browser in, so the reader is not thrown
    // straight back to the unlock screen they just came from.
    let mut headers = HeaderMap::new();
    issue_session(&state, &mut headers);
    Ok((
        headers,
        Json(AuthStatus {
            enabled: true,
            authenticated: true,
        }),
    ))
}

/// Whether session cookies must carry `Secure` for the *effective* origin.
/// Explicit config wins (unchanged); otherwise the live origin's scheme
/// decides, so a wizard-published https origin secures cookies at once and
/// unpublishing drops back to the boot rule. Falls back to boot-config
/// resolution when no live override is in play.
fn cookie_secure_effective(state: &AppState) -> bool {
    if let Some(v) = state.config.cookie_secure {
        return v;
    }
    match state.effective_public_origin() {
        Some(origin) => origin.starts_with("https://"),
        None => state.config.cookie_secure_resolved(),
    }
}

/// `POST /auth/disable` -- remove the password. Requires the password, so this
/// cannot be called by someone merely sitting at an unlocked browser.
pub async fn disable(
    State(state): State<AppState>,
    Json(input): Json<PasswordInput>,
) -> ApiResult<(HeaderMap, Json<AuthStatus>)> {
    let Some(record) = current_record(&state) else {
        return Ok((
            HeaderMap::new(),
            Json(AuthStatus {
                enabled: false,
                authenticated: true,
            }),
        ));
    };
    if !verify_password(&record, &input.password) {
        return Err(ApiError::new(
            Error::validation("auth", "password", "that password is not correct"),
            state.environment,
        )
        .with_status(StatusCode::UNAUTHORIZED)
        .with_code("invalid_password"));
    }
    // Removing the last authentication while a public origin is live would
    // make the next boot refuse to start (refuse_open_remote) with the
    // wizard's unpublish unreachable. Refuse here instead, naming the way out.
    let has_api_key = state
        .config
        .secrets
        .api_key
        .as_deref()
        .is_some_and(|k| !k.trim().is_empty());
    if !has_api_key && state.effective_public_origin().is_some() {
        return Err(ApiError::new(
            Error::validation(
                "auth",
                "password",
                "a public origin is live (Settings -> Phone access): turn phone access off first, or set API_KEY, then remove the password",
            ),
            state.environment,
        )
        .with_status(StatusCode::CONFLICT)
        .with_code("auth_lock_required_for_public_origin"));
    }
    if let Some(path) = lock_path(&state) {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(ApiError::new(
                    Error::Internal(format!("could not remove the app lock: {error}")),
                    state.environment,
                ))
            }
        }
    }
    if let Ok(mut lock) = state.lock.lock() {
        lock.record = None;
        lock.sessions.clear();
    }
    persist_sessions(&state);
    let mut headers = HeaderMap::new();
    clear_session_header(&mut headers, &state);
    Ok((
        headers,
        Json(AuthStatus {
            enabled: false,
            authenticated: true,
        }),
    ))
}

fn current_record(state: &AppState) -> Option<LockFile> {
    state.lock.lock().ok().and_then(|lock| lock.record.clone())
}

fn no_data_dir(state: &AppState) -> ApiError {
    ApiError::new(
        Error::Conflict("no data directory is configured, so the app lock cannot be stored".into()),
        state.environment,
    )
    .with_status(StatusCode::CONFLICT)
    .with_code("lock_not_configured")
}

fn make_record(password: &str) -> LockFile {
    let mut salt = [0u8; SALT_BYTES];
    SystemRandom::new()
        .fill(&mut salt)
        .expect("the system random source is available");
    LockFile {
        version: 1,
        algorithm: "pbkdf2-sha256".into(),
        iterations: ITERATIONS,
        salt: hex(&salt),
        hash: hex(&derive(password, &salt, ITERATIONS)),
    }
}

fn verify_password(record: &LockFile, password: &str) -> bool {
    let Ok(salt) = unhex(&record.salt) else {
        return false;
    };
    let Ok(expected) = unhex(&record.hash) else {
        return false;
    };
    let Ok(salt) = <[u8; SALT_BYTES]>::try_from(salt.as_slice()) else {
        return false;
    };
    let iterations = record.iterations.clamp(1, 10_000_000);
    let Some(iterations) = std::num::NonZeroU32::new(iterations) else {
        return false;
    };
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        &salt,
        password.as_bytes(),
        &expected,
    )
    .is_ok()
}

fn derive(password: &str, salt: &[u8; SALT_BYTES], iterations: u32) -> Vec<u8> {
    let mut out = vec![0u8; KEY_BYTES];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(iterations).expect("iterations are non-zero"),
        salt,
        password.as_bytes(),
        &mut out,
    );
    out
}

fn write_record(path: &Path, record: &LockFile) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    SystemRandom::new()
        .fill(&mut buf)
        .expect("the system random source is available");
    hex(&buf)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn unhex(text: &str) -> Result<Vec<u8>, ()> {
    if text.len() % 2 != 0 {
        return Err(());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks(2) {
        let pair = std::str::from_utf8(pair).map_err(|_| ())?;
        out.push(u8::from_str_radix(pair, 16).map_err(|_| ())?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    async fn state_with_dir(dir: &Path) -> AppState {
        let state = AppState::new(
            Arc::new(place_me_core::config::Config::default()),
            place_me_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        );
        state.with_data_dir(dir.to_path_buf())
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "place-me-lock-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[tokio::test]
    async fn a_password_round_trips_and_the_gate_starts_disabled() {
        let dir = temp_dir("roundtrip");
        let state = state_with_dir(&dir).await;
        assert!(!is_enabled(&state));

        let record = make_record("correct horse");
        assert!(verify_password(&record, "correct horse"));
        assert!(!verify_password(&record, "wrong horse"));
        write_record(&lock_path(&state).unwrap(), &record).unwrap();
        reload(&state);
        assert!(is_enabled(&state));
        assert!(lock_path(&state).unwrap().is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn loopback<B>(req: axum::http::Request<B>) -> axum::http::Request<B> {
        let mut req = req;
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                4000,
            ))));
        req
    }

    async fn body_json(response: axum::response::Response) -> serde_json::Value {
        use http_body_util::BodyExt;
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    #[tokio::test]
    async fn the_gate_blocks_data_until_the_password_is_entered() {
        use tower::ServiceExt;
        let dir = temp_dir("gate");
        let state = state_with_dir(&dir).await;
        let app = crate::router::router(state.clone());

        let setup = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::builder()
                    .method("PUT")
                    .uri("/auth/password")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"newPassword":"open-sesame-please-now"}"#,
                    ))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(setup.status(), StatusCode::OK);
        let cookie = setup
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();
        assert!(cookie.starts_with(&format!("{COOKIE}=")));

        let blocked = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::get("/opportunities")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(blocked.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(body_json(blocked).await["error"]["code"], "app_locked");

        let status = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::get("/auth/status")
                    .header(header::COOKIE, &cookie)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(body_json(status).await["authenticated"], true);

        let wrong = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/auth/login")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"password":"nope"}"#))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        let login = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/auth/login")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"password":"open-sesame-please-now"}"#,
                    ))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(login.status(), StatusCode::OK);

        let allowed = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::get("/opportunities")
                    .header(header::COOKIE, &cookie)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(allowed.status(), StatusCode::OK);

        let disabled = app
            .clone()
            .oneshot(loopback(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/auth/disable")
                    .header("content-type", "application/json")
                    .header(header::COOKIE, &cookie)
                    .body(axum::body::Body::from(
                        r#"{"password":"open-sesame-please-now"}"#,
                    ))
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(disabled.status(), StatusCode::OK);
        assert!(!lock_path(&state).unwrap().exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_lock_file_is_not_world_readable() {
        let dir = temp_dir("permissions");
        let state = state_with_dir(&dir).await;
        let path = lock_path(&state).unwrap();
        write_record(&path, &make_record("secret")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

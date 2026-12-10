//! Settings → data reset: return a used install to its fresh state.
//!
//! The destructive counterpart to "a new user starts with no data".
//! Guarded twice: the body must carry the exact confirmation phrase,
//! and the deletion runs in one transaction over the user-data tables
//! (children before parents). Schema, migrations, the app-lock file
//! and `secret.key` are deliberately untouched — reset clears data,
//! it does not uninstall.

use axum::extract::State;
use axum::Json;
use serde::Deserialize;

use place_me_core::error::Error;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub const RESET_CONFIRMATION: &str = "RESET MY DATA";

pub fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/settings/reset-data", axum::routing::post(reset_data))
        .route(
            "/settings/notifications",
            axum::routing::get(notify_status).post(set_notifications),
        )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResetDataInput {
    pub confirmation: String,
}

/// User-data tables in deletion order (children first). FTS shadow
/// tables follow their parents automatically via triggers/sync.
/// Excluded on purpose: nothing schema-shaped, no `_sqlx_migrations`.
const RESET_TABLES: &[&str] = &[
    "agent_messages",
    "agent_runs",
    "agent_sessions",
    "agent_providers",
    "agent_schedules",
    "agent_memories",
    "agent_usage",
    "agent_settings",
    "deliveries",
    "trust_reports",
    "domain_blocklist",
    "audit_log",
    "events",
    "activity",
    "app_opens",
    "custom_apps",
    "jobs",
    "rejects",
    "reminders",
    "milestones",
    "goals",
    "growth_items",
    "applications",
    "opportunities",
    "sources",
    "target_companies",
    "companies",
    "college_subjects",
    "college_fields",
    "college_records",
    "hackathons",
    "resources",
    "custom_skills",
    "skills",
    "perks",
    "workspace_docs",
    "workspace_folders",
    "uploads",
    "repos_cache",
    "profile_doc",
    "profile",
    "user_preferences",
];

/// `POST /settings/reset-data` — clear all user data (typed confirmation).
pub async fn reset_data(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<ResetDataInput>,
) -> ApiResult<Json<serde_json::Value>> {
    if input.confirmation.trim() != RESET_CONFIRMATION {
        return Err(ApiError::from(Error::validation(
            "settings",
            "confirmation",
            format!("type {RESET_CONFIRMATION} exactly to reset"),
        )));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let mut deleted: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for table in RESET_TABLES {
        // Table names are compile-time constants from RESET_TABLES, never
        // user input; values are never interpolated.
        let result = sqlx::query(&format!("DELETE FROM {table}"))
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        deleted.insert(table, result.rows_affected());
    }
    tx.commit().await.map_err(ApiError::from)?;
    let total: u64 = deleted.values().sum();
    tracing::warn!(rows = total, "user data reset from Settings");
    Ok(Json(serde_json::json!({
        "reset": true,
        "deletedRows": total,
        "tables": deleted,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_tables_are_unique_and_parent_safe() {
        let mut seen = std::collections::BTreeSet::new();
        for t in RESET_TABLES {
            assert!(seen.insert(*t), "duplicate table {t}");
            assert!(!t.contains("_sqlx"), "migrations must never reset: {t}");
        }
        // Children before parents for the obvious FK pairs.
        let pos = |name: &str| RESET_TABLES.iter().position(|t| *t == name).unwrap();
        assert!(pos("agent_messages") < pos("agent_runs"));
        assert!(pos("agent_runs") < pos("agent_sessions"));
        assert!(pos("applications") < pos("opportunities"));
        assert!(pos("college_subjects") < pos("college_records"));
        assert!(pos("workspace_docs") < pos("workspace_folders"));
    }
}

/// Plaintext notification-channel values as saved from Settings.
/// Field names mirror `NotifyConfig` (camelCase); empty = unset/clear.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredNotify {
    pub enabled: bool,
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub discord_webhook: Option<String>,
    pub ntfy_url: Option<String>,
    pub ntfy_topic: Option<String>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    pub notify_email: Option<String>,
}

fn merge_notify(
    base: &place_me_core::config::NotifyConfig,
    stored: &StoredNotify,
) -> place_me_core::config::NotifyConfig {
    let mut cfg = base.clone();
    cfg.enabled = stored.enabled;
    let keep = |a: &Option<String>, b: &Option<String>| match b {
        Some(v) if !v.trim().is_empty() => Some(v.clone()),
        Some(_) => None,
        None => a.clone(),
    };
    cfg.telegram_bot_token = keep(&cfg.telegram_bot_token, &stored.telegram_bot_token);
    cfg.telegram_chat_id = keep(&cfg.telegram_chat_id, &stored.telegram_chat_id);
    cfg.discord_webhook = keep(&cfg.discord_webhook, &stored.discord_webhook);
    cfg.ntfy_topic = keep(&cfg.ntfy_topic, &stored.ntfy_topic);
    cfg.ntfy_url = keep(&cfg.ntfy_url, &stored.ntfy_url);
    if cfg
        .ntfy_url
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
        && cfg.ntfy_topic.is_some()
    {
        cfg.ntfy_url = Some("https://ntfy.sh".into());
    }
    cfg.smtp_host = keep(&cfg.smtp_host, &stored.smtp_host);
    if stored.smtp_port.is_some() {
        cfg.smtp_port = stored.smtp_port;
    }
    cfg.smtp_username = keep(&cfg.smtp_username, &stored.smtp_username);
    cfg.smtp_password = keep(&cfg.smtp_password, &stored.smtp_password);
    cfg.smtp_from = keep(&cfg.smtp_from, &stored.smtp_from);
    cfg.notify_email = keep(&cfg.notify_email, &stored.notify_email);
    cfg
}

/// Loads the sealed notification blob from preferences and merges it over
/// boot config. `None` when nothing valid is stored (boot config rules).
pub async fn load_sealed_notify(state: &AppState) -> Option<place_me_core::config::NotifyConfig> {
    let sealed = state.pool_pool_sealed_notify().await.ok().flatten()?;
    let plain = place_me_db::secret_box::open(&state.secret_key, &sealed).ok()?;
    let stored: StoredNotify = serde_json::from_str(&plain).ok()?;
    Some(merge_notify(&state.config.notify, &stored))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotifySettingsInput {
    pub enabled: bool,
    #[serde(default)]
    pub telegram_bot_token: Option<String>,
    #[serde(default)]
    pub telegram_chat_id: Option<String>,
    #[serde(default)]
    pub discord_webhook: Option<String>,
    #[serde(default)]
    pub ntfy_url: Option<String>,
    #[serde(default)]
    pub ntfy_topic: Option<String>,
    #[serde(default)]
    pub smtp_host: Option<String>,
    #[serde(default)]
    pub smtp_port: Option<u16>,
    #[serde(default)]
    pub smtp_username: Option<String>,
    #[serde(default)]
    pub smtp_password: Option<String>,
    #[serde(default)]
    pub smtp_from: Option<String>,
    #[serde(default)]
    pub notify_email: Option<String>,
}

/// `GET /settings/notifications` — configured/empty state only, never values.
pub async fn notify_status(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let cfg = state.effective_notify();
    Ok(Json(serde_json::json!({
        "enabled": cfg.enabled,
        "channels": {
            "telegram": cfg.telegram_bot_token.is_some() && cfg.telegram_chat_id.is_some(),
            "discord": cfg.discord_webhook.is_some(),
            "ntfy": cfg.ntfy_topic.is_some() && cfg.ntfy_url.is_some(),
            "email": cfg.smtp_host.is_some() && cfg.notify_email.is_some(),
        },
        "fromSet": cfg.smtp_from.is_some(),
    })))
}

/// `POST /settings/notifications` — seal + persist + apply immediately.
/// Absent fields keep current values; empty strings clear them.
/// Longer passwords are edited via the clear-and-retype flow.
pub async fn set_notifications(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<NotifySettingsInput>,
) -> ApiResult<Json<serde_json::Value>> {
    let stored = StoredNotify {
        enabled: input.enabled,
        telegram_bot_token: input.telegram_bot_token.clone(),
        telegram_chat_id: input.telegram_chat_id.clone(),
        discord_webhook: input.discord_webhook.clone(),
        ntfy_url: input.ntfy_url.clone(),
        ntfy_topic: input.ntfy_topic.clone(),
        smtp_host: input.smtp_host.clone(),
        smtp_port: input.smtp_port,
        smtp_username: input.smtp_username.clone(),
        smtp_password: input.smtp_password.clone(),
        smtp_from: input.smtp_from.clone(),
        notify_email: input.notify_email.clone(),
    };
    let plain = serde_json::to_string(&stored)
        .map_err(|e| ApiError::from(Error::Internal(e.to_string())))?;
    let sealed =
        place_me_db::secret_box::seal(&state.secret_key, &plain).map_err(ApiError::from)?;
    // Persist through preferences patch (notification_settings is write-only sealed).
    let patch = place_me_core::preferences::PreferencesPatch {
        notification_settings: Some(sealed),
        ..Default::default()
    };
    place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
        .update(&patch)
        .await
        .map_err(ApiError::from)?;
    let cfg = merge_notify(&state.config.notify, &stored);
    state.set_notify(cfg);
    notify_status(State(state)).await
}

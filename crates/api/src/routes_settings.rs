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

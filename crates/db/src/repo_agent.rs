//! Storage for AI providers, their one settings row, and agent runs.
//!
//! The key is read only by [`get_provider`] and [`active_provider`]; every other
//! read selects `api_key IS NOT NULL` instead. That split is the difference
//! between "the request builder can authenticate" and "the secret travels
//! through code that has no business seeing it", and keeping it in the SQL
//! rather than in a mapper is what makes it hard to undo by accident.

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use place_me_core::agent::types::{
    AgentKind, AgentMessage, AgentRun, AgentSession, AgentSettings, Provider, ProviderConfig,
    ProviderSecret, RunStatus,
};
use place_me_core::ids::{AgentMessageId, AgentRunId, AgentSessionId, ProviderId};

use crate::error::{DbError, Result};
use crate::repo_preferences::USER_ID;
use crate::row::{int, opt_string, string, wire_instant};

const PROVIDER_COLUMNS: &str = "id, preset, label, base_url, model, is_local, enabled,
                                api_key IS NOT NULL AS has_key, key_hint, fallback_models,
                                created_at, updated_at";

const SESSION_COLUMNS: &str = "s.id, s.agent, s.title, s.created_at, s.updated_at,
    (SELECT COUNT(*) FROM agent_runs r WHERE r.session_id = s.id) AS run_count,
    (SELECT r.id FROM agent_runs r WHERE r.session_id = s.id
      ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1) AS last_run_id,
    (SELECT r.status FROM agent_runs r WHERE r.session_id = s.id
      ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1) AS last_status";

pub struct SqliteAgentRepo {
    pool: SqlitePool,
    key: Vec<u8>,
}

/// Seals a plaintext provider key for storage; `None` stays `None`.
fn seal_key(key: &[u8], plain: Option<&str>) -> Result<Option<String>> {
    match plain {
        None => Ok(None),
        Some(v) if v.trim().is_empty() => Ok(None),
        Some(v) => Ok(Some(crate::secret_box::seal(key, v)?)),
    }
}

/// Opens a stored provider key. Legacy plaintext (pre-encryption rows)
/// passes through; the caller re-seals it on read (see `open_stored_key`).
fn open_key(key: &[u8], stored: &str) -> Result<String> {
    crate::secret_box::open(key, stored)
}

/// Encrypts every legacy plaintext provider key in place. Called from
/// `pool::open` for file-backed databases so a copied DB holds no
/// plaintext keys. Idempotent: sealed rows are skipped.
pub async fn encrypt_legacy_provider_keys(pool: &SqlitePool, key: &[u8]) -> Result<()> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, api_key FROM agent_providers WHERE api_key IS NOT NULL")
            .fetch_all(pool)
            .await?;
    for (id, stored) in rows {
        if crate::secret_box::is_sealed(&stored) || stored.trim().is_empty() {
            continue;
        }
        let sealed = crate::secret_box::seal(key, &stored)?;
        sqlx::query("UPDATE agent_providers SET api_key = ? WHERE id = ?")
            .bind(&sealed)
            .bind(&id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

impl SqliteAgentRepo {
    pub fn new(pool: SqlitePool) -> Self {
        // In-memory/test pools have no data dir: an ephemeral key seals
        // values for the life of this repo instance, never touching disk.
        let key = crate::secret_box::ephemeral_key().unwrap_or_default();
        Self { pool, key }
    }

    /// Repo bound to a persistent master key (file-backed databases).
    pub fn with_key(pool: SqlitePool, key: Vec<u8>) -> Self {
        Self { pool, key }
    }

    pub fn with_data_dir(pool: SqlitePool, dir: &std::path::Path) -> Result<Self> {
        Ok(Self {
            key: crate::secret_box::load_or_create_key(dir)?,
            pool,
        })
    }

    /// Whether one more model call fits under today's cap, reserving it if so.
    ///
    /// A reservation, not a count-after: two turns racing must not both see the
    /// same free slot and overshoot the ceiling.
    pub async fn try_record_call(&self, day: &str, cap: u32, now: DateTime<Utc>) -> Result<bool> {
        let result = sqlx::query(
            "INSERT INTO agent_usage (day, calls, updated_at) VALUES (?, 1, ?)
             ON CONFLICT (day) DO UPDATE
                SET calls = calls + 1, updated_at = excluded.updated_at
              WHERE agent_usage.calls < ?",
        )
        .bind(day)
        .bind(wire_instant(now))
        .bind(cap as i64)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn calls_today(&self, day: &str) -> Result<i64> {
        let calls: Option<i64> = sqlx::query_scalar("SELECT calls FROM agent_usage WHERE day = ?")
            .bind(day)
            .fetch_optional(&self.pool)
            .await?;
        Ok(calls.unwrap_or(0))
    }

    /// The access groups stored on a run, for the approve path.
    ///
    /// A proposal can only exist if its tool was offered under these groups, so
    /// re-reading them keeps enforcement identical after a pause.
    pub async fn run_exclude(&self, id: AgentRunId) -> Result<Vec<String>> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT input_json FROM agent_runs WHERE id = ?")
                .bind(id.to_string())
                .fetch_optional(&self.pool)
                .await?;
        Ok(raw
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| {
                serde_json::from_value::<Vec<String>>(value.get("exclude")?.clone()).ok()
            })
            .unwrap_or_default())
    }

    // ------------------------------------------------------------ providers

    pub async fn list_providers(&self) -> Result<Vec<Provider>> {
        let rows = sqlx::query(&format!(
            "SELECT {PROVIDER_COLUMNS} FROM agent_providers ORDER BY created_at ASC"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map_provider).collect())
    }

    /// Read one provider *with* its key, for an outbound call or a patch that
    /// needs to preserve it. This is the only path that selects the key.
    pub async fn get_provider(&self, id: ProviderId) -> Result<ProviderSecret> {
        let row = sqlx::query(&format!(
            "SELECT {PROVIDER_COLUMNS}, api_key FROM agent_providers WHERE id = ?"
        ))
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| DbError::from(place_me_core::error::Error::not_found("provider", id)))?;

        let stored = opt_string(&row, "api_key").filter(|k| !k.trim().is_empty());
        let api_key = match stored {
            None => None,
            Some(v) if !crate::secret_box::is_sealed(&v) => {
                // Legacy plaintext row: return it, and seal it in place so
                // the next copy of this database holds no plaintext.
                let sealed = crate::secret_box::seal(&self.key, &v)?;
                let _ = sqlx::query("UPDATE agent_providers SET api_key = ? WHERE id = ?")
                    .bind(&sealed)
                    .bind(id.to_string())
                    .execute(&self.pool)
                    .await;
                Some(v)
            }
            Some(v) => Some(open_key(&self.key, &v)?),
        };
        Ok(ProviderSecret {
            provider: map_provider(&row),
            api_key,
        })
    }

    pub async fn create_provider(
        &self,
        cfg: &ProviderConfig,
        now: DateTime<Utc>,
    ) -> Result<Provider> {
        let id = ProviderId::new();
        let stamp = wire_instant(now);
        let stored_key = seal_key(&self.key, cfg.api_key.as_deref())?;
        sqlx::query(
            "INSERT INTO agent_providers
                (id, preset, label, base_url, api_key, key_hint, fallback_models, model,
                 is_local, enabled, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(&cfg.preset)
        .bind(&cfg.label)
        .bind(&cfg.base_url)
        .bind(stored_key.as_deref())
        .bind(place_me_core::agent::types::key_hint(
            cfg.api_key.as_deref(),
        ))
        .bind(serde_json::to_string(&cfg.fallback_models).unwrap_or_else(|_| "[]".to_string()))
        .bind(&cfg.model)
        .bind(if cfg.is_local { 1 } else { 0 })
        .bind(if cfg.enabled { 1 } else { 0 })
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;

        Ok(Provider {
            id,
            preset: cfg.preset.clone(),
            label: cfg.label.clone(),
            base_url: cfg.base_url.clone(),
            model: cfg.model.clone(),
            is_local: cfg.is_local,
            enabled: cfg.enabled,
            has_key: cfg.api_key.is_some(),
            key_hint: place_me_core::agent::types::key_hint(cfg.api_key.as_deref()),
            fallback_models: cfg.fallback_models.clone(),
            created_at: stamp.clone(),
            updated_at: stamp,
        })
    }

    pub async fn update_provider(
        &self,
        id: ProviderId,
        cfg: &ProviderConfig,
        now: DateTime<Utc>,
    ) -> Result<Provider> {
        let stamp = wire_instant(now);
        let stored_key = seal_key(&self.key, cfg.api_key.as_deref())?;
        let result = sqlx::query(
            "UPDATE agent_providers
                SET label = ?, base_url = ?, api_key = ?, key_hint = ?, fallback_models = ?,
                    model = ?, is_local = ?, enabled = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&cfg.label)
        .bind(&cfg.base_url)
        .bind(stored_key.as_deref())
        .bind(place_me_core::agent::types::key_hint(
            cfg.api_key.as_deref(),
        ))
        .bind(serde_json::to_string(&cfg.fallback_models).unwrap_or_else(|_| "[]".to_string()))
        .bind(&cfg.model)
        .bind(if cfg.is_local { 1 } else { 0 })
        .bind(if cfg.enabled { 1 } else { 0 })
        .bind(&stamp)
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(place_me_core::error::Error::not_found("provider", id).into());
        }
        // Re-read rather than hand-building the row: `created_at` belongs to the
        // database, and an update that invented one would report a timestamp the
        // row does not have.
        Ok(self.get_provider(id).await?.provider)
    }

    pub async fn delete_provider(&self, id: ProviderId) -> Result<bool> {
        let result = sqlx::query("DELETE FROM agent_providers WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    // ------------------------------------------------------------- settings

    /// The settings row, created on first read like preferences.
    pub async fn settings(&self) -> Result<AgentSettings> {
        let row = sqlx::query(
            "SELECT active_provider_id, external_consent, share_personal_details,
                    timeout_secs, daily_call_cap
               FROM agent_settings WHERE user_id = ?",
        )
        .bind(USER_ID)
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = row {
            return Ok(map_settings(&row));
        }

        sqlx::query(
            "INSERT INTO agent_settings
                (user_id, external_consent, share_personal_details, timeout_secs,
                 daily_call_cap, updated_at)
             VALUES (?, 0, 0, ?, ?, ?) ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(USER_ID)
        .bind(place_me_core::agent::DEFAULT_TIMEOUT_SECS as i64)
        .bind(place_me_core::agent::DEFAULT_DAILY_CALL_CAP as i64)
        .bind(wire_instant(Utc::now()))
        .execute(&self.pool)
        .await?;

        let row = sqlx::query(
            "SELECT active_provider_id, external_consent, share_personal_details,
                    timeout_secs, daily_call_cap
               FROM agent_settings WHERE user_id = ?",
        )
        .bind(USER_ID)
        .fetch_one(&self.pool)
        .await?;
        Ok(map_settings(&row))
    }

    /// Replace the settings row. The handler has already checked that the
    /// provider exists, so a missing row never reaches the foreign key.
    pub async fn put_settings(
        &self,
        settings: &AgentSettings,
        now: DateTime<Utc>,
    ) -> Result<AgentSettings> {
        sqlx::query(
            "INSERT INTO agent_settings
                (user_id, active_provider_id, external_consent, share_personal_details,
                 timeout_secs, daily_call_cap, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (user_id) DO UPDATE SET
                active_provider_id = excluded.active_provider_id,
                external_consent = excluded.external_consent,
                share_personal_details = excluded.share_personal_details,
                timeout_secs = excluded.timeout_secs,
                daily_call_cap = excluded.daily_call_cap,
                updated_at = excluded.updated_at",
        )
        .bind(USER_ID)
        .bind(settings.active_provider_id.map(|id| id.to_string()))
        .bind(if settings.external_consent { 1 } else { 0 })
        .bind(if settings.share_personal_details {
            1
        } else {
            0
        })
        .bind(settings.timeout_secs as i64)
        .bind(settings.daily_call_cap as i64)
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;
        self.settings().await
    }

    /// The provider to call, resolved through the settings row.
    ///
    /// Returns `Ok(None)` when nothing is selected and `Ok(Some)` only for an
    /// enabled provider. A row that was disabled after selection is reported as
    /// absent rather than called, so "disabled" means what it says.
    pub async fn active_provider(&self) -> Result<Option<ProviderSecret>> {
        let settings = self.settings().await?;
        let Some(id) = settings.active_provider_id else {
            return Ok(None);
        };
        match self.get_provider(id).await {
            Ok(secret) if secret.provider.enabled => Ok(Some(secret)),
            Ok(_) => Ok(None),
            // The FK sets the column to NULL on delete, so this is a race at
            // worst; treating it as "nothing selected" is honest either way.
            Err(DbError::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    // -------------------------------------------------------------- sessions

    /// Create a saved conversation. The title is chosen by the route from the
    /// first message and is not generated by a model.
    pub async fn create_session(
        &self,
        agent: AgentKind,
        title: &str,
        now: DateTime<Utc>,
    ) -> Result<AgentSession> {
        let id = AgentSessionId::new();
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO agent_sessions (id, agent, title, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(agent.as_str())
        .bind(title)
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get_session(id)
            .await?
            .ok_or_else(|| DbError::not_found("agent session", id))
    }

    pub async fn get_session(&self, id: AgentSessionId) -> Result<Option<AgentSession>> {
        let row = sqlx::query(&format!(
            "SELECT {SESSION_COLUMNS} FROM agent_sessions s WHERE s.id = ?"
        ))
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_session).transpose()
    }

    pub async fn list_sessions(&self, agent: AgentKind, limit: i64) -> Result<Vec<AgentSession>> {
        let rows = sqlx::query(&format!(
            "SELECT {SESSION_COLUMNS} FROM agent_sessions s
              WHERE s.agent = ? ORDER BY s.updated_at DESC, s.created_at DESC LIMIT ?"
        ))
        .bind(agent.as_str())
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_session).collect()
    }

    /// Rename a session. Returns false when it does not exist.
    pub async fn rename_session(
        &self,
        id: AgentSessionId,
        title: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result =
            sqlx::query("UPDATE agent_sessions SET title = ?, updated_at = ? WHERE id = ?")
                .bind(title)
                .bind(wire_instant(now))
                .bind(id.to_string())
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Bump the thread to the top when a new turn starts.
    pub async fn touch_session(&self, id: AgentSessionId, now: DateTime<Utc>) -> Result<()> {
        sqlx::query("UPDATE agent_sessions SET updated_at = ? WHERE id = ?")
            .bind(wire_instant(now))
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Hard-delete a saved conversation and every run in it.
    ///
    /// Refused while a run is live: deleting the row a background task is
    /// writing to would turn a running task into a silent orphan. The reader can
    /// stop it first, then delete.
    pub async fn delete_session(&self, id: AgentSessionId) -> Result<bool> {
        let active: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM agent_runs
              WHERE session_id = ? AND status IN ('running', 'waiting')",
        )
        .bind(id.to_string())
        .fetch_one(&self.pool)
        .await?;
        if active > 0 {
            return Err(DbError::Conflict(
                "stop the running task before deleting this session".to_string(),
            ));
        }
        let result = sqlx::query("DELETE FROM agent_sessions WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    // ----------------------------------------------------------------- runs

    /// Insert a run as `running` before the provider is called.
    // One row, explicit fields. A builder would add indirection without
    // reducing the number of values the caller must supply.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_run(
        &self,
        agent: AgentKind,
        kind: &str,
        session_id: Option<AgentSessionId>,
        provider_id: Option<ProviderId>,
        model: Option<&str>,
        input: &serde_json::Value,
        now: DateTime<Utc>,
    ) -> Result<AgentRunId> {
        let id = AgentRunId::new();
        sqlx::query(
            "INSERT INTO agent_runs
                (id, agent, kind, session_id, status, provider_id, model, input_json, created_at)
             VALUES (?, ?, ?, ?, 'running', ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(agent.as_str())
        .bind(kind)
        .bind(session_id.map(|s| s.to_string()))
        .bind(provider_id.map(|p| p.to_string()))
        .bind(model)
        .bind(serde_json::to_string(input).unwrap_or_else(|_| "{}".to_string()))
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    /// Mark every in-flight run as interrupted.
    ///
    /// A run executes inside one server process. After a restart nothing can
    /// still be working on a row left `running`, so showing it as live in the
    /// console would be a lie. Called once as the server starts.
    pub async fn interrupt_running(&self, now: DateTime<Utc>, message: &str) -> Result<u64> {
        let result = sqlx::query(
            "UPDATE agent_runs
                SET status = 'error', error = ?, finished_at = ?
              WHERE status = 'running'",
        )
        .bind(message)
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    pub async fn finish_run(
        &self,
        id: AgentRunId,
        status: RunStatus,
        output: Option<&serde_json::Value>,
        error: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_runs
                SET status = ?, output_json = ?, error = ?, finished_at = ?
              WHERE id = ?",
        )
        .bind(status.as_str())
        .bind(output.map(|v| serde_json::to_string(v).unwrap_or_else(|_| "null".to_string())))
        .bind(error)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The agent loop's transcript. An absent or unreadable array is empty
    /// rather than an error: the column is ours, and a corrupt one should not
    /// stop a reader from seeing the run.
    pub async fn steps(&self, id: AgentRunId) -> Result<Vec<serde_json::Value>> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT steps_json FROM agent_runs WHERE id = ?")
                .bind(id.to_string())
                .fetch_optional(&self.pool)
                .await?;
        Ok(raw
            .and_then(|text| serde_json::from_str::<Vec<serde_json::Value>>(&text).ok())
            .unwrap_or_default())
    }

    pub async fn save_steps(&self, id: AgentRunId, steps: &[serde_json::Value]) -> Result<()> {
        sqlx::query("UPDATE agent_runs SET steps_json = ? WHERE id = ?")
            .bind(serde_json::to_string(steps).unwrap_or_else(|_| "[]".to_string()))
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Change the lifecycle without stamping `finished_at`. Only `waiting` uses
    /// this today: the run is paused, not over.
    pub async fn set_status(&self, id: AgentRunId, status: RunStatus) -> Result<()> {
        sqlx::query("UPDATE agent_runs SET status = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Move a waiting run to running, exactly once.
    ///
    /// Two approval clicks can arrive together. The `WHERE status = 'waiting'`
    /// makes the database pick one winner, so a double click cannot run a write
    /// twice.
    pub async fn claim_waiting(&self, id: AgentRunId) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE agent_runs SET status = 'running' WHERE id = ? AND status = 'waiting'",
        )
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Stop a waiting run, exactly once, without running any proposed change.
    pub async fn cancel_waiting(&self, id: AgentRunId, now: DateTime<Utc>) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE agent_runs
                SET status = 'cancelled', finished_at = ?
              WHERE id = ? AND status = 'waiting'",
        )
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Reopen a finished run for another message, exactly once.
    ///
    /// The output and error of the previous turn are cleared; the transcript is
    /// kept, which is what makes a follow-up a continuation rather than a new
    /// task. Only a terminal run can be reopened.
    pub async fn reopen_run(&self, id: AgentRunId) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE agent_runs
                SET status = 'running', output_json = NULL, error = NULL, finished_at = NULL
              WHERE id = ? AND status IN ('done', 'error', 'cancelled')",
        )
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn get_run(&self, id: AgentRunId) -> Result<Option<AgentRun>> {
        let row = sqlx::query(
            "SELECT id, agent, kind, session_id, status, provider_id, model, output_json, error,
                    created_at, finished_at
               FROM agent_runs WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(map_run).transpose()
    }

    pub async fn list_runs(&self, agent: Option<AgentKind>, limit: i64) -> Result<Vec<AgentRun>> {
        let rows = if let Some(agent) = agent {
            sqlx::query(
                "SELECT id, agent, kind, session_id, status, provider_id, model, output_json, error,
                        created_at, finished_at
                   FROM agent_runs WHERE agent = ? ORDER BY created_at DESC LIMIT ?",
            )
            .bind(agent.as_str())
            .bind(limit.clamp(1, 100))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                "SELECT id, agent, kind, session_id, status, provider_id, model, output_json, error,
                        created_at, finished_at
                   FROM agent_runs ORDER BY created_at DESC LIMIT ?",
            )
            .bind(limit.clamp(1, 100))
            .fetch_all(&self.pool)
            .await?
        };
        rows.iter().map(map_run).collect()
    }

    /// Every run in one saved conversation, oldest first.
    pub async fn list_runs_for_session(&self, session_id: AgentSessionId) -> Result<Vec<AgentRun>> {
        let rows = sqlx::query(
            "SELECT id, agent, kind, session_id, status, provider_id, model, output_json, error,
                    created_at, finished_at
               FROM agent_runs WHERE session_id = ? ORDER BY created_at ASC, rowid ASC",
        )
        .bind(session_id.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_run).collect()
    }

    // ------------------------------------------------------------- messages

    pub async fn append_message(
        &self,
        agent: AgentKind,
        role: &str,
        content: &str,
        now: DateTime<Utc>,
    ) -> Result<AgentMessage> {
        let id = AgentMessageId::new();
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO agent_messages (id, agent, role, content, created_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(agent.as_str())
        .bind(role)
        .bind(content)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        Ok(AgentMessage {
            id,
            agent,
            role: role.to_string(),
            content: content.to_string(),
            created_at: stamp,
        })
    }

    pub async fn messages(&self, agent: AgentKind, limit: i64) -> Result<Vec<AgentMessage>> {
        // Newest first in SQL, reversed here: the chat is read top to bottom.
        let rows = sqlx::query(
            "SELECT id, agent, role, content, created_at
               FROM agent_messages WHERE agent = ?
              ORDER BY created_at DESC LIMIT ?",
        )
        .bind(agent.as_str())
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;

        let mut out: Vec<AgentMessage> = rows
            .iter()
            .map(|r| AgentMessage {
                id: AgentMessageId::parse(&string(r, "id"))
                    .unwrap_or_else(|_| AgentMessageId::new()),
                agent: AgentKind::parse(&string(r, "agent")).unwrap_or(agent),
                role: string(r, "role"),
                content: string(r, "content"),
                created_at: string(r, "created_at"),
            })
            .collect();
        out.reverse();
        Ok(out)
    }
}

fn map_provider(row: &sqlx::sqlite::SqliteRow) -> Provider {
    Provider {
        id: ProviderId::parse(&string(row, "id")).unwrap_or_else(|_| ProviderId::new()),
        preset: string(row, "preset"),
        label: string(row, "label"),
        base_url: string(row, "base_url"),
        model: string(row, "model"),
        is_local: int(row, "is_local") != 0,
        enabled: int(row, "enabled") != 0,
        has_key: int(row, "has_key") != 0,
        key_hint: opt_string(row, "key_hint"),
        fallback_models: opt_string(row, "fallback_models")
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .unwrap_or_default(),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    }
}

fn map_settings(row: &sqlx::sqlite::SqliteRow) -> AgentSettings {
    AgentSettings {
        active_provider_id: opt_string(row, "active_provider_id")
            .and_then(|s| ProviderId::parse(&s).ok()),
        external_consent: int(row, "external_consent") != 0,
        share_personal_details: int(row, "share_personal_details") != 0,
        timeout_secs: int(row, "timeout_secs").clamp(5, 600) as u32,
        daily_call_cap: int(row, "daily_call_cap").clamp(1, 10_000) as u32,
    }
}

fn map_session(row: &sqlx::sqlite::SqliteRow) -> Result<AgentSession> {
    Ok(AgentSession {
        id: AgentSessionId::parse(&string(row, "id")).unwrap_or_else(|_| AgentSessionId::new()),
        agent: AgentKind::parse(&string(row, "agent")).ok_or_else(|| {
            DbError::corrupt(
                "agent_session",
                "agent",
                format!("unknown agent {:?}", string(row, "agent")),
            )
        })?,
        title: string(row, "title"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
        run_count: int(row, "run_count"),
        last_run_id: opt_string(row, "last_run_id").and_then(|s| AgentRunId::parse(&s).ok()),
        last_status: opt_string(row, "last_status").and_then(|s| RunStatus::parse(&s)),
    })
}

fn map_run(row: &sqlx::sqlite::SqliteRow) -> Result<AgentRun> {
    let output = opt_string(row, "output_json")
        .map(|raw| {
            serde_json::from_str(&raw)
                .map_err(|e| DbError::corrupt("agent_run", "output_json", e.to_string()))
        })
        .transpose()?;

    Ok(AgentRun {
        id: AgentRunId::parse(&string(row, "id")).unwrap_or_else(|_| AgentRunId::new()),
        agent: AgentKind::parse(&string(row, "agent")).ok_or_else(|| {
            DbError::corrupt(
                "agent_run",
                "agent",
                format!("unknown agent {:?}", string(row, "agent")),
            )
        })?,
        kind: string(row, "kind"),
        session_id: opt_string(row, "session_id").and_then(|s| AgentSessionId::parse(&s).ok()),
        status: RunStatus::parse(&string(row, "status")).ok_or_else(|| {
            DbError::corrupt(
                "agent_run",
                "status",
                format!("unknown status {:?}", string(row, "status")),
            )
        })?,
        provider_id: opt_string(row, "provider_id").and_then(|s| ProviderId::parse(&s).ok()),
        model: opt_string(row, "model"),
        output,
        error: opt_string(row, "error"),
        created_at: string(row, "created_at"),
        finished_at: opt_string(row, "finished_at"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use place_me_core::agent::types::{apply_patch, resolve_create, ProviderInput, ProviderPatch};

    async fn repo() -> SqliteAgentRepo {
        SqliteAgentRepo::new(crate::pool::open_in_memory().await.unwrap())
    }

    fn cfg(preset: &str, label: &str) -> ProviderConfig {
        resolve_create(&ProviderInput {
            preset: preset.to_string(),
            label: label.to_string(),
            base_url: None,
            model: None,
            api_key: None,
            is_local: None,
            enabled: None,
            fallback_models: None,
        })
        .unwrap()
    }

    #[tokio::test]
    async fn settings_start_with_nothing_selected_and_consent_off() {
        let repo = repo().await;
        let s = repo.settings().await.unwrap();
        assert_eq!(s.active_provider_id, None);
        assert!(!s.external_consent);
        assert!(!s.share_personal_details);
        assert_eq!(s.timeout_secs, 60);
    }

    #[tokio::test]
    async fn a_provider_round_trips_and_has_key_reports_the_secret_without_it() {
        let repo = repo().await;
        let mut c = cfg("groq", "Groq");
        c.api_key = Some("sk-test-123".to_string());
        let created = repo.create_provider(&c, Utc::now()).await.unwrap();
        assert!(created.has_key);

        let listed = repo.list_providers().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].has_key);
        let json = serde_json::to_string(&listed[0]).unwrap();
        assert!(
            !json.contains("sk-test-123"),
            "the key must not serialize: {json}"
        );

        let secret = repo.get_provider(created.id).await.unwrap();
        assert_eq!(secret.api_key.as_deref(), Some("sk-test-123"));
    }

    #[tokio::test]
    async fn provider_keys_are_sealed_at_rest_in_a_file_backed_db() {
        // The claim that matters: a copied database file contains no
        // plaintext provider key, yet the repo still reads it back.
        let dir = std::env::temp_dir().join(format!(
            "place-me-secretbox-it-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let db_path = dir.join("place-me.db");
        let pool = crate::pool::open(db_path.to_str().expect("utf8"), 1)
            .await
            .expect("open file db");
        let key = crate::secret_box::load_or_create_key(&dir).expect("key");
        let repo = SqliteAgentRepo::with_key(pool.clone(), key);
        let mut c = cfg("groq", "Groq");
        c.api_key = Some("sk-live-secret-9999".to_string());
        let created = repo.create_provider(&c, Utc::now()).await.expect("create");

        let raw: String = sqlx::query_scalar("SELECT api_key FROM agent_providers WHERE id = ?")
            .bind(created.id.to_string())
            .fetch_one(&pool)
            .await
            .expect("raw row");
        assert!(
            raw.starts_with("enc:v1:"),
            "stored value must be sealed: {raw}"
        );
        assert!(
            !raw.contains("sk-live-secret-9999"),
            "plaintext leaked: {raw}"
        );

        let secret = repo.get_provider(created.id).await.expect("read back");
        assert_eq!(secret.api_key.as_deref(), Some("sk-live-secret-9999"));
        pool.close().await;
        let bytes = std::fs::read(&db_path).expect("db file");
        assert!(
            !bytes
                .windows(b"sk-live-secret-9999".len())
                .any(|w| w == b"sk-live-secret-9999"),
            "copied DB file contains the plaintext key"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cap_reserves_calls_and_refuses_past_the_ceiling() {
        let repo = repo().await;
        let day = "2026-10-20";
        assert!(repo.try_record_call(day, 2, Utc::now()).await.unwrap());
        assert!(repo.try_record_call(day, 2, Utc::now()).await.unwrap());
        assert!(!repo.try_record_call(day, 2, Utc::now()).await.unwrap());
        assert_eq!(repo.calls_today(day).await.unwrap(), 2);
    }

    #[tokio::test]
    async fn deleting_the_active_provider_clears_the_selection() {
        let repo = repo().await;
        let created = repo
            .create_provider(&cfg("ollama", "Ollama"), Utc::now())
            .await
            .unwrap();
        repo.put_settings(
            &AgentSettings {
                active_provider_id: Some(created.id),
                external_consent: true,
                share_personal_details: true,
                timeout_secs: 90,
                daily_call_cap: 50,
            },
            Utc::now(),
        )
        .await
        .unwrap();
        assert!(repo.active_provider().await.unwrap().is_some());

        assert!(repo.delete_provider(created.id).await.unwrap());
        let settings = repo.settings().await.unwrap();
        assert_eq!(settings.active_provider_id, None);
        assert!(repo.active_provider().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_disabled_provider_is_not_returned_as_active() {
        let repo = repo().await;
        let created = repo
            .create_provider(&cfg("ollama", "Ollama"), Utc::now())
            .await
            .unwrap();
        repo.put_settings(
            &AgentSettings {
                active_provider_id: Some(created.id),
                external_consent: false,
                share_personal_details: false,
                timeout_secs: 60,
                daily_call_cap: 50,
            },
            Utc::now(),
        )
        .await
        .unwrap();

        let secret = repo.get_provider(created.id).await.unwrap();
        let patch = ProviderPatch {
            enabled: Some(false),
            ..ProviderPatch::default()
        };
        let next = apply_patch(
            &ProviderConfig {
                preset: secret.provider.preset.clone(),
                label: secret.provider.label.clone(),
                base_url: secret.provider.base_url.clone(),
                model: secret.provider.model.clone(),
                api_key: secret.api_key.clone(),
                is_local: secret.provider.is_local,
                enabled: secret.provider.enabled,
                fallback_models: secret.provider.fallback_models.clone(),
            },
            &patch,
        )
        .unwrap();
        repo.update_provider(created.id, &next, Utc::now())
            .await
            .unwrap();
        assert!(repo.active_provider().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn startup_interrupts_only_the_runs_left_running() {
        let repo = repo().await;
        let stuck = repo
            .start_run(
                AgentKind::Copilot,
                "agent",
                None,
                None,
                None,
                &serde_json::json!({"message":"old"}),
                Utc::now(),
            )
            .await
            .unwrap();
        let finished = repo
            .start_run(
                AgentKind::Copilot,
                "agent",
                None,
                None,
                None,
                &serde_json::json!({"message":"new"}),
                Utc::now(),
            )
            .await
            .unwrap();
        repo.finish_run(finished, RunStatus::Done, None, None, Utc::now())
            .await
            .unwrap();

        let count = repo
            .interrupt_running(Utc::now(), "the server restarted")
            .await
            .unwrap();
        assert_eq!(count, 1);

        let stuck = repo.get_run(stuck).await.unwrap().unwrap();
        assert_eq!(stuck.status, RunStatus::Error);
        assert_eq!(stuck.error.as_deref(), Some("the server restarted"));
        assert!(stuck.finished_at.is_some());
        let finished = repo.get_run(finished).await.unwrap().unwrap();
        assert_eq!(finished.status, RunStatus::Done);
    }

    #[tokio::test]
    async fn a_run_records_running_then_its_outcome() {
        let repo = repo().await;
        let id = repo
            .start_run(
                AgentKind::Doctor,
                "doctor-chat",
                None,
                None,
                None,
                &serde_json::json!({"q":"hi"}),
                Utc::now(),
            )
            .await
            .unwrap();
        let running = repo.get_run(id).await.unwrap().unwrap();
        assert_eq!(running.status, RunStatus::Running);
        assert!(running.output.is_none());

        repo.finish_run(
            id,
            RunStatus::Done,
            Some(&serde_json::json!({"answer":"ok"})),
            None,
            Utc::now(),
        )
        .await
        .unwrap();
        let done = repo.get_run(id).await.unwrap().unwrap();
        assert_eq!(done.status, RunStatus::Done);
        assert_eq!(done.output.unwrap()["answer"], "ok");
        assert!(done.finished_at.is_some());
    }
}

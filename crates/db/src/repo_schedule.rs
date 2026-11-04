use chrono::{DateTime, Utc};
use sqlx::sqlite::SqliteRow;
use sqlx::SqlitePool;

use career_os_core::ids::AgentScheduleId;
use career_os_core::schedule::{AgentSchedule, ScheduleDraft};

use crate::error::{DbError, Result};
use crate::row::{flag, opt_string, string, string_list, wire_instant};

const COLUMNS: &str = "s.id, s.name, s.prompt, s.cron, s.enabled, s.exclude_json,
                       s.next_run_at, s.last_run_at, s.last_run_id, s.last_error,
                       s.created_at, s.updated_at, r.status AS last_run_status";

const FROM: &str = "agent_schedules s
                    LEFT JOIN agent_runs r ON r.id = s.last_run_id";

pub struct SqliteScheduleRepo {
    pool: SqlitePool,
}

impl SqliteScheduleRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<AgentSchedule>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM {FROM}
             ORDER BY s.enabled DESC, s.next_run_at IS NULL, s.next_run_at ASC, s.created_at ASC"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_schedule).collect()
    }

    pub async fn get(&self, id: AgentScheduleId) -> Result<Option<AgentSchedule>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM {FROM} WHERE s.id = ?"))
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(map_schedule).transpose()
    }

    pub async fn create(
        &self,
        draft: &ScheduleDraft,
        enabled: bool,
        exclude: &[String],
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<AgentSchedule> {
        let id = AgentScheduleId::new();
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO agent_schedules
                (id, name, prompt, cron, enabled, exclude_json, next_run_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id.to_string())
        .bind(&draft.name)
        .bind(&draft.prompt)
        .bind(&draft.cron)
        .bind(if enabled { 1 } else { 0 })
        .bind(serde_json::to_string(exclude).unwrap_or_else(|_| "[]".to_string()))
        .bind(next_run_at.map(wire_instant))
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get(id)
            .await?
            .ok_or_else(|| DbError::corrupt("agent_schedule", "id", id.to_string()))
    }

    pub async fn update(
        &self,
        id: AgentScheduleId,
        draft: &ScheduleDraft,
        enabled: bool,
        exclude: &[String],
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<Option<AgentSchedule>> {
        let result = sqlx::query(
            "UPDATE agent_schedules
                SET name = ?, prompt = ?, cron = ?, enabled = ?, exclude_json = ?,
                    next_run_at = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(&draft.name)
        .bind(&draft.prompt)
        .bind(&draft.cron)
        .bind(if enabled { 1 } else { 0 })
        .bind(serde_json::to_string(exclude).unwrap_or_else(|_| "[]".to_string()))
        .bind(next_run_at.map(wire_instant))
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get(id).await
    }

    pub async fn delete(&self, id: AgentScheduleId) -> Result<bool> {
        let result = sqlx::query("DELETE FROM agent_schedules WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn due(&self, now: DateTime<Utc>, limit: i64) -> Result<Vec<AgentSchedule>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM {FROM}
              WHERE s.enabled = 1 AND s.next_run_at IS NOT NULL AND s.next_run_at <= ?
              ORDER BY s.next_run_at ASC LIMIT ?"
        ))
        .bind(wire_instant(now))
        .bind(limit.clamp(1, 20))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_schedule).collect()
    }

    pub async fn claim(
        &self,
        id: AgentScheduleId,
        expected_next: &str,
        next_run_at: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE agent_schedules
                SET next_run_at = ?, updated_at = ?
              WHERE id = ? AND enabled = 1 AND next_run_at = ?",
        )
        .bind(next_run_at.map(wire_instant))
        .bind(wire_instant(now))
        .bind(id.to_string())
        .bind(expected_next)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    pub async fn record_run(
        &self,
        id: AgentScheduleId,
        run_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_schedules
                SET last_run_at = ?, last_run_id = ?, last_error = NULL, updated_at = ?
              WHERE id = ?",
        )
        .bind(wire_instant(now))
        .bind(run_id)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn record_error(
        &self,
        id: AgentScheduleId,
        error: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE agent_schedules
                SET last_run_at = ?, last_error = ?, updated_at = ?
              WHERE id = ?",
        )
        .bind(wire_instant(now))
        .bind(error)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn map_schedule(row: &SqliteRow) -> Result<AgentSchedule> {
    let id = AgentScheduleId::parse(&string(row, "id"))
        .map_err(|e| DbError::corrupt("agent_schedule", "id", e))?;
    Ok(AgentSchedule {
        id,
        name: string(row, "name"),
        prompt: string(row, "prompt"),
        cron: string(row, "cron"),
        enabled: flag(row, "enabled"),
        exclude: string_list(row, "exclude_json"),
        next_run_at: opt_string(row, "next_run_at"),
        last_run_at: opt_string(row, "last_run_at"),
        last_run_id: opt_string(row, "last_run_id"),
        last_run_status: opt_string(row, "last_run_status"),
        last_error: opt_string(row, "last_error"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    })
}

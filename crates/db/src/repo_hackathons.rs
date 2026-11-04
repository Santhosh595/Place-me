//! Hackathon storage.
//!
//! Rows are ordered by when the event happened, newest first, with undated
//! entries after dated ones. That is the order a resume reads in: a reader
//! looking for their latest work should not have to sort a list themselves.
//!
//! The repository never invents a field. Blank optional input is stored as
//! NULL; an empty string in this table would be a fact with no value.

use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use career_os_core::hackathons::{
    clean, Hackathon, HackathonInput, HackathonMode, HackathonStatus,
};

use crate::error::{DbError, Result};
use crate::row::{opt_string, string, wire_instant};

const COLUMNS: &str = "id, name, status, mode, location, start_date, end_date, role, \
     project_name, repo_url, demo_url, tech_stack, team, outcome, summary, highlights, \
     resume_entry_id, created_at, updated_at";

fn map(row: &sqlx::sqlite::SqliteRow) -> Hackathon {
    Hackathon {
        id: string(row, "id"),
        name: string(row, "name"),
        status: string(row, "status"),
        mode: string(row, "mode"),
        location: opt_string(row, "location"),
        start_date: opt_string(row, "start_date"),
        end_date: opt_string(row, "end_date"),
        role: opt_string(row, "role"),
        project_name: opt_string(row, "project_name"),
        repo_url: opt_string(row, "repo_url"),
        demo_url: opt_string(row, "demo_url"),
        tech_stack: opt_string(row, "tech_stack"),
        team: opt_string(row, "team"),
        outcome: opt_string(row, "outcome"),
        summary: opt_string(row, "summary"),
        highlights: opt_string(row, "highlights"),
        resume_entry_id: opt_string(row, "resume_entry_id"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    }
}

#[derive(Debug, Clone)]
pub struct SqliteHackathonRepo {
    pool: SqlitePool,
}

impl SqliteHackathonRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> Result<Vec<Hackathon>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM hackathons
             ORDER BY (start_date IS NULL) ASC, start_date DESC, created_at DESC"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(map).collect())
    }

    pub async fn get(&self, id: &str) -> Result<Option<Hackathon>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM hackathons WHERE id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.as_ref().map(map))
    }

    pub async fn create(&self, now: DateTime<Utc>, input: &HackathonInput) -> Result<Hackathon> {
        let id = uuid::Uuid::new_v4().to_string();
        let stamp = wire_instant(now);
        let status = HackathonStatus::parse(&input.status).unwrap_or(HackathonStatus::Planned);
        let mode = HackathonMode::parse(&input.mode).unwrap_or(HackathonMode::Virtual);
        sqlx::query(
            "INSERT INTO hackathons
               (id, name, status, mode, location, start_date, end_date, role,
                project_name, repo_url, demo_url, tech_stack, team, outcome, summary,
                highlights, resume_entry_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?)",
        )
        .bind(&id)
        .bind(input.name.trim())
        .bind(status.as_str())
        .bind(mode.as_str())
        .bind(clean(input.location.clone()))
        .bind(clean(input.start_date.clone()))
        .bind(clean(input.end_date.clone()))
        .bind(clean(input.role.clone()))
        .bind(clean(input.project_name.clone()))
        .bind(clean(input.repo_url.clone()))
        .bind(clean(input.demo_url.clone()))
        .bind(clean(input.tech_stack.clone()))
        .bind(clean(input.team.clone()))
        .bind(clean(input.outcome.clone()))
        .bind(clean(input.summary.clone()))
        .bind(clean(input.highlights.clone()))
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get(&id).await?.ok_or_else(|| {
            DbError::from(career_os_core::error::Error::Internal(
                "the hackathon could not be read back after it was written".into(),
            ))
        })
    }

    /// Replace every reader-editable field. The id, created_at and the resume
    /// link are server-owned and deliberately untouched.
    pub async fn update(
        &self,
        now: DateTime<Utc>,
        id: &str,
        input: &HackathonInput,
    ) -> Result<Option<Hackathon>> {
        if self.get(id).await?.is_none() {
            return Ok(None);
        }
        let status = HackathonStatus::parse(&input.status).unwrap_or(HackathonStatus::Planned);
        let mode = HackathonMode::parse(&input.mode).unwrap_or(HackathonMode::Virtual);
        sqlx::query(
            "UPDATE hackathons SET
               name = ?, status = ?, mode = ?, location = ?, start_date = ?, end_date = ?,
               role = ?, project_name = ?, repo_url = ?, demo_url = ?, tech_stack = ?,
               team = ?, outcome = ?, summary = ?, highlights = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(input.name.trim())
        .bind(status.as_str())
        .bind(mode.as_str())
        .bind(clean(input.location.clone()))
        .bind(clean(input.start_date.clone()))
        .bind(clean(input.end_date.clone()))
        .bind(clean(input.role.clone()))
        .bind(clean(input.project_name.clone()))
        .bind(clean(input.repo_url.clone()))
        .bind(clean(input.demo_url.clone()))
        .bind(clean(input.tech_stack.clone()))
        .bind(clean(input.team.clone()))
        .bind(clean(input.outcome.clone()))
        .bind(clean(input.summary.clone()))
        .bind(clean(input.highlights.clone()))
        .bind(wire_instant(now))
        .bind(id)
        .execute(&self.pool)
        .await?;
        self.get(id).await
    }

    pub async fn set_resume_entry(
        &self,
        now: DateTime<Utc>,
        id: &str,
        entry_id: &str,
    ) -> Result<()> {
        sqlx::query("UPDATE hackathons SET resume_entry_id = ?, updated_at = ? WHERE id = ?")
            .bind(entry_id)
            .bind(wire_instant(now))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Delete the record. A resume entry the reader explicitly added is a
    /// snapshot and is left alone: deleting the source should not silently edit
    /// the document they may have tuned by hand.
    pub async fn delete(&self, id: &str) -> Result<bool> {
        let out = sqlx::query("DELETE FROM hackathons WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(out.rows_affected() > 0)
    }
}

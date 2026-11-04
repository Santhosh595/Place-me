//! Milestone storage.
//!
//! Two rules the SQL has to enforce rather than the caller, because a caller
//! that forgets becomes a duplicate row nobody notices:
//!
//! - **Positions stay dense.** A delete renumbers what follows, so "position 3"
//!   always means the third thing the reader sees. The alternative is gaps that
//!   grow every time a milestone is removed, and an ordering key that has
//!   nothing to do with the visual order.
//! - **Copying a template appends.** `copy_template` puts the new milestones
//!   after everything already there rather than replacing the roadmap, because
//!   the brief says the reader copies a template and edits it -- not that
//!   copying one discards what they have.

use chrono::{DateTime, Utc};
use sqlx::Row;
use sqlx::SqlitePool;

use career_os_core::ids::{MilestoneId, SkillId};
use career_os_core::roadmap::{
    completed_fraction, template, Milestone, MilestoneStatus, MilestoneTag, RoadmapTemplate,
};

use crate::error::{DbError, Result};
use crate::row::{opt_string, string, wire_instant};

const COLUMNS: &str = "id, position, title, description, tag, week_start, week_end, status, \
     definition_of_done, evidence_url, skill_id, completed_at, created_at, updated_at";

fn map(row: &sqlx::sqlite::SqliteRow) -> Result<Milestone> {
    let raw_tag = string(row, "tag");
    let raw_status = string(row, "status");
    // A tag or status this build does not know is a row written by a newer
    // one. It is not an error the reader can act on, and dropping the roadmap
    // because one row is unfamiliar would be a worse answer than showing it as
    // a Foundation/Todo it is not. So: fall back to the first option and keep
    // the row visible.
    Ok(Milestone {
        // An id this build cannot read is a row written by a newer one. Same
        // reasoning as an unknown tag: keep the row visible rather than drop the
        // whole roadmap. A fresh id means it cannot be patched, which is the
        // honest outcome for a row this version cannot address.
        id: MilestoneId::parse(&string(row, "id")).unwrap_or_else(|_| MilestoneId::new()),
        position: row.try_get("position")?,
        title: string(row, "title"),
        description: string(row, "description"),
        tag: MilestoneTag::parse(&raw_tag).unwrap_or(MilestoneTag::Foundation),
        week_start: row.try_get("week_start")?,
        week_end: row.try_get("week_end")?,
        status: MilestoneStatus::parse(&raw_status).unwrap_or(MilestoneStatus::Todo),
        definition_of_done: string(row, "definition_of_done"),
        evidence_url: opt_string(row, "evidence_url"),
        skill_id: opt_string(row, "skill_id").and_then(|s| SkillId::parse(&s).ok()),
        completed_at: opt_string(row, "completed_at"),
        created_at: string(row, "created_at"),
        updated_at: string(row, "updated_at"),
    })
}

#[derive(Debug, Clone)]
pub struct SqliteMilestoneRepo {
    pool: SqlitePool,
}

/// Fields a patch may change.
///
/// `None` means "leave it alone", which is why this is not a `#[serde(default)]`
/// struct: an absent field and a field explicitly set to null have to mean
/// different things here, because clearing a week is a real edit.
#[derive(Debug, Default)]
pub struct MilestonePatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub tag: Option<MilestoneTag>,
    pub week_start: Option<Option<i64>>,
    pub week_end: Option<Option<i64>>,
    pub status: Option<MilestoneStatus>,
    pub definition_of_done: Option<String>,
    pub evidence_url: Option<Option<String>>,
    pub skill_id: Option<Option<SkillId>>,
}

/// What the caller may set on create. Everything else is the server's.
#[derive(Debug, Clone)]
pub struct MilestoneInput {
    pub title: String,
    pub description: String,
    pub tag: MilestoneTag,
    pub week_start: Option<i64>,
    pub week_end: Option<i64>,
    pub definition_of_done: String,
    pub evidence_url: Option<String>,
    pub skill_id: Option<SkillId>,
}

impl SqliteMilestoneRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Every milestone, in display order.
    pub async fn list(&self) -> Result<Vec<Milestone>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM milestones ORDER BY position ASC, id ASC"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map).collect()
    }

    pub async fn get(&self, id: MilestoneId) -> Result<Option<Milestone>> {
        let row = sqlx::query(&format!("SELECT {COLUMNS} FROM milestones WHERE id = ?"))
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?;
        row.as_ref().map(map).transpose()
    }

    /// Append a milestone.
    pub async fn create(&self, now: DateTime<Utc>, input: MilestoneInput) -> Result<Milestone> {
        let id = MilestoneId::new();
        let position: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) + 1 FROM milestones")
                .fetch_one(&self.pool)
                .await?;
        let stamp = wire_instant(now);
        sqlx::query(
            "INSERT INTO milestones
               (id, position, title, description, tag, week_start, week_end, status,
                definition_of_done, evidence_url, skill_id, completed_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, 'todo', ?, ?, ?, NULL, ?, ?)",
        )
        .bind(id.to_string())
        .bind(position)
        .bind(&input.title)
        .bind(&input.description)
        .bind(input.tag.as_str())
        .bind(input.week_start)
        .bind(input.week_end)
        .bind(&input.definition_of_done)
        .bind(&input.evidence_url)
        .bind(input.skill_id.map(|s| s.to_string()))
        .bind(&stamp)
        .bind(&stamp)
        .execute(&self.pool)
        .await?;
        self.get(id).await?.ok_or_else(|| {
            DbError::from(career_os_core::error::Error::Validation {
                entity: "milestone",
                field: "id",
                reason: "the milestone could not be read back after it was written".to_string(),
            })
        })
    }

    /// Apply a patch.
    ///
    /// `completed_at` is stamped on the transition INTO done and cleared when
    /// it leaves, so it stays a fact about when rather than a flag that can
    /// disagree with `status`. A milestone marked done with no date is a
    /// milestone you cannot place on a timeline.
    pub async fn patch(
        &self,
        now: DateTime<Utc>,
        id: MilestoneId,
        p: &MilestonePatch,
    ) -> Result<Option<Milestone>> {
        let Some(current) = self.get(id).await? else {
            return Ok(None);
        };
        let next_status = p.status.unwrap_or(current.status);
        let completed_at = match (current.status, next_status) {
            (MilestoneStatus::Done, MilestoneStatus::Done) => current.completed_at.clone(),
            (_, MilestoneStatus::Done) => Some(wire_instant(now)),
            _ => None,
        };

        sqlx::query(
            "UPDATE milestones SET
               title = ?, description = ?, tag = ?, week_start = ?, week_end = ?,
               status = ?, definition_of_done = ?, evidence_url = ?, skill_id = ?,
               completed_at = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(p.title.as_ref().unwrap_or(&current.title))
        .bind(p.description.as_ref().unwrap_or(&current.description))
        .bind(p.tag.unwrap_or(current.tag).as_str())
        .bind(p.week_start.unwrap_or(current.week_start))
        .bind(p.week_end.unwrap_or(current.week_end))
        .bind(next_status.as_str())
        .bind(
            p.definition_of_done
                .as_ref()
                .unwrap_or(&current.definition_of_done),
        )
        .bind(
            p.evidence_url
                .clone()
                .unwrap_or(current.evidence_url.clone()),
        )
        .bind(
            p.skill_id
                .unwrap_or(current.skill_id)
                .map(|s| s.to_string()),
        )
        .bind(completed_at)
        .bind(wire_instant(now))
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        self.get(id).await
    }

    /// Delete a milestone and close the gap it leaves.
    pub async fn delete(&self, id: MilestoneId) -> Result<bool> {
        let out = sqlx::query("DELETE FROM milestones WHERE id = ?")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        if out.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE milestones SET position = position - 1 WHERE position > (
               SELECT COALESCE(MAX(position), -1) FROM (
                 SELECT position FROM milestones WHERE id = ?
               )
             )",
        )
        .bind(id.to_string())
        .execute(&self.pool)
        .await?;
        // The renumbering above cannot see the deleted row, so it is done
        // properly here: collapse every gap, lowest first.
        self.compact_positions().await?;
        Ok(true)
    }

    /// Rewrite positions to 0..n with no gaps, preserving order.
    async fn compact_positions(&self) -> Result<()> {
        let rows = sqlx::query("SELECT id FROM milestones ORDER BY position ASC, id ASC")
            .fetch_all(&self.pool)
            .await?;
        for (i, row) in rows.iter().enumerate() {
            sqlx::query("UPDATE milestones SET position = ? WHERE id = ?")
                .bind(i as i64)
                .bind(string(row, "id"))
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    /// Copy a starter template onto the end of the roadmap.
    ///
    /// Nothing else in the codebase creates a milestone from a template. This
    /// is the only path, and it exists only because the reader asked for it.
    pub async fn copy_template(
        &self,
        now: DateTime<Utc>,
        id: &str,
    ) -> Result<Option<(Vec<Milestone>, &'static RoadmapTemplate)>> {
        let Some(t) = template(id) else {
            return Ok(None);
        };
        let created = self.copy_milestones(now, t).await?;
        Ok(Some((created, t)))
    }

    async fn copy_milestones(
        &self,
        now: DateTime<Utc>,
        t: &'static RoadmapTemplate,
    ) -> Result<Vec<Milestone>> {
        let mut out = Vec::with_capacity(t.milestones.len());
        for m in t.milestones {
            out.push(
                self.create(
                    now,
                    MilestoneInput {
                        title: m.title.to_string(),
                        description: m.description.to_string(),
                        tag: m.tag,
                        week_start: m.week_start,
                        week_end: m.week_end,
                        definition_of_done: m.definition_of_done.to_string(),
                        evidence_url: None,
                        skill_id: None,
                    },
                )
                .await?,
            );
        }
        Ok(out)
    }

    /// Finished milestones and the total, for the page's own fraction.
    pub async fn progress(&self) -> Result<(i64, i64)> {
        Ok(completed_fraction(&self.list().await?))
    }

    /// Milestones linked to a skill. The link the brief asks for: finishing a
    /// skill can move a milestone, and this is how the caller finds which.
    pub async fn by_skill(&self, skill: SkillId) -> Result<Vec<Milestone>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM milestones WHERE skill_id = ? ORDER BY position ASC"
        ))
        .bind(skill.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map).collect()
    }
}

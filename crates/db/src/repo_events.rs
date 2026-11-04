//! The event log behind learning rules 2 and 3.
//!
//! Two properties, both from the Python prototype and both tested:
//!
//! - **No double counting.** `record_once` refuses to append a
//!   `(kind, ref_id)` pair that already exists, so marking a skill done,
//!   un-marking it and marking it done again leaves exactly one
//!   `skill_done` event. `clear` removes it so a later completion can be
//!   recorded, and appends the undo so the change of mind is still visible.
//! - **Events outlive their rows.** Deleting a skill or application deletes
//!   nothing here. Progress is a history of what happened, not a mirror of
//!   current rows, and the Progress page labels an event whose row is gone.
//!
//! This table is deliberately NOT the `activity` table: `activity` is
//! connector-authored data that the Progress streak reads, and mixing the two
//! would let one completion count twice on the same chart.

use chrono::NaiveDate;
use sqlx::SqlitePool;

use career_os_core::enums::ActivitySource;

use crate::row::now_wire;
use crate::row::wire_date;
use crate::row::{opt_string, string};

/// One row of the log.
#[derive(Debug, Clone)]
pub struct Event {
    pub id: String,
    pub kind: String,
    pub ref_id: Option<String>,
    pub summary: String,
    pub happened_at: String,
}

#[derive(Debug, Clone)]
pub struct SqliteEventRepo {
    pool: SqlitePool,
}

impl SqliteEventRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Append an event, unless one with the same `(kind, ref_id)` exists.
    ///
    /// Returns true when the event was written. This is the whole
    /// no-double-counting rule in one place, so the three callers cannot each
    /// invent their own version of it.
    pub async fn record_once(
        &self,
        kind: &str,
        ref_id: &str,
        summary: &str,
    ) -> Result<bool, crate::error::DbError> {
        let existing = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM events WHERE kind = ? AND ref_id = ?",
        )
        .bind(kind)
        .bind(ref_id)
        .fetch_one(&self.pool)
        .await?;
        if existing > 0 {
            return Ok(false);
        }
        self.record(kind, Some(ref_id), summary).await?;
        Ok(true)
    }

    /// Record one completion event and increment the day's manual activity in
    /// the same transaction.
    ///
    /// The event is the source of truth for "this task was done"; the activity
    /// row is what the streak and heatmap read. They must move together: an
    /// event without a unit makes a checked task that does not darken the
    /// calendar, and a unit without an event makes the calendar claim work that
    /// cannot be inspected. Returning `false` for an already-recorded task also
    /// prevents a double click from counting twice.
    pub async fn record_once_and_increment_activity(
        &self,
        kind: &str,
        ref_id: &str,
        summary: &str,
        date: NaiveDate,
    ) -> Result<bool, crate::error::DbError> {
        let mut tx = self.pool.begin().await?;
        let existing = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM events WHERE kind = ? AND ref_id = ?",
        )
        .bind(kind)
        .bind(ref_id)
        .fetch_one(&mut *tx)
        .await?;
        if existing > 0 {
            tx.rollback().await?;
            return Ok(false);
        }

        sqlx::query(
            "INSERT INTO events (id, kind, ref_id, summary, happened_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(career_os_core::ids::EventId::new().0.to_string())
        .bind(kind)
        .bind(ref_id)
        .bind(summary)
        .bind(now_wire())
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO activity (id, source, date, count, details, is_seed, is_test)
             VALUES (?, ?, ?, 1, NULL, 0, 0)
             ON CONFLICT (source, date) DO UPDATE SET
                 count = activity.count + 1,
                 is_seed = 0,
                 is_test = 0",
        )
        .bind(career_os_core::ids::ActivityId::new().0.to_string())
        .bind(ActivitySource::Manual.as_str())
        .bind(wire_date(date))
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(true)
    }

    /// Append an event unconditionally.
    pub async fn record(
        &self,
        kind: &str,
        ref_id: Option<&str>,
        summary: &str,
    ) -> Result<(), crate::error::DbError> {
        sqlx::query(
            "INSERT INTO events (id, kind, ref_id, summary, happened_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(career_os_core::ids::EventId::new().0.to_string())
        .bind(kind)
        .bind(ref_id)
        .bind(summary)
        .bind(now_wire())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove the `(kind, ref_id)` event and append the matching undo, so the
    /// row can be marked done again later. Returns true when one existed.
    pub async fn clear(
        &self,
        kind: &str,
        ref_id: &str,
        undo_kind: &str,
        undo_summary: &str,
    ) -> Result<bool, crate::error::DbError> {
        let res = sqlx::query("DELETE FROM events WHERE kind = ? AND ref_id = ?")
            .bind(kind)
            .bind(ref_id)
            .execute(&self.pool)
            .await?;
        if res.rows_affected() == 0 {
            return Ok(false);
        }
        self.record(undo_kind, Some(ref_id), undo_summary).await?;
        Ok(true)
    }

    /// Events attached to one record, newest first.
    ///
    /// Used by the application timeline. The `ref_id` index is not required for
    /// correctness here because the event table is small, but the filter is what
    /// keeps a deleted application's history from leaking into another screen.
    pub async fn list_for(
        &self,
        ref_id: &str,
        limit: u32,
    ) -> Result<Vec<Event>, crate::error::DbError> {
        let rows = sqlx::query(
            "SELECT id, kind, ref_id, summary, happened_at FROM events
              WHERE ref_id = ?
              ORDER BY happened_at DESC, rowid DESC
              LIMIT ?",
        )
        .bind(ref_id)
        .bind(i64::from(limit.clamp(1, 500)))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|row| Event {
                id: string(row, "id"),
                kind: string(row, "kind"),
                ref_id: opt_string(row, "ref_id"),
                summary: string(row, "summary"),
                happened_at: string(row, "happened_at"),
            })
            .collect())
    }

    /// Every event, newest first.
    pub async fn list(&self) -> Result<Vec<Event>, crate::error::DbError> {
        let rows = sqlx::query(
            "SELECT id, kind, ref_id, summary, happened_at FROM events
             ORDER BY happened_at DESC, id DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|row| Event {
                id: string(row, "id"),
                kind: string(row, "kind"),
                ref_id: opt_string(row, "ref_id"),
                summary: string(row, "summary"),
                happened_at: string(row, "happened_at"),
            })
            .collect())
    }
}

/// Event kinds. In one place so the API and any future reader agree.
pub const SKILL_DONE: &str = "skill_done";
pub const SKILL_UNDONE: &str = "skill_undone";
pub const APPLICATION_STATUS: &str = "application_status";
pub const APPLICATION_NOTE: &str = "application_note";

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        crate::pool::open_in_memory().await.expect("in-memory db")
    }

    #[tokio::test]
    async fn record_once_refuses_a_second_completion() {
        let repo = SqliteEventRepo::new(pool().await);
        assert!(repo.record_once(SKILL_DONE, "s1", "done").await.unwrap());
        // The toggle that used to inflate the count.
        assert!(!repo
            .record_once(SKILL_DONE, "s1", "done again")
            .await
            .unwrap());
        let n = repo
            .list()
            .await
            .unwrap()
            .iter()
            .filter(|e| e.kind == SKILL_DONE && e.ref_id.as_deref() == Some("s1"))
            .count();
        assert_eq!(n, 1, "one stable event history");
    }

    #[tokio::test]
    async fn completion_event_and_activity_are_one_transaction() {
        let pool = pool().await;
        let repo = SqliteEventRepo::new(pool.clone());
        let day = NaiveDate::from_ymd_opt(2026, 10, 5).expect("date");

        assert!(repo
            .record_once_and_increment_activity("mission_review_new", "r1", "done", day)
            .await
            .unwrap());
        assert!(!repo
            .record_once_and_increment_activity("mission_review_new", "r1", "done", day)
            .await
            .unwrap());
        assert!(repo
            .record_once_and_increment_activity("mission_review_new", "r2", "done", day)
            .await
            .unwrap());

        let events = repo.list().await.unwrap();
        assert_eq!(events.len(), 2, "one event per distinct task");
        let total: i64 = sqlx::query_scalar(
            "SELECT count FROM activity WHERE source = 'manual' AND date = '2026-10-05'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(total, 2, "each completed task is one unit");
    }

    #[tokio::test]
    async fn list_for_returns_one_record_newest_first() {
        let repo = SqliteEventRepo::new(pool().await);
        repo.record(APPLICATION_STATUS, Some("a1"), "wishlist -> applied")
            .await
            .unwrap();
        repo.record(APPLICATION_NOTE, Some("a1"), "Recruiter call")
            .await
            .unwrap();
        repo.record(APPLICATION_STATUS, Some("a2"), "other application")
            .await
            .unwrap();

        let events = repo.list_for("a1", 10).await.unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].summary, "Recruiter call", "newest first");
        assert_eq!(events[1].summary, "wishlist -> applied");
        assert!(events.iter().all(|e| e.ref_id.as_deref() == Some("a1")));
    }

    #[tokio::test]
    async fn clear_removes_it_and_appends_the_undo() {
        let repo = SqliteEventRepo::new(pool().await);
        repo.record_once(SKILL_DONE, "s2", "done").await.unwrap();
        assert!(repo
            .clear(SKILL_DONE, "s2", SKILL_UNDONE, "un-marked")
            .await
            .unwrap());
        // A later completion can be recorded again.
        assert!(repo.record_once(SKILL_DONE, "s2", "done").await.unwrap());
        // Clearing something that has no event is a no-op, not an undo.
        assert!(!repo
            .clear(SKILL_DONE, "nope", SKILL_UNDONE, "x")
            .await
            .unwrap());
    }
}

//! Extracted verbatim from `repo_opportunity.rs` (same impl block, split
//! only for navigability; behaviour unchanged).

use chrono::{DateTime, Utc};

use place_me_core::models::Opportunity;

use crate::error::Result;
use crate::row::*;

use super::shared::{map_opportunity, COLUMNS, REAL_ONLY};
use super::SqliteOpportunityRepo;

impl SqliteOpportunityRepo {
    /// Moves active-but-undated items into the needs-date queue (F-38).
    pub async fn queue_undated(&self) -> Result<u64> {
        // Both directions, and that is the point.
        //
        // Forward: an `active` row with no date at all is one a collector could
        // not place on a calendar, so it parks in the review queue.
        //
        // Backward: a `needs_date` row that now HAS a date is resolved. Without
        // this half the review queue is a one-way trap — a human supplies the
        // deadline, the row keeps its `needs_date` status, and it stays hidden
        // from the live feed forever while looking resolved in the queue. The
        // queue has to be drainable or it is just a second list of things the
        // app cannot help with.
        //
        // `last_seen_at` is left alone on the way out: it records when the
        // collector last saw the row, and a human editing it is not a sighting.
        let res = sqlx::query(
            "UPDATE opportunities
                SET status = 'needs_date', last_seen_at = ?
              WHERE status = 'active'
                AND deadline_at IS NULL
                AND ends_at IS NULL",
        )
        .bind(now_wire())
        .execute(&self.pool)
        .await?;

        let resolved = sqlx::query(
            "UPDATE opportunities
                SET status = 'active'
              WHERE status = 'needs_date'
                AND (deadline_at IS NOT NULL OR ends_at IS NOT NULL)",
        )
        .execute(&self.pool)
        .await?;

        Ok(res.rows_affected() + resolved.rows_affected())
    }

    /// Live feed: not archived, dated, and not expired.
    pub async fn live(&self, now: DateTime<Utc>, limit: u32) -> Result<Vec<Opportunity>> {
        self.archive_expired_at(now).await?;
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE status NOT IN ('archived', 'dismissed', 'needs_date')
                AND {REAL_ONLY}
                AND COALESCE(deadline_at, ends_at) IS NOT NULL
                AND COALESCE(deadline_at, ends_at) >= ?
              ORDER BY COALESCE(deadline_at, ends_at) ASC, id ASC
              LIMIT ?"
        ))
        .bind(wire_instant(now))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_opportunity).collect()
    }

    /// Items a collector could not date (F-38).
    pub async fn needs_date(&self, limit: u32) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE status = 'needs_date'
                AND {REAL_ONLY}
              ORDER BY last_seen_at DESC
              LIMIT ?"
        ))
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_opportunity).collect()
    }
}

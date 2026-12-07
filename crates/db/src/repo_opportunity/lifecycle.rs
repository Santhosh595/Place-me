//! Extracted verbatim from `repo_opportunity.rs` (same impl block, split
//! only for navigability; behaviour unchanged).

use chrono::{DateTime, Utc};

use place_me_core::ids::*;

use crate::error::Result;
use crate::row::*;

use super::SqliteOpportunityRepo;

impl SqliteOpportunityRepo {
    /// Marks every live item whose deadline has passed as archived (F-37).
    ///
    /// Run before reads rather than on a timer: an item expiring at 00:01 must not
    /// still appear in a feed at 00:02, and a background job would leave a window
    /// where it does.
    pub async fn archive_expired_at(&self, now: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query(
            "UPDATE opportunities
                SET status = 'archived', last_seen_at = ?
              WHERE status IN ('active', 'saved')
                AND deadline_at IS NOT NULL
                AND deadline_at < ?",
        )
        .bind(wire_instant(now))
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    /// Archives this source's rows that have not been sighted for a while.
    ///
    /// A row's `last_seen_at` is rewritten on every sync that returns it, so a
    /// row still carrying an old timestamp is by definition one the source did
    /// not return this time. That makes absence a question about time rather
    /// than about set membership, and there is no list of seen ids to keep
    /// correct on both sides of a schema change.
    ///
    /// This is the only thing standing between the feed and a listing that
    /// closed a month ago still ranking top, because `archive_expired_at` only
    /// catches rows that carry a deadline. A closing date the source never
    /// published is invisible to it.
    ///
    /// The grace period is the safety property, and it is why this is measured
    /// in days rather than applied to the difference between two syncs: a
    /// source that returns nothing -- an upstream outage, a truncated feed, a
    /// parser that quietly stopped matching -- costs the caller its listing for
    /// `older_than_days`, not for one run. With ninety days of slack, a bug
    /// that emptied a feed would be a month's bug, which is survivable and
    /// visible. Archiving on absence alone would not be.
    ///
    /// Scoped to one source and to rows a person is not actively working:
    /// `saved` is left alone, because saving a listing is a statement that it
    /// should outlive the feed that found it.
    pub async fn archive_absent_at(
        &self,
        source_id: &SourceId,
        older_than_days: i64,
        now: DateTime<Utc>,
    ) -> Result<u64> {
        let cutoff = now - chrono::Duration::days(older_than_days.max(0));
        let res = sqlx::query(
            "UPDATE opportunities
                SET status = 'archived'
              WHERE source_id = ?
                AND status = 'active'
                AND last_seen_at IS NOT NULL
                AND last_seen_at < ?",
        )
        .bind(source_id.0.to_string())
        .bind(wire_instant(cutoff))
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    /// Archives every live row belonging to a source that is switched OFF.
    ///
    /// Turning a source off means "stop showing me this", and until this existed
    /// it only meant "stop collecting it". The rows it had already contributed
    /// stayed in the feed indefinitely: measured, **6 of 198 rows came from
    /// Ashby boards, which had been disabled the whole time** -- and nothing had
    /// pruned them, so the feed was carrying listings from a source the reader
    /// had explicitly switched off.
    ///
    /// A JOIN against `sources` rather than a parameter, so it covers every
    /// disable path rather than the one that happens to be easy to hook. There
    /// are at least two: a person patching `enabled`, and the auto-disable that
    /// fires when `consecutive_failures` reaches the threshold. A sweep at read
    /// time catches both, catches rows that were already there, and is
    /// idempotent -- running it twice changes nothing, which is the property that
    /// makes it safe to run on every page load.
    ///
    /// Rows are ARCHIVED, not deleted: `status` moves to `archived`, which the
    /// feed already excludes and history still shows. That is the difference the
    /// brief asked for and it is the reason no migration was needed -- the
    /// column and its enum value were already there.
    ///
    /// Covers `active` AND `needs_date`. The second was not obvious and was
    /// measured: after the first version shipped, Ashby was down to ONE row
    /// still in the feed, because that row was `needs_date` rather than
    /// `active` and so missed a sweep scoped to `active`. A `needs_date` row is
    /// one whose source published no closing date and a person has not supplied
    /// one -- and with the source switched off, no date is ever going to arrive,
    /// so it would sit in the review queue indefinitely. Both statuses are
    /// system states; neither is a reader's decision.
    ///
    /// `saved` is excluded on purpose, for the same reason
    /// `archive_absent_at` leaves it alone: saving a listing is a statement that
    /// it should outlive the feed that found it. `dismissed` and `applied` are
    /// the reader's own decisions and are never ours to revisit.
    pub async fn archive_for_disabled_sources(&self, now: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query(
            "UPDATE opportunities
                SET status = 'archived', last_seen_at = ?
              WHERE status IN ('active', 'needs_date')
                AND source_id IN (SELECT id FROM sources WHERE enabled = 0)",
        )
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }
}

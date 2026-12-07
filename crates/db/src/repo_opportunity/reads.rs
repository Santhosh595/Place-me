//! Extracted verbatim from `repo_opportunity.rs` (same impl block, split
//! only for navigability; behaviour unchanged).

use chrono::{DateTime, NaiveDate, Utc};

use place_me_core::enums::*;
use place_me_core::models::{Opportunity, OpportunityFilter, Page};

use crate::error::{DbError, Result};
use crate::row::*;

use super::shared::{map_opportunity, qualify_columns, COLUMNS, REAL_ONLY};
use super::types::fts_query;
use super::SqliteOpportunityRepo;

impl SqliteOpportunityRepo {
    /// Counts by status, for `/metrics` and the dashboard (F-69).
    pub async fn counts(&self) -> Result<Vec<(OpportunityStatus, i64)>> {
        let rows = sqlx::query(&format!(
            "SELECT status, COUNT(*) AS n FROM opportunities WHERE {REAL_ONLY} GROUP BY status"
        ))
        .fetch_all(&self.pool)
        .await?;

        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let raw = string(&row, "status");
            if let Some(s) = OpportunityStatus::parse(&raw) {
                out.push((s, int(&row, "n")));
            }
        }
        Ok(out)
    }

    /// Delete ended opportunities that nobody is working on.
    ///
    /// `archive_expired_at` moves an expired row to `archived`, which is the
    /// right thing for the feed -- the item stops being live -- but it leaves the
    /// ROW. Nothing ever called `prune_archived_before` outside a test, so an
    /// archive was permanent and the table grew without bound. Measured on the
    /// demo database: every expired listing accumulated for as long as the
    /// install existed.
    ///
    /// The rule the brief asks for: **an ended opportunity is deleted unless the
    /// reader is actually working on it.** "Working on it" means either
    ///
    /// - an application row references it (applied, interviewing, withdrawn), or
    /// - the reader saved it themselves.
    ///
    /// Tracked rows are still ARCHIVED rather than deleted, because the resume
    /// reads them: a CV that lists "applied to X" must still be able to say what
    /// X was. Deleting the row would silently hollow out every resume the
    /// reader has built from it.
    ///
    /// Returns `(deleted, kept)` so the caller can report both, rather than a
    /// single number that hides "12 deleted, 3 kept".
    pub async fn purge_expired_untracked(&self, now: DateTime<Utc>) -> Result<(u64, u64)> {
        // Kept: anything an application points at, and anything the reader
        // saved. `needs_date` is excluded because an undated row has no
        // deadline to have expired -- it is waiting for a date, not past one.
        let kept: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM opportunities
              WHERE deadline_at IS NOT NULL AND deadline_at < ?
                AND (
                  status = 'saved'
                  OR id IN (
                    SELECT opportunity_id FROM applications
                     WHERE opportunity_id IS NOT NULL
                  )
                )",
        )
        .bind(wire_instant(now))
        .fetch_one(&self.pool)
        .await?;

        let deleted = sqlx::query(
            "DELETE FROM opportunities
              WHERE deadline_at IS NOT NULL
                AND deadline_at < ?
                AND status != 'saved'
                AND id NOT IN (
                  SELECT opportunity_id FROM applications
                   WHERE opportunity_id IS NOT NULL
                )",
        )
        .bind(wire_instant(now))
        .execute(&self.pool)
        .await?;

        Ok((deleted.rows_affected(), kept as u64))
    }

    /// How many rows the table holds, for the retention report.
    pub async fn count_all(&self) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM opportunities")
            .fetch_one(&self.pool)
            .await?)
    }

    /// Items whose `last_seen_at` is older than `cutoff`, for retention (PRD §14).
    pub async fn prune_archived_before(&self, cutoff: DateTime<Utc>) -> Result<u64> {
        let res = sqlx::query(
            "DELETE FROM opportunities
              WHERE status = 'archived' AND last_seen_at < ?",
        )
        .bind(wire_instant(cutoff))
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    /// Full-text search across opportunities (F-66).
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<Opportunity>> {
        // FTS5 query syntax: a bare user string can contain `*`, `"`, `NEAR`,
        // `OR` and other operators, all of which are syntax errors or, worse,
        // valid queries that match nothing. Wrapping each term in double quotes
        // makes it a literal, and appending `*` to the last one gives prefix
        // search without exposing the grammar.
        let match_expr = fts_query(query);
        // Every base-table column is qualified: FTS5 exposes `title`,
        // `organizer`, `location` and `skills` as its own columns too, so an
        // unqualified name is ambiguous.
        let qualified = qualify_columns();
        let rows = sqlx::query(&format!(
            "SELECT {qualified}, bm25(opportunities_fts) AS rank
               FROM opportunities_fts
               JOIN opportunities ON opportunities.rowid = opportunities_fts.rowid
              WHERE opportunities_fts MATCH ?
                AND opportunities.status NOT IN ('archived', 'dismissed')
                AND opportunities.{REAL_ONLY}
              ORDER BY rank
              LIMIT ?"
        ))
        .bind(&match_expr)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_opportunity).collect()
    }

    /// Marks links as dead/ok after a verification pass (F-42).
    /// Paginated feed, with filtering and an optional cursor (F-31, F-32).
    ///
    /// A thin wrapper over the trait method so route handlers do not need to import
    /// the trait to call it.
    pub async fn live_page(
        &self,
        filter: OpportunityFilter,
        limit: u32,
        cursor: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Page<Opportunity>> {
        // Expiry and the undated sweep run first so the page never contains a row
        // that should have been archived, and never quietly omits one that should
        // have been queued for review.
        self.archive_expired_at(now).await?;
        self.archive_for_disabled_sources(now).await?;
        self.queue_undated().await?;
        place_me_core::traits::OpportunityRepo::list(self, &filter, limit, cursor)
            .await
            .map_err(DbError::from)
    }

    /// New internships that carry no date at all, newest first.
    ///
    /// `live()` excludes these by construction: an undated row is parked in
    /// `needs_date`, and `needs_date` used to be the only way to see one. That
    /// made a whole family invisible to the Mission planner -- a role with no
    /// closing date never "closes", so it should be reviewable today rather
    /// than waiting for a deadline that will never arrive.
    ///
    /// The status filter is "not already applied or archived" -- and, in the
    /// same spirit, not dismissed. It deliberately INCLUDES `needs_date`: that
    /// is where the pipeline parks an undated row, and excluding it would make
    /// this method return nothing on the very data it exists for. Measured on
    /// this install: all 101 internships are `needs_date`.
    /// Ordering is by the source's publication date when it gave one, falling
    /// back to when this install first saw the row, so "newest" means what a
    /// reader expects rather than insertion order.
    ///
    /// No LIMIT: this feeds a COUNT and the count is the task's title. A cap
    /// here would make the mission say a smaller number than the page it links
    /// to, which is the disagreement the location module exists to prevent.
    pub async fn undated_internships(&self) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE status NOT IN ('archived', 'dismissed', 'applied')
                AND type = 'internship'
                AND deadline_at IS NULL
                AND ends_at IS NULL
                AND {REAL_ONLY}
              ORDER BY COALESCE(posted_at, first_seen_at) DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_opportunity).collect()
    }

    /// The `needs_date` queue, paginated.
    pub async fn needs_date_page(
        &self,
        limit: u32,
        cursor: Option<&str>,
        _now: DateTime<Utc>,
    ) -> Result<Page<Opportunity>> {
        self.queue_undated().await?;
        let filter = OpportunityFilter {
            status: Some(OpportunityStatus::NeedsDate),
            ..Default::default()
        };
        place_me_core::traits::OpportunityRepo::list(self, &filter, limit, cursor)
            .await
            .map_err(DbError::from)
    }

    /// Total stored rows.
    pub async fn total(&self) -> Result<i64> {
        let row = sqlx::query(&format!(
            "SELECT COUNT(*) AS n FROM opportunities WHERE {REAL_ONLY}"
        ))
        .fetch_one(&self.pool)
        .await?;
        Ok(int(&row, "n"))
    }

    /// Counts a scalar query result.
    async fn scalar(&self, sql: &str) -> Result<i64> {
        let row = sqlx::query(sql).fetch_one(&self.pool).await?;
        Ok(int(&row, "n"))
    }

    /// How many rows are awaiting a date (F-38).
    /// Rows currently parked for a human to date.
    ///
    /// `queue_undated` runs first, for the same reason `needs_date_page` calls
    /// it: the transition that moves a row *out* of the queue has to have
    /// happened before the count is taken. Without it the count endpoint
    /// disagrees with the list endpoint on the same data — and worse, it
    /// disagrees with itself, because calling the list endpoint first changes
    /// what the count endpoint then reports. A badge that only updates after
    /// you navigate to the page that owns it is a badge nobody trusts.
    pub async fn needs_date_count(&self) -> Result<i64> {
        self.queue_undated().await?;
        self.scalar(&format!(
            "SELECT COUNT(*) AS n FROM opportunities WHERE status = 'needs_date' AND {REAL_ONLY}"
        ))
        .await
    }

    /// The closing-soon predicate, as SQL.
    ///
    /// One definition shared by [`Self::closing_soon`] and
    /// [`Self::closing_soon_count`], because a count that disagrees with the list
    /// it is counting is worse than having no count: the badge says 4 and the
    /// list below it shows 3, and the user has no way to tell which is lying.
    ///
    /// Both bounds are needed. The original query had only the upper bound
    /// (`substr(deadline_at, 1, 10) <= cutoff`), which silently included every
    /// item that had **already expired** — their date is also <= the cutoff. A
    /// weekly report could therefore list last month's deadline as "closing soon".
    ///
    /// `lower` and `upper` are the window's edges as `YYYY-MM-DD`, compared
    /// against `substr(deadline_at, 1, 10)`. String comparison is correct here
    /// because both sides are zero-padded ISO dates.
    fn closing_soon_sql() -> (String, String) {
        (
            "deadline_at IS NOT NULL AND substr(deadline_at, 1, 10) >= ? AND substr(deadline_at, 1, 10) <= ?".to_string(),
            format!("status = 'active' AND {REAL_ONLY}"),
        )
    }

    /// Live items whose deadline falls within `days` (F-32, A2).
    pub async fn closing_soon(&self, today: NaiveDate, days: i64) -> Result<Vec<Opportunity>> {
        let days = days.max(0);
        let (bounds, head) = Self::closing_soon_sql();
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE {head}
                AND {bounds}
              ORDER BY deadline_at ASC"
        ))
        .bind(today.format("%Y-%m-%d").to_string())
        .bind(
            (today + chrono::Duration::days(days))
                .format("%Y-%m-%d")
                .to_string(),
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_opportunity).collect()
    }

    /// How many items are closing soon (A2).
    ///
    /// Same predicate as [`Self::closing_soon`], so the two cannot drift. Runs as
    /// a `COUNT(*)` rather than `closing_soon().len()` so a badge does not pull
    /// every matching row across the wire to count them.
    pub async fn closing_soon_count(&self, today: NaiveDate, days: i64) -> Result<i64> {
        let days = days.max(0);
        let (bounds, head) = Self::closing_soon_sql();
        let row = sqlx::query(&format!(
            "SELECT COUNT(*) AS n FROM opportunities WHERE {head} AND {bounds}"
        ))
        .bind(today.format("%Y-%m-%d").to_string())
        .bind(
            (today + chrono::Duration::days(days))
                .format("%Y-%m-%d")
                .to_string(),
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(int(&row, "n"))
    }

    /// Whether the FTS index agrees with the table (F-67).
    ///
    /// The index is maintained by triggers, so drift means a trigger was dropped or
    /// a bulk write bypassed them. Comparing counts is enough to detect it: the
    /// two can differ without any row differing, because FTS5 indexes an external
    /// content table.
    pub async fn search_index_consistent(&self) -> Result<bool> {
        let rows = self
            .scalar("SELECT COUNT(*) AS n FROM opportunities")
            .await?;
        let indexed = self
            .scalar("SELECT COUNT(*) AS n FROM opportunities_fts")
            .await?;
        Ok(rows == indexed)
    }

    /// FTS search, paginated by limit only.
    pub async fn search_page(&self, query: &str, limit: u32) -> Result<Vec<Opportunity>> {
        self.search(query, limit).await
    }

    /// Every opportunity, for the export (F-64).
    ///
    /// A plain ordered scan rather than a query method. The export wants all rows
    /// regardless of status -- including archived and rejected ones, since a backup
    /// that silently drops them is not a backup. Routing this through `search` or
    /// `live` would have quietly filtered them out.
    /// Every stored row **including** flagged ones, for the maintenance backup.
    ///
    /// The one deliberate exception to the flag filter, and the split is
    /// deliberate: a backup that silently drops rows is not a backup. This is
    /// used by `place-me backup` and by nothing the user sees.
    ///
    /// It is **not** what the JSON/CSV export and the calendar use -- those are
    /// views of the user's data that they hand to a recruiter or a calendar
    /// client, and shipping a `QA qa-1791136451429 A` row from an old test run in
    /// a job application would be worse than losing it. They call
    /// [`Self::all_real`] instead.
    pub async fn all(&self, limit: u32) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities ORDER BY first_seen_at, id LIMIT ?"
        ))
        .bind(limit.clamp(1, 1_000_000))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_opportunity).collect()
    }

    /// Every non-flagged row. Used by the user-facing exports and the calendar.
    ///
    /// Same ordering and same limit as [`Self::all`] so the two differ in exactly
    /// one way: whether flagged rows are present. That makes the difference
    /// assertable, which is what `tests/seed_leakage.rs` does.
    pub async fn all_real(&self, limit: u32) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE {REAL_ONLY}
              ORDER BY first_seen_at, id LIMIT ?"
        ))
        .bind(limit.clamp(1, 1_000_000))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_opportunity).collect()
    }

    /// Opportunities that have a date the calendar can place: a deadline, or a
    /// closing date when there is no deadline.
    ///
    /// Undated rows are excluded rather than returned with a null: every caller here
    /// is building a calendar, and an entry with no date is a malformed event rather
    /// than an incomplete one.
    pub async fn with_deadlines(&self, limit: u32) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE (deadline_at IS NOT NULL OR ends_at IS NOT NULL)
                AND {REAL_ONLY}
              ORDER BY COALESCE(deadline_at, ends_at)
              LIMIT ?"
        ))
        .bind(limit.clamp(1, 5000))
        .fetch_all(&self.pool)
        .await?;

        rows.iter().map(map_opportunity).collect()
    }
}

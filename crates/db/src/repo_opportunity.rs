//! Opportunity repository.
//!
//! This is the hot path in PRD §3 (`GET /opportunities`, p95 < 20 ms on 10k
//! rows), so two things are deliberate:
//!
//!  * **Keyset pagination, never `OFFSET`.** `LIMIT/OFFSET` makes the database
//!    walk and discard every skipped row, so page 500 costs 500x page 1 and the
//!    p99 blows up exactly when a user is scrolling. The cursor is the sort key
//!    itself, which also makes the index do the work.
//!  * **No `SELECT *` in a loop.** Every list query streams from a single
//!    statement; nothing loads a whole table to filter in Rust.

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{Row, SqlitePool};

use career_os_core::enums::*;
use career_os_core::ids::*;
use career_os_core::models::{Opportunity, OpportunityFilter, Page};
use career_os_core::traits::OpportunityRepo;
use career_os_core::urls::canonicalize;

use crate::error::{DbError, Result};
use crate::row::*;

/// Columns every opportunity read needs, in one place so the mapping cannot
/// drift between queries.
pub const COLUMNS: &str = "id, type, title, organizer, url, canonical_url, deadline_at, \
                       starts_at, ends_at, location, remote, prize, eligibility, skills, \
                       source_id, external_id, status, relevance_score, verified, \
                       first_seen_at, last_seen_at, posted_at, country, raw";

/// Rows a human should see: neither demo nor QA data (A3).
///
/// One named predicate rather than the same condition typed at every call site,
/// because there are twenty-odd queries over these tables and a hand-audited
/// `AND is_seed = 0 AND is_test = 0` is exactly the kind of list that is right
/// on the day it is written and wrong three queries later.
///
/// Not exported into the wire type on purpose: `is_test` is a property of this
/// database's history, not something a client needs to see or set.
pub const REAL_ONLY: &str = "is_seed = 0 AND is_test = 0";

/// Maps a row to the domain type.
fn map_opportunity(row: &sqlx::sqlite::SqliteRow) -> Result<Opportunity> {
    const E: &str = "opportunities";

    let type_ = decode(E, "type", &string(row, "type"), OpportunityType::parse)?;
    let status = decode(
        E,
        "status",
        &string(row, "status"),
        OpportunityStatus::parse,
    )?;
    let verified = decode(E, "verified", &string(row, "verified"), Verified::parse)?;

    let raw_json = opt_json(row, "raw");

    Ok(Opportunity {
        id: OpportunityId::parse(&row.get::<String, _>("id"))
            .unwrap_or_else(|_| OpportunityId::new()),
        r#type: type_,
        title: string(row, "title"),
        organizer: string(row, "organizer"),
        url: string(row, "url"),
        canonical_url: string(row, "canonical_url"),
        deadline_at: opt_instant(row, E, "deadline_at")?.map(wire_instant),
        starts_at: opt_instant(row, E, "starts_at")?.map(wire_instant),
        ends_at: opt_instant(row, E, "ends_at")?.map(wire_instant),
        location: opt_string(row, "location"),
        remote: flag(row, "remote"),
        prize: opt_string(row, "prize"),
        eligibility: opt_string(row, "eligibility"),
        skills: string_list(row, "skills"),
        source_id: source_id(row.get("source_id")),
        external_id: opt_string(row, "external_id"),
        status,
        relevance_score: opt_real(row, "relevance_score"),
        verified,
        first_seen_at: career_os_core::dates::to_wire(instant(row, E, "first_seen_at")?),
        last_seen_at: career_os_core::dates::to_wire(instant(row, E, "last_seen_at")?),
        posted_at: opt_string(row, "posted_at"),
        country: opt_string(row, "country"),
        raw: raw_json,
    })
}

/// Source id column to the domain type.
///
/// IDs are written by this code and constrained by the schema, so a parse failure
/// means corruption. Falling back to a fresh id keeps the read from panicking; the
/// row then simply fails to join to a source, which is visible, rather than
/// panicking inside a request.
fn source_id(raw: String) -> SourceId {
    SourceId::parse(&raw).unwrap_or_else(|_| SourceId::new())
}

/// A decoded keyset cursor: the position of the last row of the previous page.
///
/// Carries three components because that is exactly the ORDER BY key. SQLite's
/// row-value comparison `(a, b, c) > (?, ?, ?)` is what makes the resume
/// condition a single index seek rather than a disjunction.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cursor {
    /// Whether the row was undated. Undated rows sort last.
    ///
    /// Encoded as a decimal `0`/`1` because it is compared against SQLite's
    /// `IS NULL` result, which is an integer and never NULL.
    undated: bool,
    /// `deadline_at`/`ends_at`, or empty for an undated row.
    sort_key: String,
    /// `posted_at` falling back to `first_seen_at` for an undated row, empty for
    /// a dated one.
    ///
    /// A second key because the undated tail is newest-first while the dated
    /// head is oldest-first, and the cursor has to reproduce exactly the ORDER BY
    /// it resumes from. Reusing `sort_key` for both makes the seek disagree with
    /// the sort, which is the classic way to skip rows silently.
    undated_key: String,
    id: String,
}

impl Cursor {
    /// Opaque to callers. `|` appears in neither component, so no escaping or
    /// base64 is needed — and keeping it readable means a cursor can be
    /// inspected in a log line when a page comes back empty.
    fn encode(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            i64::from(self.undated),
            self.sort_key,
            self.undated_key,
            self.id
        )
    }

    fn decode(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(4, '|');
        let undated = parts.next()?;
        let sort_key = parts.next()?;
        let undated_key = parts.next()?;
        let id = parts.next()?;
        if id.is_empty() {
            return None;
        }
        Some(Self {
            undated: undated == "1",
            sort_key: sort_key.to_string(),
            undated_key: undated_key.to_string(),
            id: id.to_string(),
        })
    }
}

/// The cursor pointing just past `opp`.
fn cursor_for(opp: &Opportunity) -> String {
    match opp.expiry_wire() {
        Some(key) => Cursor {
            undated: false,
            sort_key: key.to_string(),
            undated_key: String::new(),
            id: opp.id.to_string(),
        },
        None => Cursor {
            undated: true,
            sort_key: String::new(),
            // The same expression the ORDER BY uses, so seek and sort agree.
            undated_key: opp
                .posted_at
                .clone()
                .unwrap_or_else(|| opp.first_seen_at.clone()),
            id: opp.id.to_string(),
        },
    }
    .encode()
}

/// The column list with every name prefixed by `opportunities.`, for queries that
/// join against an FTS table whose columns have the same names.
fn qualify_columns() -> String {
    qualify_columns_generic("opportunities", &COLUMNS.split(", ").collect::<Vec<_>>())
}

/// Qualifies each column with a table alias, for any FTS join.
///
/// FTS5 virtual tables expose their own `title`, `location` and `skills` columns,
/// so an unqualified name in a join is ambiguous and SQLite rejects the query.
pub(crate) fn qualify_columns_generic(table: &str, columns: &[&str]) -> String {
    columns
        .iter()
        .map(|c| format!("{table}.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Escapes LIKE wildcards so a literal `%` or `_` in a search term matches itself.
fn escape_like(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// SQLite implementation of [`OpportunityRepo`].
#[derive(Debug, Clone)]
pub struct SqliteOpportunityRepo {
    pool: SqlitePool,
}

impl SqliteOpportunityRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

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

    /**
     * The numbers the /opportunities tabs are labelled with, in one round trip.
     *
     * Counts are per bucket, per type and per source, and they are all computed
     * from the SAME rows the feed is built from -- the default listing, after
     * the sweeps -- rather than from a separate "stats" query that could drift.
     *
     * The bucket predicate is the generated one, for the same reason the filter
     * uses it: the number on the `India` tab and the rows behind it come from
     * one rule, so "the counts sum to the total" is a property rather than a
     * hope.
     */
    pub async fn feed_counts(&self, now: DateTime<Utc>) -> Result<FeedCounts> {
        self.archive_expired_at(now).await?;
        self.archive_for_disabled_sources(now).await?;

        let bucket_expr =
            career_os_core::location::bucket_predicate_sql("remote", "country", "location");
        // `REAL_ONLY` excludes seed and test fixtures; it does NOT filter by
        // status. The counts therefore need the feed's own status predicate as
        // well, or an archived row is counted and the tabs over-report. This was
        // caught by `the_bucket_counts_sum_to_the_total`, whose disabled-source
        // row is archived by the sweep immediately above and then counted
        // anyway.
        let real = format!("{REAL_ONLY} AND status NOT IN ('archived', 'dismissed')");

        let rows: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT bucket, COUNT(*) FROM (\
                 SELECT {bucket_expr} AS bucket FROM opportunities o WHERE {real}\
             ) GROUP BY bucket"
        ))
        .fetch_all(&self.pool)
        .await?;

        let mut india = 0;
        let mut remote = 0;
        let mut international = 0;
        for (bucket, n) in rows {
            match bucket.as_str() {
                "india" => india = n,
                "remote" => remote = n,
                _ => international = n,
            }
        }

        let by_type: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT type, COUNT(*) FROM opportunities WHERE {real} GROUP BY type ORDER BY 2 DESC"
        ))
        .fetch_all(&self.pool)
        .await?;

        let by_source: Vec<(String, i64)> = sqlx::query_as(&format!(
            "SELECT s.name, COUNT(*) FROM opportunities o \
             JOIN sources s ON s.id = o.source_id WHERE {real} \
             GROUP BY s.id ORDER BY 2 DESC"
        ))
        .fetch_all(&self.pool)
        .await?;

        // Freshness. `last_success_at` rather than `last_run_at`: a source that
        // ran and failed has told us nothing about how current the feed is, and
        // "last synced" that silently means "last attempted" is a lie a reader
        // cannot check.
        let (last_synced, enabled_count) = sqlx::query_as::<_, (Option<String>, i64)>(
            "SELECT MAX(last_success_at), COUNT(*) FROM sources WHERE enabled = 1",
        )
        .fetch_one(&self.pool)
        .await?;

        // Per-course, over the same rows as everything else above.
        //
        // One query PER PRESET rather than one six-column query. The single
        // wide version was written first and hardcoded `(i64, i64, i64, i64,
        // i64, i64)`: adding a seventh preset would then have needed the type
        // widened in the same edit, and `sqlx::query_as` would have failed to
        // compile rather than misread — but a count endpoint that stops
        // building when someone adds a course is a bad trade for saving six
        // local queries.
        let mut by_course: Vec<(String, i64)> = Vec::new();
        for p in career_os_core::courses::COURSE_PRESETS {
            let sql = format!(
                "SELECT COUNT(*) FROM ({prefix}) WHERE {real} AND {m}",
                prefix = career_os_core::courses::haystack_select_prefix("title", "skills"),
                real = real,
                m = career_os_core::courses::matches_hay_sql(p),
            );
            match sqlx::query_as::<_, (i64,)>(&sql)
                .fetch_one(&self.pool)
                .await
            {
                Ok(row) => by_course.push((p.id.to_string(), row.0)),
                // Degrade to no course counts rather than 500 the whole counts
                // endpoint, which would take the tab bar down with it.
                Err(e) => {
                    tracing::warn!(error = %e, preset = p.id, "course count unavailable");
                    by_course.clear();
                    break;
                }
            }
        }

        Ok(FeedCounts {
            all: india + remote + international,
            india,
            remote,
            international,
            by_type: by_type.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            by_source: by_source.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            by_course: by_course.into_iter().map(|(k, v)| (k, v as u32)).collect(),
            last_synced_at: last_synced,
            enabled_sources: enabled_count as u32,
        })
    }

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

    /// Upserts a batch inside one transaction (the pipeline's final stage).
    ///
    /// `ON CONFLICT (canonical_url) DO UPDATE` refreshes the volatile fields but
    /// never the status: a collector must not resurrect something the user
    /// archived or dismissed. It also leaves `first_seen_at` alone so "first seen"
    /// stays true.
    pub async fn upsert_batch(&self, items: &[Opportunity]) -> Result<UpsertOutcome> {
        let mut outcome = UpsertOutcome::default();
        if items.is_empty() {
            return Ok(outcome);
        }

        let mut tx = self.pool.begin().await?;

        for opp in items {
            let existing: Option<String> =
                sqlx::query_scalar("SELECT status FROM opportunities WHERE canonical_url = ?")
                    .bind(&opp.canonical_url)
                    .fetch_optional(&mut *tx)
                    .await?;

            // Respect a terminal status the user set. An `applied` or `dismissed`
            // item is refreshed but keeps its state.
            let status = match existing.as_deref() {
                Some("applied") => OpportunityStatus::Applied,
                Some("dismissed") => OpportunityStatus::Dismissed,
                Some("archived") => OpportunityStatus::Archived,
                Some("saved") => OpportunityStatus::Saved,
                _ => opp.status,
            };

            sqlx::query(
                "INSERT INTO opportunities (
                     id, type, title, organizer, url, canonical_url, deadline_at,
                     starts_at, ends_at, location, remote, prize, eligibility, skills,
                     source_id, external_id, status, relevance_score, verified,
                     first_seen_at, last_seen_at, posted_at, country, raw
                 ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT (canonical_url) DO UPDATE SET
                     type = excluded.type,
                     title = excluded.title,
                     organizer = excluded.organizer,
                     url = excluded.url,
                     deadline_at = COALESCE(excluded.deadline_at, opportunities.deadline_at),
                     starts_at = COALESCE(excluded.starts_at, opportunities.starts_at),
                     ends_at = COALESCE(excluded.ends_at, opportunities.ends_at),
                     location = COALESCE(excluded.location, opportunities.location),
                    -- COALESCEd like the other source-supplied dates: a feed that
                    -- stops publishing the field must not erase a date we hold.
                    -- NOT defaulted to first_seen_at -- noticing a row today is
                    -- not the same as it being posted today.
                    posted_at = COALESCE(excluded.posted_at, opportunities.posted_at),
                    country = COALESCE(excluded.country, opportunities.country),
                     remote = excluded.remote,
                     prize = COALESCE(excluded.prize, opportunities.prize),
                     eligibility = COALESCE(excluded.eligibility, opportunities.eligibility),
                     skills = excluded.skills,
                     -- `status` was bound but never written on conflict, so a row
                     -- that had been parked as `needs_date` silently reverted to
                     -- whatever the incoming item said, and a re-sync would drop
                     -- items out of the review queue the user had not cleared.
                     -- Bound as a parameter rather than `excluded.status`, so the
                     -- terminal-status check above still applies.
                     status = ?,
                     last_seen_at = excluded.last_seen_at,
                     raw = COALESCE(excluded.raw, opportunities.raw),
                     -- A row a user already verified stays verified.
                     verified = CASE WHEN opportunities.verified = 'ok' THEN 'ok'
                                     ELSE excluded.verified END,
                     -- A genuine collector sighting clears the QA flag (A3).
                     --
                     -- Upsert matches on `canonical_url`, so a row that a harness
                     -- wrote is not a *duplicate* of the real thing -- it is the
                     -- real thing, and the collector only now has it. Without this
                     -- the row would stay `is_test = 1` and be filtered out of
                     -- every feed forever, because no future sync would ever insert
                     -- a competing row to overwrite it.
                     --
                     -- Only `is_test` is cleared: `is_seed` marks demo data that was
                     -- deliberately created, and a collector legitimately
                     -- re-finding that URL should not promote the demo row into
                     -- the user's real feed.
                     is_test = 0",
            )
            .bind(opp.id.0.to_string())
            .bind(opp.r#type.as_str())
            .bind(&opp.title)
            .bind(&opp.organizer)
            .bind(&opp.url)
            .bind(&opp.canonical_url)
            .bind(&opp.deadline_at)
            .bind(&opp.starts_at)
            .bind(&opp.ends_at)
            .bind(&opp.location)
            .bind(i64::from(opp.remote))
            .bind(&opp.prize)
            .bind(&opp.eligibility)
            .bind(encode_list(&opp.skills))
            .bind(opp.source_id.0.to_string())
            .bind(&opp.external_id)
            .bind(status.as_str())
            .bind(opp.relevance_score)
            .bind(opp.verified.as_str())
            .bind(&opp.first_seen_at)
            .bind(&opp.last_seen_at)
            .bind(&opp.posted_at)
            .bind(&opp.country)
            .bind(opp.raw.as_ref().map(encode_json))
            .bind(status.as_str())
            .execute(&mut *tx)
            .await?;

            if existing.is_some() {
                outcome.updated += 1;
            } else {
                outcome.inserted += 1;
            }
        }

        tx.commit().await?;
        Ok(outcome)
    }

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
        core::traits::OpportunityRepo::list(self, &filter, limit, cursor)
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
        core::traits::OpportunityRepo::list(self, &filter, limit, cursor)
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
    /// used by `career-os backup` and by nothing the user sees.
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

    /// Applies a status and/or score change (F-32).
    pub async fn patch(
        &self,
        id: OpportunityId,
        status: Option<OpportunityStatus>,
        score: Option<f64>,
        deadline_at: Option<String>,
    ) -> Result<Opportunity> {
        if let Some(v) = score {
            core::validate::score("opportunity", v).map_err(|e| DbError::Query(e.to_string()))?;
        }

        // Coalesced so a patch touching one field leaves the other alone, and so a
        // caller never has to send the value it did not mean to change.
        let res = sqlx::query(
            "UPDATE opportunities
                SET status = COALESCE(?, status),
                    relevance_score = COALESCE(?, relevance_score),
                    deadline_at = COALESCE(?, deadline_at)
              WHERE id = ?",
        )
        .bind(status.map(|s| s.as_str()))
        .bind(score)
        .bind(deadline_at)
        .bind(id.0.to_string())
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(DbError::not_found("opportunity", id));
        }

        core::traits::OpportunityRepo::get(self, id)
            .await
            .map_err(DbError::from)
    }

    /// Reads one row by id.
    pub async fn get_one(&self, id: OpportunityId) -> Result<Opportunity> {
        core::traits::OpportunityRepo::get(self, id)
            .await
            .map_err(DbError::from)
    }

    pub async fn set_verified(&self, id: OpportunityId, verified: Verified) -> Result<()> {
        sqlx::query("UPDATE opportunities SET verified = ?, last_seen_at = ? WHERE id = ?")
            .bind(verified.as_str())
            .bind(now_wire())
            .bind(id.0.to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Distinct source ids referenced by opportunities, for `/verify` (F-68).
    pub async fn distinct_source_ids(&self) -> Result<Vec<SourceId>> {
        let rows = sqlx::query(&format!(
            "SELECT DISTINCT source_id FROM opportunities WHERE {REAL_ONLY}"
        ))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .filter_map(|r| SourceId::parse(r.get::<String, _>("source_id").as_str()).ok())
            .collect())
    }

    /// Opportunities with no date at all, used by the truth checks in `/verify`.
    pub async fn undated(&self) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE (deadline_at IS NULL AND ends_at IS NULL AND status != 'archived')
                AND {REAL_ONLY}"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_opportunity).collect()
    }

    /// Live items whose deadline is already in the past. Should always be empty;
    /// a non-empty result means `archive_expired` has not run.
    pub async fn expired_but_live(&self, now: DateTime<Utc>) -> Result<Vec<Opportunity>> {
        let rows = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE status IN ('active', 'applied', 'saved')
                AND {REAL_ONLY}
                AND COALESCE(deadline_at, ends_at) IS NOT NULL
                AND COALESCE(deadline_at, ends_at) < ?"
        ))
        .bind(wire_instant(now))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_opportunity).collect()
    }
}

/// What a batch upsert did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpsertOutcome {
    pub inserted: u64,
    pub updated: u64,
}

/// Builds an FTS5 MATCH expression from raw user input.
///
/// Every term is quoted, which makes FTS5 treat it as a literal string rather
/// than syntax. Without this, a search for `C++` or `data OR science` is a parse
/// error, and a search for `rust*` silently means something else.
pub fn fts_query(input: &str) -> String {
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#' && c != '.')
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect();

    if terms.is_empty() {
        // A query of only punctuation would otherwise become an empty MATCH,
        // which FTS5 rejects with "fts5: syntax error".
        return "\"\"".to_string();
    }

    let last = terms.len() - 1;
    let mut parts: Vec<String> = Vec::with_capacity(terms.len());
    for (i, t) in terms.into_iter().enumerate() {
        if i == last {
            // Prefix-match the final term so search-as-you-type narrows.
            parts.push(format!("{t}*"));
        } else {
            parts.push(t);
        }
    }
    // Implicit AND: every term must appear, which is what a user expects from a
    // search box.
    parts.join(" ")
}

/// Canonicalizes an opportunity's URL before storage.
pub fn canonical_for(opp: &Opportunity) -> String {
    let c = canonicalize(&opp.url);
    if c.is_empty() {
        // A row with an empty canonical URL would collide with every other such
        // row under the unique index. Falling back to the raw URL keeps it
        // unique-ish and lets the rejects table record the real problem.
        opp.url.clone()
    } else {
        c
    }
}

use career_os_core as core;

#[async_trait]
impl OpportunityRepo for SqliteOpportunityRepo {
    async fn get(&self, id: OpportunityId) -> core::Result<Opportunity> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities WHERE id = ? AND {REAL_ONLY}"
        ))
        .bind(id.0.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(DbError::from)?
        .ok_or_else(|| core::Error::not_found("opportunity", id))?;
        map_opportunity(&row).map_err(core::Error::from)
    }

    async fn insert(&self, opp: &Opportunity) -> core::Result<()> {
        self.upsert_batch(std::slice::from_ref(opp)).await?;
        Ok(())
    }

    async fn update(&self, opp: &Opportunity) -> core::Result<()> {
        let res = sqlx::query(
            "UPDATE opportunities SET
                 type = ?, title = ?, organizer = ?, url = ?, canonical_url = ?,
                 deadline_at = ?, starts_at = ?, ends_at = ?, location = ?, remote = ?,
                 prize = ?, eligibility = ?, skills = ?, external_id = ?, status = ?,
                 relevance_score = ?, verified = ?, last_seen_at = ?
             WHERE id = ?",
        )
        .bind(opp.r#type.as_str())
        .bind(&opp.title)
        .bind(&opp.organizer)
        .bind(&opp.url)
        .bind(&opp.canonical_url)
        .bind(&opp.deadline_at)
        .bind(&opp.starts_at)
        .bind(&opp.ends_at)
        .bind(&opp.location)
        .bind(i64::from(opp.remote))
        .bind(&opp.prize)
        .bind(&opp.eligibility)
        .bind(encode_list(&opp.skills))
        .bind(&opp.external_id)
        .bind(opp.status.as_str())
        .bind(opp.relevance_score)
        .bind(opp.verified.as_str())
        .bind(now_wire())
        .bind(opp.id.0.to_string())
        .execute(&self.pool)
        .await
        .map_err(DbError::from)?;

        if res.rows_affected() == 0 {
            return Err(core::Error::not_found("opportunity", opp.id));
        }
        Ok(())
    }

    async fn list(
        &self,
        filter: &OpportunityFilter,
        limit: u32,
        cursor: Option<&str>,
    ) -> core::Result<Page<Opportunity>> {
        // Every predicate is accumulated into one statement with bound
        // parameters. The only text interpolated into the SQL comes from the
        // filter's own enums (a fixed vocabulary we control), never from a raw
        // query string — `search` is bound, not concatenated.
        let mut where_parts: Vec<String> = Vec::new();
        let mut params: Vec<String> = Vec::new();

        // Pushed before every other predicate, and unconditionally, so no branch
        // of the filter below can opt out of it by forgetting a line.
        where_parts.push(REAL_ONLY.to_string());

        match filter.status {
            Some(s) => {
                where_parts.push("status = ?".to_string());
                params.push(s.as_str().to_string());
            }
            None => {
                // A default listing never surfaces archived or dismissed rows.
                where_parts.push("status NOT IN ('archived', 'dismissed')".to_string());
            }
        }

        if let Some(bucket) = filter.bucket {
            // The SAME generated predicate the counts are computed from, so a
            // tab's number and the rows under it cannot disagree.
            where_parts.push(format!(
                "{} = '{}'",
                career_os_core::location::bucket_predicate_sql("remote", "country", "location"),
                bucket.as_str()
            ));
        }

        if let Some(t) = filter.r#type {
            where_parts.push("type = ?".to_string());
            params.push(t.as_str().to_string());
        }
        if let Some(sid) = filter.source_id {
            where_parts.push("source_id = ?".to_string());
            params.push(sid.0.to_string());
        }
        if filter.remote_only == Some(true) {
            where_parts.push("remote = 1".to_string());
        }
        if let Some(v) = filter.verified {
            where_parts.push("verified = ?".to_string());
            params.push(v.as_str().to_string());
        }
        // Skills are a JSON array on the row, so membership is an `EXISTS` over
        // `json_each`. OR-ed, matching `OpportunityFilter::skills`.
        if !filter.skills.is_empty() {
            let placeholders = vec!["?"; filter.skills.len()].join(", ");
            where_parts.push(format!(
                "EXISTS (SELECT 1 FROM json_each(opportunities.skills) \
                   WHERE json_each.value IN ({placeholders}))"
            ));
            for s in &filter.skills {
                params.push(s.clone());
            }
        }
        if let Some(org) = filter
            .organizer
            .as_deref()
            .map(str::trim)
            .filter(|o| !o.is_empty())
        {
            // LIKE with an escaped pattern: the reader's text is data, and an
            // unescaped `%` would turn "100%" into "anything".
            where_parts.push("LOWER(organizer) LIKE ? ESCAPE '\\'".to_string());
            params.push(format!("%{}%", escape_like(&org.to_lowercase())));
        }
        // An undated item is never in the default feed (PRD 5.2): it parks in
        // its own review queue. `include_needs_date` is a union, not a
        // replacement — asking for the queue *as well as* live items still returns
        // both, which is what the review screen wants.
        // The date gate and the status filter have to agree. Asking for
        // `status = needs_date` used to still append `... IS NOT NULL`, which
        // excluded exactly the undated rows being requested -- so /needs-date
        // always came back empty while the rows sat in the table.
        let wants_queue = filter.include_needs_date == Some(true)
            || filter.status == Some(OpportunityStatus::NeedsDate);
        if wants_queue {
            where_parts.push(
                "((COALESCE(deadline_at, ends_at) IS NOT NULL) OR status = 'needs_date')"
                    .to_string(),
            );
        } else {
            //
            // Undated rows from a CONNECTOR are in the feed.
            //
            // They used to be excluded here, which is why the live feed could
            // only ever show seeded rows: SimplifyJobs publishes open listings
            // and not one carries a deadline, so "dated only" meant "nothing
            // that came from the internet".
            //
            // The split is by source, not by date. An undated row the READER
            // added by hand is not in the feed -- it stays in the needs-a-date
            // panel, which is where a date gets given. `sources.type = 'import'`
            // is the manual marker; a row with no source row at all still shows,
            // because a missing source is not evidence of a hand-typed entry.
            where_parts.push(
                "(COALESCE(deadline_at, ends_at) IS NOT NULL \
                   OR EXISTS (SELECT 1 FROM sources s \
                               WHERE s.id = opportunities.source_id AND s.type <> 'import'))"
                    .to_string(),
            );
        }
        if let Some(days) = filter.closing_within_days {
            where_parts.push("COALESCE(deadline_at, ends_at) BETWEEN ? AND ?".to_string());
            params.push(wire_instant(Utc::now()));
            params.push(wire_instant(Utc::now() + chrono::Duration::days(days)));
        }
        if let Some(term) = filter
            .search
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            // `%` and `_` are LIKE wildcards; a user searching for "c++" must not
            // accidentally match everything.
            where_parts.push(
                "(title LIKE ? ESCAPE '\\' COLLATE NOCASE
                  OR organizer LIKE ? ESCAPE '\\' COLLATE NOCASE)"
                    .to_string(),
            );
            let like = format!("%{}%", escape_like(term));
            params.push(like.clone());
            params.push(like);
        }

        // Keyset pagination on the same expression the ORDER BY uses.
        //
        // The cursor carries the last row's `(is_null, sort_key, id)`. Because
        // the sort puts undated rows last, the boolean has to be part of the key
        // too, or the first page could hand back a cursor that skips the dated
        // rows entirely.
        if let Some(raw_cursor) = cursor {
            let Some(decoded) = Cursor::decode(raw_cursor) else {
                return Err(core::Error::validation(
                    "page",
                    "cursor",
                    "malformed cursor; omit it to start from the first page",
                ));
            };
            // The resume condition is the explicit three-way lexicographic
            // expansion of `> (a, b, c)`.
            //
            // It is written out rather than using SQLite's row-value form
            // `(a, b, c) > (?, ?, ?)` for two measured reasons:
            //   * `x IS NULL` already evaluates to 0 or 1 and is never NULL, so
            //     `(x IS NULL) = ?` is a NULL-valued comparison that can never be
            //     true. That silently empties the result set — a cursor that
            //     always returns nothing, with no error to explain why.
            //   * Row-value comparison does not apply element-wise TEXT
            //     comparison to *expressions*; it is defined for columns.
            // The expansion below is verified against SQLite directly, and the
            // `id` tiebreaker keeps the sort key unique so the seek is exact.
            // `key IS NOT NULL` is used rather than `key IS NULL = 0`: `IS NULL`
            // already yields 0/1 and is never NULL, so comparing that result to 0
            // is a NULL-valued comparison that can never be true. Written as an
            // equality the predicate silently matches nothing, which is exactly
            // the kind of bug that ships as "pagination returns an empty page".
            //
            // Arm 1 covers an undated row resuming into the undated tail; arms 2
            // and 3 resume within the dated rows, the second splitting on the
            // unique `id` tiebreaker.
            // Written out as an explicit disjunction rather than SQLite's
            // `(a, b, c) > (?, ?, ?)` row-value form, for two measured reasons:
            //
            //  * `x IS NULL` already evaluates to 0 or 1 and is *never* NULL, so
            //    comparing that result to 0 is a NULL-valued comparison that can
            //    never be true. Written as `IS NULL = 0` the predicate silently
            //    matches nothing and every cursor returns an empty page.
            //  * Row-value comparison does not apply element-wise TEXT comparison
            //    to *expressions*; it is defined for plain columns.
            //
            // The arms are the lexicographic expansion of "strictly after
            // (undated, deadline, id)", and crucially they are **total** — every
            // row sorts into exactly one of them:
            //
            //   1. still in the dated group, with a later deadline
            //   2. same deadline, later id
            //   3. into the undated tail, reachable only from the last dated row
            //
            // Totality is what makes the one-extra-row probe sound. If an arm
            // could exclude a row that sorts later, `has_more` would go false
            // while rows remained and paging would silently truncate.
            let key = "COALESCE(deadline_at, ends_at)";
            let dated_group = format!("({key} IS NOT NULL AND NOT (?))");
            // The undated tail's sort key, written once here and once in the
            // ORDER BY below. When the two drift, paging skips rows with no
            // error to say so.
            let ukey = "COALESCE(posted_at, first_seen_at)";
            where_parts.push(format!(
                "({dated_group} AND ({key} > ? OR ({key} = ? AND id > ?))) \
                 OR ({key} IS NULL AND (?)) \
                 OR ({key} IS NULL AND ? AND ({ukey} < ? OR ({ukey} = ? AND id > ?)))",
            ));
            // `?` 1 = "the cursor was dated", which is what keeps a dated cursor
            // from jumping into the undated tail early.
            params.push(i64::from(decoded.undated).to_string());
            params.push(decoded.sort_key.clone());
            params.push(decoded.sort_key.clone());
            params.push(decoded.id.clone());
            params.push(i64::from(!decoded.undated).to_string());
            // ...and here 1 = "the cursor was undated", the mirror image: an
            // undated cursor must not walk back into the dated head.
            params.push(i64::from(decoded.undated).to_string());
            // DESC within the undated tail, so the seek is `<` not `>`.
            params.push(decoded.undated_key.clone());
            params.push(decoded.undated_key.clone());
            params.push(decoded.id);
        }

        let where_clause = if where_parts.is_empty() {
            "1 = 1".to_string()
        } else {
            where_parts.join(" AND ")
        };

        // One extra row answers "is there a next page?" without a second COUNT.
        //
        // This is only sound because the resume predicate is a strict suffix of
        // the sort order: a row after the cursor in sort order is also after it
        // under the cursor predicate. That holds because undated rows sort last
        // *and* the cursor records whether it sat in the dated or undated group.
        let fetch = i64::from(limit) + 1;
        let sql = format!(
            "SELECT {COLUMNS} FROM opportunities
              WHERE {where_clause}
              ORDER BY COALESCE(deadline_at, ends_at) IS NULL ASC,
                       CASE WHEN COALESCE(deadline_at, ends_at) IS NOT NULL
                            THEN COALESCE(deadline_at, ends_at) END ASC,
                       COALESCE(posted_at, first_seen_at) DESC,
                       id ASC
              LIMIT {fetch}"
        );

        let mut query = sqlx::query(&sql);
        for p in &params {
            query = query.bind(p);
        }
        let rows = query.fetch_all(&self.pool).await.map_err(DbError::from)?;

        let has_more = rows.len() > limit as usize;
        let items: Vec<Opportunity> = rows
            .iter()
            .take(limit as usize)
            .map(map_opportunity)
            .collect::<Result<Vec<_>>>()
            .map_err(core::Error::from)?;

        let next_cursor = if has_more {
            items.last().map(cursor_for)
        } else {
            None
        };

        Ok(Page {
            items,
            next_cursor,
            has_more,
        })
    }

    async fn live(&self, now: DateTime<Utc>, limit: u32) -> core::Result<Vec<Opportunity>> {
        SqliteOpportunityRepo::live(self, now, limit)
            .await
            .map_err(core::Error::from)
    }

    async fn needs_date(&self, limit: u32) -> core::Result<Vec<Opportunity>> {
        SqliteOpportunityRepo::needs_date(self, limit)
            .await
            .map_err(core::Error::from)
    }

    async fn find_by_canonical_url(&self, canonical: &str) -> core::Result<Option<Opportunity>> {
        let row = sqlx::query(&format!(
            "SELECT {COLUMNS} FROM opportunities WHERE canonical_url = ?"
        ))
        .bind(canonical)
        .fetch_optional(&self.pool)
        .await
        .map_err(DbError::from)?;
        row.as_ref()
            .map(map_opportunity)
            .transpose()
            .map_err(core::Error::from)
    }

    async fn archive_expired(&self, now: DateTime<Utc>) -> core::Result<u64> {
        SqliteOpportunityRepo::archive_expired_at(self, now)
            .await
            .map_err(core::Error::from)
    }

    async fn count_by_status(&self) -> core::Result<Vec<(OpportunityStatus, i64)>> {
        SqliteOpportunityRepo::counts(self)
            .await
            .map_err(core::Error::from)
    }

    async fn all_sources(&self) -> core::Result<Vec<SourceId>> {
        SqliteOpportunityRepo::distinct_source_ids(self)
            .await
            .map_err(core::Error::from)
    }
}

/// Convenience for tests and the CLI: today's date in UTC.
pub fn today_utc() -> NaiveDate {
    Utc::now().date_naive()
}

/// Lets the pipeline write through this repository.
///
/// The trait lives in `core` and the behaviour here, so the pipeline stays
/// testable against a recording sink while production writes to SQLite. Without
/// this the only implementations were in the pipeline's own tests, so nothing
/// could actually run a sync.
#[async_trait::async_trait]
impl core::traits::UpsertSink for SqliteOpportunityRepo {
    async fn upsert_batch(
        &self,
        opps: &[Opportunity],
    ) -> core::error::Result<core::traits::UpsertStats> {
        // The inherent method, to avoid recursing through this impl.
        let outcome = SqliteOpportunityRepo::upsert_batch(self, opps)
            .await
            .map_err(core::Error::from)?;
        Ok(core::traits::UpsertStats {
            inserted: outcome.inserted,
            updated: outcome.updated,
            skipped: 0,
        })
    }
}

/// What the tabs are labelled with. See `feed_counts`.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedCounts {
    /// `india + remote + international`, asserted by `the_bucket_counts_sum_to_the_total`.
    pub all: i64,
    pub india: i64,
    pub remote: i64,
    pub international: i64,
    pub by_type: Vec<(String, u32)>,
    pub by_source: Vec<(String, u32)>,
    /// Per course preset, from the same sweep. See `career_os_core::courses`
    /// for why these used to be counted in the browser and what that cost.
    pub by_course: Vec<(String, u32)>,
    /// `MAX(last_success_at)` across ENABLED sources. Null until one succeeds.
    pub last_synced_at: Option<String>,
    pub enabled_sources: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    /// Builds a one-row-per-case `opportunities` table and returns the pool, so
    /// a test can ask SQL the same question the browser asks in TypeScript.
    ///
    /// The rows are INSERTed directly rather than through the repository: this
    /// is about the generated predicate, not about the write path, and going
    /// through `insert` would only add ways for the test to fail for the wrong
    /// reason.
    async fn raw_pool() -> SqlitePool {
        // `open_in_memory` runs the real migrations, so `opportunities` already
        // exists with its real columns and constraints. That is deliberate: a
        // test that builds its own simplified table is testing the simplified
        // table.
        open_in_memory().await.expect("in-memory db")
    }

    /// Inserts one fixture row.
    ///
    /// A plain `INSERT`, deliberately. This started as `INSERT OR IGNORE`, which
    /// SILENTLY dropped every row: `source_id` is NOT NULL with no default, the
    /// constraint fired, and the tests went on to assert against an empty table.
    /// The parity test passed for the wrong reason (0 = 0), and the "systems
    /// does not count everything" test failed on `0 < 0` — which is the only
    /// reason it was caught at all. An `OR IGNORE` in a fixture is a trapdoor
    /// under exactly the tests that need it to fail loudly.
    async fn seed(pool: &SqlitePool, title: &str, skills: &[&str]) {
        let json = format!(
            "[{}]",
            skills
                .iter()
                .map(|s| format!("\"{s}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        sqlx::query(
            "INSERT INTO opportunities
                (id, type, title, organizer, url, canonical_url, status, skills,
                 source_id, first_seen_at, last_seen_at)
             VALUES (?, 'internship', ?, 'Acme', ?, ?, 'active', ?,
                     'src-test', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(title)
        .bind(format!("https://example.test/{}", uuid::Uuid::new_v4()))
        .bind(format!("https://example.test/{}", uuid::Uuid::new_v4()))
        .bind(json)
        .execute(pool)
        .await
        .unwrap_or_else(|e| panic!("insert fixture row {title:?}: {e}"));
    }

    /// The rows chosen to break the SQL if it can be broken.
    ///
    /// Each one exists because it is a way the two rules could disagree:
    /// quoting (`go","rust` must not match across skills), case, the single
    /// letter `c`, an empty haystack, and punctuation that is meaningful in a
    /// title but not in a vocabulary.
    async fn parity_cases(pool: &SqlitePool) {
        seed(pool, "Backend Rust Intern", &["golang", "docker"]).await;
        seed(pool, "RUST uppercase title", &[]).await;
        seed(pool, "Cyber Security Analyst Intern", &[]).await;
        seed(pool, "Product Design Intern", &["figma"]).await;
        seed(pool, "", &[]).await;
        seed(pool, "Machine Learning Engineer", &["PyTorch", "NLP"]).await;
        seed(pool, "Data Platform Intern", &["kubernetes", "aws"]).await;
        seed(pool, "Embedded Firmware Intern", &["rtos", "c"]).await;
        seed(pool, "Go and Rust Backend", &["go", "rust"]).await;
        seed(pool, "Marketing Coordinator", &["seo"]).await;
        seed(pool, "Web / Full-stack Developer", &["react", "typescript"]).await;
        seed(pool, "Hardware Design Intern", &["vlsi", "verilog"]).await;
    }

    /// The reported bug, at the SQL boundary: a one-letter term inside ordinary
    /// words must count ZERO.
    ///
    /// The old `systems` preset carried `"c"`. Every row whose title contained
    /// the letter c matched it — measured at 50 of 50 loaded rows, which is how
    /// "Systems / Cloud" came to describe the whole feed. A length check on the
    /// term list (`no_preset_matches_on_a_single_letter`) stops that particular
    /// typo; this proves the MATCHER itself is safe, so the next short term
    /// someone adds cannot reintroduce it.
    ///
    /// The same fixtures cover `"go"` (Google) and `"r"` (React), because they
    /// are the same failure at two characters instead of one.
    #[tokio::test]
    async fn a_bare_letter_inside_ordinary_words_counts_zero() {
        let pool = raw_pool().await;
        for title in [
            "Computer Science Intern",
            "Career Fair Volunteer",
            "Cookie Marketing Intern",
            "Google Summer of Code",
            "React Developer",
            "Graduate Scheme",
        ] {
            seed(&pool, title, &[]).await;
        }
        // The control: a row where the word stands alone, so a zero cannot be
        // an artifact of a rule that never matches anything.
        seed(&pool, "C developer", &[]).await;

        let probe = career_os_core::courses::CoursePreset {
            id: "probe",
            label: "Probe",
            terms: &["c"],
        };
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            career_os_core::courses::matches_sql(&probe, "title", "skills")
        );
        let (n,): (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");

        assert_eq!(
            n, 1,
            "a bare `c` matched {n} rows; only the standalone `C developer` is a word"
        );
    }

    /// The SQL the endpoint uses, and the Rust transcription of the browser's
    /// `contains` loop, must agree on every preset and every row.
    ///
    /// This is the whole reason the taxonomy moved into `core`. Two copies of a
    /// matching rule WILL drift — `check:forms` measured one palette under nine
    /// names — and the drift here would be a chip count that silently describes
    /// a different set of listings from the filter it sits next to.
    #[tokio::test]
    async fn course_counts_match_the_browser_rule() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT title, skills, id FROM opportunities ORDER BY rowid")
                .fetch_all(&pool)
                .await
                .expect("read rows");
        // The fixtures must actually be in the table. Without this the whole
        // test compares 0 to 0 and passes — which is exactly what it did while
        // the fixture inserts were being silently ignored. A preset matching
        // nothing is legitimate (`cse-core` here), so the emptiness check has to
        // be on the TABLE, not on any one preset.
        assert_eq!(
            rows.len(),
            12,
            "expected 12 fixture rows, found {} -- a fixture insert is being swallowed",
            rows.len()
        );
        let any_match: i64 = rows
            .iter()
            .filter(|(title, skills, _)| {
                let list: Vec<String> =
                    serde_json::from_str::<Vec<String>>(skills).unwrap_or_default();
                career_os_core::courses::COURSE_PRESETS.iter().any(|p| {
                    career_os_core::courses::matches(
                        &career_os_core::courses::haystack(title, &list),
                        p,
                    )
                })
            })
            .count() as i64;
        assert!(
            any_match > 0,
            "no fixture row matches any preset, so the comparison would be vacuous"
        );

        for p in career_os_core::courses::COURSE_PRESETS {
            let sql = format!(
                "SELECT COUNT(*) FROM opportunities WHERE {}",
                career_os_core::courses::matches_sql(p, "title", "skills")
            );
            let from_sql: (i64,) = sqlx::query_as(&sql)
                .fetch_one(&pool)
                .await
                .expect("count via sql");

            let from_rust = rows
                .iter()
                .filter(|(title, skills, _)| {
                    let list: Vec<String> =
                        serde_json::from_str::<Vec<String>>(skills).unwrap_or_default();
                    career_os_core::courses::matches(
                        &career_os_core::courses::haystack(title, &list),
                        p,
                    )
                })
                .count() as i64;

            assert_eq!(
                from_sql.0, from_rust,
                "preset {}: SQL says {}, the browser's rule says {}",
                p.id, from_sql.0, from_rust
            );
        }
    }

    /// The fast form (a subquery exposing `hay`) and the self-contained form
    /// must agree.
    ///
    /// They are two implementations of one rule, and only one is used in
    /// production. The other exists so a caller can count without restructuring
    /// its query — which means it can rot silently. This is the check that
    /// stops that, and it runs on rows chosen to break it (quoting, case, the
    /// empty title, and the `c`-as-a-skill case).
    #[tokio::test]
    async fn the_fast_and_self_contained_course_sql_agree() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        for p in career_os_core::courses::COURSE_PRESETS {
            let fast = format!(
                "SELECT COUNT(*) FROM ({}) WHERE {REAL_ONLY} AND {}",
                career_os_core::courses::haystack_select_prefix("title", "skills"),
                career_os_core::courses::matches_hay_sql(p),
            );
            let slow = format!(
                "SELECT COUNT(*) FROM opportunities WHERE {REAL_ONLY} AND {}",
                career_os_core::courses::matches_sql(p, "title", "skills")
            );
            let a: (i64,) = sqlx::query_as(&fast).fetch_one(&pool).await.expect("fast");
            let b: (i64,) = sqlx::query_as(&slow)
                .fetch_one(&pool)
                .await
                .expect("self-contained");
            assert_eq!(
                a.0, b.0,
                "preset {}: fast says {}, self-contained says {}",
                p.id, a.0, b.0
            );
        }
    }

    /// The subquery the fast count wraps must expose EVERY column.
    ///
    /// It selects `*` because the `WHERE` it feeds filters on `is_seed` and
    /// `is_test`. A prefix that exposed only `title` and `skills` made those
    /// predicates fail to resolve, the query errored, and `feed_counts`
    /// degraded to an empty course list — so the page looked fine and the
    /// counts were simply gone. This runs the real predicate against the real
    /// prefix, which is the only combination the endpoint uses.
    #[tokio::test]
    async fn the_fast_count_runs_the_real_feed_predicate() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;
        // A seed row the real feed excludes.
        sqlx::query(
            "INSERT INTO opportunities
                (id, type, title, organizer, url, canonical_url, status, skills,
                 source_id, first_seen_at, last_seen_at, is_seed)
             VALUES ('seeded', 'internship', 'Rust Intern', 'Acme',
                     'https://example.test/seed', 'https://example.test/seed',
                     'active', '[\"rust\"]', 'src-test',
                     '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z', 1)",
        )
        .execute(&pool)
        .await
        .expect("insert seed row");

        let real = format!("{REAL_ONLY} AND status NOT IN ('archived', 'dismissed')");
        let prefix = career_os_core::courses::haystack_select_prefix("title", "skills");
        let m = career_os_core::courses::matches_hay_sql(
            career_os_core::courses::preset("systems").expect("systems"),
        );
        let sql = format!("SELECT COUNT(*) FROM ({prefix}) WHERE {real} AND {m}");
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");

        // The same count with the seed row REMOVED. Equality is the real
        // assertion: if `is_seed` had not been applied, the two would differ by
        // one, and asserting a literal would just encode today's fixture count.
        sqlx::query("DELETE FROM opportunities WHERE is_seed = 1")
            .execute(&pool)
            .await
            .expect("delete seed row");
        let after: (i64,) = sqlx::query_as(&sql)
            .fetch_one(&pool)
            .await
            .expect("count again");
        assert_eq!(
            n.0, after.0,
            "the seed row was counted: `is_seed` is not reaching the predicate through the prefix"
        );
        assert!(
            n.0 > 0,
            "nothing matched, so the equality above would hold vacuously"
        );
    }

    /// A row's skills are stored as a JSON array; a term must not be able to
    /// match ACROSS two of them.
    ///
    /// With `skills` left as `["go","rust"]`, the substring `go","r` is
    /// present in the column text. No term today is that string, but the shape
    /// of the bug is that a COUNT would come from a match that exists only
    /// because of a quoting character.
    #[tokio::test]
    async fn a_term_cannot_match_across_two_skills() {
        let pool = raw_pool().await;
        seed(&pool, "Backend", &["go", "rust"]).await;

        let probe = career_os_core::courses::CoursePreset {
            id: "probe",
            label: "Probe",
            terms: &["go\",\"r"],
        };
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            career_os_core::courses::matches_sql(&probe, "title", "skills")
        );
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");
        assert_eq!(n.0, 0, "a term matched across the JSON quoting");
    }

    /// `systems` used to carry the bare term `"c"`, which matched ANY text
    /// containing the letter c — so it counted nearly the entire feed.
    #[tokio::test]
    async fn the_systems_preset_does_not_count_every_row() {
        let pool = raw_pool().await;
        parity_cases(&pool).await;

        let p = career_os_core::courses::preset("systems").expect("systems");
        let sql = format!(
            "SELECT COUNT(*) FROM opportunities WHERE {}",
            career_os_core::courses::matches_sql(p, "title", "skills")
        );
        let n: (i64,) = sqlx::query_as(&sql).fetch_one(&pool).await.expect("count");
        let total: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM opportunities")
            .fetch_one(&pool)
            .await
            .expect("total");
        assert!(
            n.0 < total.0,
            "systems matched all {} rows — the single-letter term is back",
            total.0
        );
    }

    async fn repo() -> SqliteOpportunityRepo {
        let pool = open_in_memory().await.expect("in-memory db");
        SqliteOpportunityRepo::new(pool)
    }

    fn opp(
        title: &str,
        url: &str,
        deadline: Option<&str>,
        status: OpportunityStatus,
    ) -> Opportunity {
        opp_skills(title, url, deadline, status, "Rust")
    }

    fn opp_skills(
        title: &str,
        url: &str,
        deadline: Option<&str>,
        status: OpportunityStatus,
        skills: &str,
    ) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: url.into(),
            canonical_url: canonicalize(url),
            deadline_at: deadline.map(str::to_string),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec![skills.to_string()],
            source_id: SourceId::new(),
            external_id: None,
            status,
            relevance_score: Some(0.8),
            verified: Verified::Unverified,
            first_seen_at: wire_instant(Utc::now()),
            posted_at: None,
            country: None,
            last_seen_at: wire_instant(Utc::now()),
            raw: None,
        }
    }

    #[tokio::test]
    async fn roundtrips_an_opportunity() {
        let r = repo().await;
        let o = opp(
            "Internship",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        let id = o.id;
        r.insert(&o).await.expect("insert");

        let back = r.get(id).await.expect("get");
        assert_eq!(back.title, "Internship");
        assert_eq!(back.skills, vec!["Rust"]);
        assert_eq!(back.status, OpportunityStatus::Active);
        assert_eq!(back.verified, Verified::Unverified);
        assert_eq!(back.relevance_score, Some(0.8));
    }

    #[tokio::test]
    async fn get_missing_is_not_found() {
        let r = repo().await;
        assert!(r.get(OpportunityId::new()).await.is_err());
    }

    /// A row the source stopped returning must retire -- this is the whole
    /// point, since `archive_expired_at` only catches rows carrying a deadline
    /// and a listing whose closing date was never published is invisible to it.
    #[tokio::test]
    async fn a_row_absent_past_the_grace_period_is_archived() {
        let r = repo().await;
        let src = SourceId::new();
        let mut o = opp(
            "Gone",
            "https://a.com/gone",
            None,
            OpportunityStatus::Active,
        );
        o.source_id = src;
        r.upsert_batch(&[o.clone()]).await.expect("seed");

        // Seen 30 days ago: inside a 90-day grace period, so it must survive.
        //
        // Stamped 30 days back rather than "now" on purpose. An earlier version
        // stamped it `now`, which passes whether or not a grace period exists
        // -- `last_seen_at < cutoff` is false either way when the two are
        // equal, so the assertion could not fail. The interesting row is one
        // that is genuinely a little stale, because that is the row a missing
        // grace period would wrongly retire.
        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(30)))
            .execute(r.pool())
            .await
            .expect("backdate 30d");
        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("recent");
        assert_eq!(n, 0, "a fresh sighting must not be retired");

        // Backdate it past the grace period.
        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(200)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("stale");
        assert_eq!(n, 1, "a 200-day-old sighting should retire");
        assert_eq!(
            r.get(o.id).await.expect("still there").status,
            OpportunityStatus::Archived
        );
    }

    /// One source going quiet must not take the others' listings with it.
    ///
    /// The archive is scoped to one source, and that scoping is the only thing
    /// separating a broken parser from a feed-wide data loss.
    #[tokio::test]
    async fn absence_is_scoped_to_one_source() {
        let r = repo().await;
        let quiet = SourceId::new();
        let loud = SourceId::new();

        let mut a = opp(
            "Quiet src",
            "https://a.com/q",
            None,
            OpportunityStatus::Active,
        );
        a.source_id = quiet;
        let mut b = opp(
            "Loud src",
            "https://a.com/l",
            None,
            OpportunityStatus::Active,
        );
        b.source_id = loud;
        r.upsert_batch(&[a.clone(), b.clone()]).await.expect("seed");

        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(200)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&quiet, 90, Utc::now())
            .await
            .expect("run");
        assert_eq!(n, 1);
        assert_eq!(
            r.get(b.id).await.expect("still there").status,
            OpportunityStatus::Active,
            "another source's row was archived"
        );
    }

    /// Saving a listing is a statement that it should outlive the feed that
    /// found it, so `saved` survives absence the way `archived` does not.
    #[tokio::test]
    async fn a_saved_row_survives_absence() {
        let r = repo().await;
        let src = SourceId::new();
        let mut o = opp("Saved", "https://a.com/s", None, OpportunityStatus::Saved);
        o.source_id = src;
        r.upsert_batch(&[o.clone()]).await.expect("seed");

        sqlx::query("UPDATE opportunities SET last_seen_at = ?")
            .bind(wire_instant(Utc::now() - chrono::Duration::days(400)))
            .execute(r.pool())
            .await
            .expect("backdate");

        let n = r
            .archive_absent_at(&src, 90, Utc::now())
            .await
            .expect("run");
        assert_eq!(n, 0, "a saved row was retired by absence");
        assert_eq!(
            r.get(o.id).await.expect("still there").status,
            OpportunityStatus::Saved
        );
    }

    #[tokio::test]
    async fn expired_items_are_archived_and_leave_the_feed() {
        let r = repo().await;
        let past = opp(
            "Old",
            "https://a.com/old",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        let future = opp(
            "New",
            "https://a.com/new",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.upsert_batch(&[past.clone(), future.clone()])
            .await
            .expect("seed");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 1, "only the future item is live");
        assert_eq!(live[0].title, "New");

        let archived = r.get(past.id).await.expect("get archived");
        assert_eq!(archived.status, OpportunityStatus::Archived);
    }

    #[tokio::test]
    async fn undated_items_are_routed_to_the_review_queue_not_the_live_feed() {
        let r = repo().await;
        let undated = opp(
            "Mystery",
            "https://a.com/x",
            None,
            OpportunityStatus::Active,
        );
        r.upsert_batch(std::slice::from_ref(&undated))
            .await
            .expect("seed");

        assert!(r.live(Utc::now(), 50).await.expect("live").is_empty());

        // An undated item is not "in limbo": `queue_undated` parks it so the
        // review screen can list it, and PATCHing a date moves it back to live.
        r.queue_undated().await.expect("queue");
        assert_eq!(
            r.get(undated.id).await.expect("get").status,
            OpportunityStatus::NeedsDate
        );

        let needs = r.needs_date(50).await.expect("needs_date");
        assert_eq!(needs.len(), 1);
        assert_eq!(needs[0].id, undated.id);

        // Supplying a date promotes it back into the live feed.
        let mut dated = r.get(undated.id).await.expect("get");
        dated.deadline_at = Some(wire_instant(Utc::now() + chrono::Duration::days(7)));
        dated.status = OpportunityStatus::Active;
        r.update(&dated).await.expect("update");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 1, "a dated item returns to the feed");
        assert!(r.needs_date(50).await.expect("needs_date").is_empty());
    }

    #[tokio::test]
    async fn resyncing_updates_rather_than_duplicating() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );

        let first = r
            .upsert_batch(std::slice::from_ref(&o))
            .await
            .expect("first");
        assert_eq!(first.inserted, 1);
        assert_eq!(first.updated, 0);

        // Same canonical URL, richer data.
        o.title = "Event (renamed)".into();
        o.prize = Some("$10k".into());
        let second = r
            .upsert_batch(std::slice::from_ref(&o))
            .await
            .expect("second");
        assert_eq!(second.inserted, 0);
        assert_eq!(second.updated, 1);

        let back = r.get(o.id).await.expect("get");
        assert_eq!(back.title, "Event (renamed)");
        assert_eq!(back.prize.as_deref(), Some("$10k"));
    }

    #[tokio::test]
    async fn a_collector_cannot_resurrect_a_dismissed_item() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.insert(&o).await.expect("insert");

        o.status = OpportunityStatus::Dismissed;
        r.update(&o).await.expect("dismiss");

        // The next sync re-reports it as active.
        let mut refreshed = o.clone();
        refreshed.status = OpportunityStatus::Active;
        r.upsert_batch(&[refreshed]).await.expect("resync");

        let back = r.get(o.id).await.expect("get");
        assert_eq!(
            back.status,
            OpportunityStatus::Dismissed,
            "a collector must not undo a user decision"
        );
    }

    #[tokio::test]
    async fn a_later_sync_does_not_erase_a_known_deadline() {
        let r = repo().await;
        let dated = opp(
            "Event",
            "https://a.com/e",
            Some("2030-05-05T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.insert(&dated).await.expect("insert");

        // A source that no longer lists the date.
        let undated = opp("Event", "https://a.com/e", None, OpportunityStatus::Active);
        r.upsert_batch(&[undated]).await.expect("resync");

        let back = r.get(dated.id).await.expect("get");
        assert_eq!(
            back.deadline_at.as_deref(),
            Some("2030-05-05T00:00:00Z"),
            "COALESCE must keep the existing deadline"
        );
    }

    #[tokio::test]
    async fn list_paginates_with_a_keyset_cursor() {
        let r = repo().await;
        let mut batch = Vec::new();
        for i in 0..25 {
            batch.push(opp(
                &format!("Item {i:02}"),
                &format!("https://a.com/{i}"),
                Some(&format!("2030-01-{:02}T00:00:00Z", i + 1)),
                OpportunityStatus::Active,
            ));
        }
        r.upsert_batch(&batch).await.expect("seed");

        let filter = OpportunityFilter::default();
        let mut seen = Vec::new();
        let mut cursors = Vec::new();
        let mut cursor: Option<String> = None;
        // Bounded so a cursor bug cannot spin forever.
        for _ in 0..10 {
            let page = r.list(&filter, 10, cursor.as_deref()).await.expect("page");
            seen.extend(page.items.iter().map(|o| o.title.clone()));
            match page.next_cursor {
                Some(c) => {
                    // Each cursor must be new, or the pages are identical.
                    assert!(!cursors.contains(&c), "cursor repeated: {c}");
                    cursors.push(c.clone());
                    cursor = Some(c);
                }
                None => break,
            }
        }

        assert_eq!(seen.len(), 25, "every row exactly once, got {seen:?}");
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 25, "no duplicates across pages: {seen:?}");

        // And the pages must be in deadline order overall, which is what makes
        // the cursor sound.
        let deadlines: Vec<&str> = seen
            .iter()
            .map(|t| Box::leak(t.to_string().into_boxed_str()) as &str)
            .collect();
        assert!(
            deadlines.windows(2).all(|w| w[0] <= w[1]),
            "not sorted: {seen:?}"
        );
    }

    #[tokio::test]
    async fn an_undated_row_does_not_break_the_cursor() {
        // Undated rows sort after every dated row, so the cursor has to carry the
        // "is undated" component or paging across that boundary silently drops
        // the tail.
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "Dated",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "Dated2",
                "https://a.com/3",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");

        // A third row with no date, in the status the pipeline assigns.
        r.upsert_batch(&[opp(
            "Undated",
            "https://a.com/2",
            None,
            OpportunityStatus::NeedsDate,
        )])
        .await
        .expect("seed undated");

        let filter = OpportunityFilter {
            include_needs_date: Some(true),
            ..Default::default()
        };

        let mut seen = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..6 {
            let page = r.list(&filter, 1, cursor.as_deref()).await.expect("page");
            seen.extend(page.items.iter().map(|o| o.title.clone()));
            match page.next_cursor {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }

        assert_eq!(
            seen.len(),
            3,
            "paging one row at a time must reach every row: {seen:?}"
        );
        assert_eq!(seen.last().map(String::as_str), Some("Undated"));
    }

    #[tokio::test]
    async fn cursor_round_trips_both_groups() {
        let dated = Cursor {
            undated: false,
            sort_key: "2030-01-01T00:00:00Z".into(),
            undated_key: String::new(),
            id: "75c91555-8589-4cef-b899-7e719046ad1c".into(),
        };
        assert_eq!(Cursor::decode(&dated.encode()), Some(dated.clone()));

        let undated = Cursor {
            undated: true,
            sort_key: String::new(),
            undated_key: "2026-01-01".into(),
            id: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
        };
        assert_eq!(Cursor::decode(&undated.encode()), Some(undated.clone()));

        // The flag is decimal, so it cannot collide with a `true`/`false` written
        // by a future caller.
        assert!(dated.encode().starts_with('0'));
        assert!(undated.encode().starts_with('1'));
    }

    #[tokio::test]
    async fn a_cursor_that_names_no_undated_row_never_jumps_to_the_tail() {
        // Regression guard: admitting the undated tail from every dated cursor
        // would page past dated rows entirely.
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "D1",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "D2",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp("U", "https://a.com/u", None, OpportunityStatus::NeedsDate),
        ])
        .await
        .expect("seed");

        let filter = OpportunityFilter {
            include_needs_date: Some(true),
            ..Default::default()
        };

        let page1 = r.list(&filter, 1, None).await.expect("page1");
        assert_eq!(page1.items[0].title, "D1");
        let cursor = page1.next_cursor.clone().expect("cursor");

        let page2 = r.list(&filter, 1, Some(&cursor)).await.expect("page2");
        assert_eq!(
            page2.items[0].title, "D2",
            "the second page must be the next dated row, not the undated tail"
        );
    }

    #[tokio::test]
    async fn a_malformed_cursor_is_rejected_rather_than_silently_restarting() {
        let r = repo().await;
        let err = r
            .list(&OpportunityFilter::default(), 10, Some("garbage"))
            .await
            .expect_err("must reject");
        assert!(err.to_string().contains("cursor"), "{err}");
    }

    // ---- A3: seed/test rows must be invisible to every human-facing read ----
    //
    // Deliberately one helper and one sweep rather than a test per method: the
    // failure mode being guarded against is a query site added later without
    // the filter, and a sweep makes a new leak fail the test that already exists.

    /// Flags a stored row as QA or demo data, the way the migration does.
    async fn flag(r: &SqliteOpportunityRepo, title: &str, column: &str) {
        assert!(
            ["is_seed", "is_test"].contains(&column),
            "refusing to set an unknown flag column"
        );
        let sql = format!("UPDATE opportunities SET {column} = 1 WHERE title = ?");
        sqlx::query(&sql)
            .bind(title)
            .execute(&r.pool)
            .await
            .expect("flag row");
    }

    /// Three real rows and two that must never be seen, then every read path.
    async fn seed_mixed_rows(r: &SqliteOpportunityRepo) {
        let dated = |t: &str, d: &str| {
            opp(
                t,
                &format!("https://a.com/{t}"),
                Some(d),
                OpportunityStatus::Active,
            )
        };
        r.upsert_batch(&[
            dated("Real1", "2030-01-01T00:00:00Z"),
            dated("Real2", "2030-02-01T00:00:00Z"),
            dated("Real3", "2030-03-01T00:00:00Z"),
            dated("QaRow", "2030-04-01T00:00:00Z"),
            dated("SeedRow", "2030-05-01T00:00:00Z"),
            // Undated, so the needs-date and undated paths have something to see.
            opp(
                "QaUndated",
                "https://a.com/qa-undated",
                None,
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");
        flag(r, "QaRow", "is_test").await;
        flag(r, "QaUndated", "is_test").await;
        flag(r, "SeedRow", "is_seed").await;
    }

    fn assert_no_demo_rows(rows: &[Opportunity], what: &str) {
        for o in rows {
            assert!(
                !o.title.starts_with("Qa") && !o.title.starts_with("Seed"),
                "{what} leaked a non-user row: {}",
                o.title
            );
        }
    }

    #[tokio::test]
    async fn a3_the_main_feed_hides_seed_and_test_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list");
        assert_eq!(page.items.len(), 3, "only the three real rows");
        assert_no_demo_rows(&page.items, "list");

        let live = r.live(Utc::now(), 50).await.expect("live");
        assert_eq!(live.len(), 3, "live feed");

        assert_eq!(r.total().await.expect("total"), 3, "total badge");

        let counts = r.counts().await.expect("counts");
        let n: i64 = counts.iter().map(|(_, n)| n).sum();
        assert_eq!(n, 3, "status counts for /metrics");

        let deadlines = r.with_deadlines(50).await.expect("calendar");
        assert_eq!(deadlines.len(), 3, "calendar feed");
        assert_no_demo_rows(&deadlines, "with_deadlines");

        let closing = r
            .closing_soon(NaiveDate::from_ymd_opt(2029, 12, 25).unwrap(), 365)
            .await
            .expect("closing_soon");
        assert_eq!(closing.len(), 3, "closing-soon badge");
    }

    #[tokio::test]
    async fn a3_a_flagged_row_is_not_individually_fetchable() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let id = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list")
            .items
            .into_iter()
            .find(|o| o.title == "Real1")
            .expect("real row")
            .id;

        assert_eq!(
            r.get(id).await.expect("a real row must resolve").title,
            "Real1"
        );

        // A row hidden from every list must not be reachable by guessing its id,
        // or the filter is decoration rather than exclusion.
        let qa_id: String =
            sqlx::query_scalar("SELECT id FROM opportunities WHERE title = 'QaRow'")
                .fetch_one(&r.pool)
                .await
                .expect("qa id");
        let qa_id = OpportunityId::parse(&qa_id).expect("parse id");
        // `get` returns Result, so an absent row is an Err -- which is exactly
        // what the API layer turns into a 404.
        assert!(
            r.get(qa_id).await.is_err(),
            "a flagged row must 404 by id, not resolve on a known id"
        );
    }

    #[tokio::test]
    async fn a3_a_flagged_row_is_not_searchable() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // The QA title is a real word, so this fails if the filter is absent.
        let hits = r.search("QaRow", 20).await.expect("search");
        assert!(hits.is_empty(), "search must not surface QA rows: {hits:?}");

        let real = r.search("Real", 20).await.expect("search real");
        assert_eq!(real.len(), 3, "search still finds real rows");

        let paged = r.search_page("QaRow", 20).await.expect("search_page");
        assert!(paged.is_empty(), "paged search must not surface QA rows");
    }

    #[tokio::test]
    async fn a3_undated_and_needs_date_paths_hide_flagged_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        let undated = r.undated().await.expect("undated");
        assert!(
            !undated.iter().any(|o| o.title == "QaUndated"),
            "the undated sweep must not report a QA row"
        );

        r.queue_undated().await.expect("queue");
        let queued = r.needs_date(50).await.expect("needs_date");
        assert!(
            !queued.iter().any(|o| o.title == "QaUndated"),
            "a QA row must not sit in the user's review queue"
        );

        // It must not inflate the badge either.
        let flagged_needs_date: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM opportunities WHERE status = 'needs_date'")
                .fetch_one(&r.pool)
                .await
                .expect("raw count");
        assert_eq!(
            flagged_needs_date, 1,
            "the raw table does hold the QA row; only the query hides it"
        );
        assert_eq!(
            r.needs_date_count().await.expect("count"),
            0,
            "the review-queue badge counts real rows only"
        );
    }

    #[tokio::test]
    async fn a3_a_collector_sighting_clears_the_test_flag() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // The upsert matches on canonical_url, so the collector re-finding this
        // URL updates the QA row in place rather than inserting a second one.
        // If the flag were not cleared it would stay invisible forever.
        r.upsert_batch(&[opp(
            "QaRow",
            "https://a.com/QaRow",
            Some("2030-04-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("re-upsert");

        let rows: (i64, i64) =
            sqlx::query_as("SELECT is_test, is_seed FROM opportunities WHERE title = 'QaRow'")
                .fetch_one(&r.pool)
                .await
                .expect("row");
        assert_eq!(rows, (0, 0), "a genuine sighting promotes the row");

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("list");
        assert!(
            page.items.iter().any(|o| o.title == "QaRow"),
            "the promoted row is now visible"
        );
    }

    #[tokio::test]
    async fn a3_the_backup_export_still_contains_flagged_rows() {
        let r = repo().await;
        seed_mixed_rows(&r).await;

        // `all()` feeds the export, and a backup that silently drops rows is not a
        // backup. This is the one deliberate exception to the filter.
        let every = r.all(100).await.expect("all");
        assert_eq!(every.len(), 6, "export sees every stored row");
        assert!(
            every.iter().any(|o| o.title == "QaRow"),
            "the export must not lose flagged rows"
        );
    }

    #[tokio::test]
    async fn a3_default_rows_are_real_unless_flagged() {
        // The direction to be wrong in: an INSERT that does not name the column
        // must be treated as real data, never silently hidden.
        let r = repo().await;
        r.upsert_batch(&[opp(
            "Normal",
            "https://a.com/normal",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("insert");

        let flags: (i64, i64) =
            sqlx::query_as("SELECT is_seed, is_test FROM opportunities WHERE title = 'Normal'")
                .fetch_one(&r.pool)
                .await
                .expect("row");
        assert_eq!(flags, (0, 0), "a normal insert is real data");

        assert_eq!(
            r.list(&OpportunityFilter::default(), 50, None)
                .await
                .expect("list")
                .items
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn list_excludes_archived_by_default() {
        let r = repo().await;
        let mut a = opp(
            "Archived",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        a.status = OpportunityStatus::Archived;
        r.upsert_batch(&[
            a,
            opp(
                "Live",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
        ])
        .await
        .expect("seed");

        let page = r
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Live");
    }

    #[tokio::test]
    async fn filters_narrow_the_listing() {
        let r = repo().await;
        let mut remote = opp(
            "Remote",
            "https://a.com/r",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        remote.remote = true;
        let onsite = opp(
            "Onsite",
            "https://a.com/o",
            Some("2030-01-02T00:00:00Z"),
            OpportunityStatus::Active,
        );
        r.upsert_batch(&[remote, onsite]).await.expect("seed");

        let filter = OpportunityFilter {
            remote_only: Some(true),
            ..Default::default()
        };
        let page = r.list(&filter, 50, None).await.expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].title, "Remote");

        let filter = OpportunityFilter {
            r#type: Some(OpportunityType::Hackathon),
            ..Default::default()
        };
        assert!(r
            .list(&filter, 50, None)
            .await
            .expect("page")
            .items
            .is_empty());
    }

    #[tokio::test]
    async fn search_matches_titles_and_organizers() {
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "Rust Backend Intern",
                "https://a.com/1",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp_skills(
                "Marketing Intern",
                "https://a.com/2",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
                "Marketing",
            ),
        ])
        .await
        .expect("seed");

        let hits = r.search("rust", 10).await.expect("search");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].title, "Rust Backend Intern");

        // Searching by organizer works too.
        let by_org = r.search("acme", 10).await.expect("search");
        assert_eq!(by_org.len(), 2, "{by_org:?}");

        // Archived rows are not searchable: search is a browsing surface, and an
        // expired listing resurfacing in results is confusing.
        let mut archived = opp(
            "Rust Archived Role",
            "https://a.com/3",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Archived,
        );
        archived.status = OpportunityStatus::Archived;
        r.insert(&archived).await.expect("insert");
        assert!(r.search("archived", 10).await.expect("search").is_empty());
    }

    #[tokio::test]
    async fn fts_query_quotes_user_input() {
        // FTS5 operators in user input must not become syntax.
        assert_eq!(fts_query("rust"), "\"rust\"*");
        assert_eq!(fts_query("data science"), "\"data\" \"science\"*");
        assert_eq!(fts_query("C++"), "\"C++\"*");
        assert_eq!(fts_query("data OR science"), "\"data\" \"OR\" \"science\"*");
        assert_eq!(fts_query("*"), "\"\"");
        assert_eq!(fts_query("   "), "\"\"");
    }

    #[tokio::test]
    async fn search_survives_hostile_queries() {
        let r = repo().await;
        r.upsert_batch(&[opp(
            "C++ Systems Role",
            "https://a.com/1",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("seed");

        // Each of these is a syntax error if the input is not quoted.
        for q in ["C++", "\"unbalanced", "NEAR(a b)", "a AND", "^", "*()"] {
            let _ = r.search(q, 10).await.unwrap_or_else(|e| {
                panic!("search({q:?}) should not error: {e}");
            });
        }
    }

    #[tokio::test]
    async fn verified_ok_survives_a_resync_reporting_dead() {
        let r = repo().await;
        let mut o = opp(
            "Event",
            "https://a.com/e",
            Some("2030-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        );
        o.verified = Verified::Ok;
        r.insert(&o).await.expect("insert");

        let mut bad = o.clone();
        bad.verified = Verified::Dead;
        r.upsert_batch(&[bad]).await.expect("resync");

        assert_eq!(r.get(o.id).await.expect("get").verified, Verified::Ok);
    }

    #[tokio::test]
    async fn truth_checks_detect_inconsistent_rows() {
        let r = repo().await;
        // An expired row still marked active, as if archiving had not run.
        r.upsert_batch(&[opp(
            "Stale",
            "https://a.com/stale",
            Some("2020-01-01T00:00:00Z"),
            OpportunityStatus::Active,
        )])
        .await
        .expect("seed");

        let stale = r.expired_but_live(Utc::now()).await.expect("check");
        assert_eq!(stale.len(), 1, "the truth check must see the inconsistency");
    }

    #[tokio::test]
    async fn counts_group_by_status() {
        let r = repo().await;
        r.upsert_batch(&[
            opp(
                "A",
                "https://a.com/a",
                Some("2030-01-01T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp(
                "B",
                "https://a.com/b",
                Some("2030-01-02T00:00:00Z"),
                OpportunityStatus::Active,
            ),
            opp("C", "https://a.com/c", None, OpportunityStatus::NeedsDate),
        ])
        .await
        .expect("seed");

        let counts = r.counts().await.expect("counts");
        let active = counts
            .iter()
            .find(|(s, _)| *s == OpportunityStatus::Active)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        assert_eq!(active, 2);
    }

    /* ---------------------------------------------------- disabled sources */

    /// Seeds a `sources` row, because the sweep JOINs that table and the bug it
    /// fixes was a row surviving precisely because nothing consulted it.
    async fn seed_source(pool: &sqlx::SqlitePool, name: &str, enabled: bool) -> SourceId {
        let id = SourceId::new();
        sqlx::query(
            "INSERT INTO sources (id, type, name, enabled, schedule, config,
                                  created_at, updated_at)
             VALUES (?, 'scrape', ?, ?, '0 0 * * *', '{}', ?, ?)",
        )
        .bind(id.0.to_string())
        .bind(name)
        .bind(i64::from(enabled))
        .bind(wire_instant(Utc::now()))
        .bind(wire_instant(Utc::now()))
        .execute(pool)
        .await
        .expect("seed source");
        id
    }

    /// THE regression test. This is the defect that shipped: a source disabled,
    /// its rows still in the feed. Measured at 6 of 198 rows from Ashby boards,
    /// a source that had been off the whole time.
    #[tokio::test]
    async fn rows_from_a_disabled_source_leave_the_feed_and_stay_in_history() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let off = seed_source(&pool, "Ashby boards", false).await;
        let on = seed_source(&pool, "SimplifyJobs", true).await;

        // A future deadline, because `live()` is not a status filter: an UNDATED
        // row is moved to `needs_date` by `queue_undated` and is not in the feed
        // for a different reason entirely. A test row with no date would have
        // passed for the wrong one.
        let future = (Utc::now() + chrono::Duration::days(14)).to_rfc3339();
        let mut from_off = opp(
            "stale listing",
            "https://ashby.co/x",
            Some(&future),
            OpportunityStatus::Active,
        );
        from_off.source_id = off;
        let mut from_on = opp(
            "live listing",
            "https://simplifyjobs.com/y",
            Some(&future),
            OpportunityStatus::Active,
        );
        from_on.source_id = on;
        repo.upsert_batch(&[from_off, from_on])
            .await
            .expect("insert");

        let archived = repo
            .archive_for_disabled_sources(Utc::now())
            .await
            .expect("sweep");
        assert_eq!(archived, 1, "exactly the disabled source's row is archived");

        // Hidden from the feed...
        let live = repo.live(Utc::now(), 100).await.expect("live");
        assert_eq!(live.len(), 1, "only the enabled source's row survives");
        assert_eq!(live[0].title, "live listing");

        // ...and KEPT, which is the half "archived" means and "deleted" does not.
        let all = repo.all(100).await.expect("all");
        assert_eq!(
            all.len(),
            2,
            "archiving must not delete: history keeps the row"
        );
        let archived_row = all
            .iter()
            .find(|o| o.title == "stale listing")
            .expect("the archived row is still readable");
        assert_eq!(archived_row.status, OpportunityStatus::Archived);
    }

    /// A `needs_date` row from an off source is archived too. This is the case
    /// the first version missed, and it is the one that was still visible in the
    /// feed after the fix shipped: 5 of Ashby's 6 rows went, and the 6th sat
    /// there because it was waiting for a date that could never arrive.
    #[tokio::test]
    async fn a_needs_date_row_from_a_disabled_source_is_archived_too() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp(
            "undated",
            "https://d.example/z",
            None,
            OpportunityStatus::NeedsDate,
        );
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            1,
            "a needs_date row from a disabled source is unreachable, so it is archived"
        );
        assert_eq!(
            repo.all(100).await.unwrap()[0].status,
            OpportunityStatus::Archived
        );
    }

    /// Idempotent, because it runs on every read. A second pass must be a no-op
    /// rather than reporting rows forever.
    #[tokio::test]
    async fn the_disabled_source_sweep_is_idempotent() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp("x", "https://a.example/x", None, OpportunityStatus::Active);
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            1
        );
        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            0,
            "a second sweep must archive nothing"
        );
        assert_eq!(
            repo.all(100).await.unwrap().len(),
            1,
            "and still not delete"
        );
    }

    /// A reader's own decision outranks ours. `saved` survives its source being
    /// switched off, exactly as it survives expiry in `archive_absent_at`:
    /// saving a listing is a statement that it should outlive the feed.
    #[tokio::test]
    async fn a_saved_row_outlives_its_source_being_disabled() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let off = seed_source(&pool, "off", false).await;
        let mut r = opp(
            "kept",
            "https://b.example/k",
            None,
            OpportunityStatus::Saved,
        );
        r.source_id = off;
        repo.upsert_batch(&[r]).await.expect("insert");

        assert_eq!(
            repo.archive_for_disabled_sources(Utc::now()).await.unwrap(),
            0
        );
        assert_eq!(
            repo.all(100).await.unwrap()[0].status,
            OpportunityStatus::Saved
        );
    }

    /// The AUTO-disable path must be covered too, not just a person patching
    /// `enabled`. The sweep is a JOIN rather than a hook precisely so both paths
    /// are covered; this asserts the property that makes that true.
    #[tokio::test]
    async fn auto_disabling_a_source_also_hides_its_rows() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let id = seed_source(&pool, "flaky", true).await;
        let future = (Utc::now() + chrono::Duration::days(14)).to_rfc3339();
        let mut r = opp(
            "y",
            "https://c.example/y",
            Some(&future),
            OpportunityStatus::Active,
        );
        r.source_id = id;
        repo.upsert_batch(&[r]).await.expect("insert");

        // Asserted through `live_page`, not `live`, because `live_page` is the
        // path the API serves and the one that runs the sweeps. `live()` is a
        // raw status query and deliberately does not -- which is exactly why
        // this test goes through the page: "is the feed correct" is a question
        // about `live_page`, and asking `live()` would have asserted something
        // weaker while looking stronger.
        async fn page_len(repo: &SqliteOpportunityRepo) -> usize {
            repo.live_page(Default::default(), 10, None, Utc::now())
                .await
                .expect("page")
                .items
                .len()
        }

        assert_eq!(
            page_len(&repo).await,
            1,
            "the row is live while the source is on"
        );

        // The auto-disable writes `enabled = 0` directly -- it never goes near
        // the patch path a person uses, which is the case a hook would miss.
        sqlx::query("UPDATE sources SET enabled = 0 WHERE id = ?")
            .bind(id.0.to_string())
            .execute(&pool)
            .await
            .expect("auto-disable");

        assert_eq!(
            page_len(&repo).await,
            0,
            "and hidden once the source is off"
        );
    }

    /// THE property the brief asks for: the three tab counts sum to the total.
    ///
    /// Not arithmetic on a struct — an assertion that the SQL partition is
    /// actually a partition, over rows chosen to break it if it were not: one
    /// remote-in-India row (which must be `remote`, not `india`), one Indian
    /// city, one US city, one with nothing at all, and one row that belongs to a
    /// DISABLED source (which the sweep must have removed before counting).
    #[tokio::test]
    async fn the_bucket_counts_sum_to_the_total() {
        let pool = open_in_memory().await.expect("in-memory db");
        let repo = SqliteOpportunityRepo::new(pool.clone());
        let on = seed_source(&pool, "on", true).await;
        let off = seed_source(&pool, "off", false).await;
        let future = (Utc::now() + chrono::Duration::days(20)).to_rfc3339();

        let mut rows = Vec::new();
        let mut push = |title: &str,
                        url: &str,
                        remote: bool,
                        loc: Option<&str>,
                        country: Option<&str>,
                        sid: &SourceId| {
            let mut r = opp(title, url, Some(&future), OpportunityStatus::Active);
            r.remote = remote;
            r.location = loc.map(str::to_string);
            r.country = country.map(str::to_string);
            r.source_id = *sid;
            rows.push(r);
        };
        push(
            "remote in india",
            "https://a.example/1",
            true,
            Some("Bangalore"),
            Some("IN"),
            &on,
        );
        push(
            "plain india",
            "https://a.example/2",
            false,
            Some("Delhi"),
            None,
            &on,
        );
        push(
            "us",
            "https://a.example/3",
            false,
            Some("San Jose, CA"),
            None,
            &on,
        );
        push(
            "says nothing",
            "https://a.example/4",
            false,
            None,
            None,
            &on,
        );
        push(
            "from a disabled source",
            "https://a.example/5",
            false,
            Some("London, UK"),
            None,
            &off,
        );
        repo.upsert_batch(&rows).await.expect("insert");

        let c = repo.feed_counts(Utc::now()).await.expect("counts");

        assert_eq!(
            c.remote, 1,
            "remote beats india for a Bangalore remote role"
        );
        assert_eq!(c.india, 1, "Delhi");
        // San Jose, PLUS the row that says nothing. Two, not one: the second is
        // the documented lossy line of the rule, and it is here so a future
        // change that quietly drops unknown locations has something to fail on.
        assert_eq!(c.international, 2);
        assert_eq!(
            c.all,
            c.india + c.remote + c.international,
            "the three tab counts must sum to the total"
        );
        assert_eq!(
            c.all, 4,
            "and the disabled source's row must not be counted"
        );
        assert_eq!(c.by_type.iter().map(|(_, n)| n).sum::<u32>(), 4);
        assert_eq!(c.by_source.len(), 1, "only the enabled source appears");
        assert_eq!(c.enabled_sources, 1);
    }
}

#[cfg(test)]
mod export_tests {
    use super::*;
    use career_os_core::enums::{OpportunityStatus, OpportunityType, Verified};
    use career_os_core::ids::{OpportunityId, SourceId};

    fn row(title: &str, status: OpportunityStatus) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: format!("https://acme.test/{}", slug(title)),
            canonical_url: format!("https://acme.test/{}", slug(title)),
            deadline_at: Some("2030-01-01T00:00:00Z".into()),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec!["Rust".into()],
            source_id: SourceId::new(),
            external_id: None,
            status,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-10-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-01T00:00:00Z".into(),
            raw: None,
        }
    }

    fn slug(title: &str) -> String {
        title.replace(' ', "-")
    }

    /// The export must include every status.
    ///
    /// Routing it through `live` or `search` would silently drop archived, saved and
    /// dismissed rows, and a backup that quietly loses rows is worse than no backup:
    /// the user would not find out until they needed the data.
    #[tokio::test]
    async fn the_export_returns_every_status() {
        let pool = crate::pool::open("sqlite::memory:", 1).await.expect("pool");
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let rows: Vec<Opportunity> = [
            ("active one", OpportunityStatus::Active),
            ("archived one", OpportunityStatus::Archived),
            ("saved one", OpportunityStatus::Saved),
            ("dismissed one", OpportunityStatus::Dismissed),
            ("applied one", OpportunityStatus::Applied),
        ]
        .into_iter()
        .map(|(t, s)| row(t, s))
        .collect();

        repo.upsert_batch(&rows).await.expect("insert");

        let all = repo.all(100).await.expect("all");
        assert_eq!(all.len(), 5, "every row must be exported, got {all:#?}");

        // And confirm the status-filtered query would have dropped most of them,
        // which is the mistake this test exists to prevent.
        let live = repo.live(chrono::Utc::now(), 100).await.expect("live");
        assert!(
            live.len() < all.len(),
            "live() is status-filtered by design: {} of {}",
            live.len(),
            all.len()
        );
    }

    /// An empty table exports as an empty list, not an error.
    #[tokio::test]
    async fn the_export_of_an_empty_table_is_empty_not_an_error() {
        let pool = crate::pool::open("sqlite::memory:", 1).await.expect("pool");
        let all = SqliteOpportunityRepo::new(pool)
            .all(100)
            .await
            .expect("all");
        assert!(all.is_empty());
    }
}

#[cfg(test)]
mod undated_feed_tests {
    use super::*;
    use crate::pool::open;

    /// Self-contained on purpose: the existing helper module builds rows against
    /// a source that is not seeded, which is the very distinction these tests are
    /// about.
    /// Returns the pool and a source id.
    ///
    /// Source ids are UUIDs in this schema, so the test uses one rather than the
    /// type name -- `SourceId` refuses to parse "scrape", which is the schema
    /// doing its job rather than a test problem.
    async fn pool_with_source(kind: &str) -> (SqlitePool, String) {
        let pool = open("sqlite::memory:", 1).await.expect("pool");
        let id = "11111111-1111-4111-8111-111111111111";
        sqlx::query(
            "INSERT INTO sources (id, type, name, enabled, schedule, config, created_at, updated_at)
             VALUES (?, ?, ?, 1, '0 * * * *', '{}', '2026-01-01', '2026-01-01')",
        )
        .bind(id)
        .bind(kind.to_string())
        .bind(format!("Source {kind}"))
        .execute(&pool)
        .await
        .expect("seed source");
        (pool, id.to_string())
    }

    fn row(title: &str, url: &str, source: &str) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Internship,
            title: title.into(),
            organizer: "Acme".into(),
            url: url.into(),
            canonical_url: url.into(),
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            source_id: SourceId(source.parse().expect("uuid source id")),
            external_id: None,
            status: OpportunityStatus::Active,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-01-01T00:00:00Z".into(),
            last_seen_at: "2026-01-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            raw: None,
        }
    }

    /// Undated rows a CONNECTOR fetched belong in the feed.
    ///
    /// This is the property the change rests on. SimplifyJobs publishes open
    /// listings and not one carries a deadline, so a feed that requires a
    /// deadline can only ever contain rows a human typed in -- which is exactly
    /// what the feed showed before.
    #[tokio::test]
    async fn undated_rows_from_a_connector_are_in_the_feed() {
        let (pool, sid) = pool_with_source("scrape").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());
        repo.upsert_batch(&[row("Undated connector", "https://e.test/a", &sid)])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        assert!(
            page.items.iter().any(|o| o.title == "Undated connector"),
            "an undated row from a connector is missing from the feed"
        );
    }

    /// An undated row the READER added stays out.
    ///
    /// It belongs in the needs-a-date panel, which is where a date gets given.
    /// It is a different thing from a listing a source found, and merging them
    /// would put a reader's own note into a feed of other people's listings.
    #[tokio::test]
    async fn an_undated_row_the_reader_added_stays_out_of_the_feed() {
        let (pool, sid) = pool_with_source("import").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());
        repo.upsert_batch(&[row("Undated manual", "https://e.test/b", &sid)])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        assert!(
            !page.items.iter().any(|o| o.title == "Undated manual"),
            "a hand-added undated row leaked into the live feed"
        );
    }

    /// Dated first by deadline, then undated newest-first.
    #[tokio::test]
    async fn the_feed_sorts_dated_before_undated_and_undated_newest_first() {
        let (pool, sid) = pool_with_source("scrape").await;
        let repo = SqliteOpportunityRepo::new(pool.clone());

        let mut far = row("Dated far", "https://e.test/c", &sid);
        far.deadline_at = Some("2030-06-01T00:00:00Z".into());
        let mut near = row("Dated near", "https://e.test/d", &sid);
        near.deadline_at = Some("2026-11-01T00:00:00Z".into());
        let mut undated_old = row("Undated old", "https://e.test/e", &sid);
        undated_old.posted_at = Some("2026-01-01".into());
        let mut undated_new = row("Undated new", "https://e.test/f", &sid);
        undated_new.posted_at = Some("2026-10-01".into());

        repo.upsert_batch(&[far, near, undated_old, undated_new])
            .await
            .unwrap();

        let page = repo
            .list(&OpportunityFilter::default(), 50, None)
            .await
            .unwrap();
        let order: Vec<&str> = page.items.iter().map(|o| o.title.as_str()).collect();
        let pos = |t: &str| order.iter().position(|x| *x == t).expect("in the feed");
        assert!(pos("Dated near") < pos("Dated far"), "dated: soonest first");
        assert!(
            pos("Dated far") < pos("Undated new"),
            "dated rows come before undated ones: {order:?}"
        );
        assert!(
            pos("Undated new") < pos("Undated old"),
            "the undated tail is newest first: {order:?}"
        );
    }
}

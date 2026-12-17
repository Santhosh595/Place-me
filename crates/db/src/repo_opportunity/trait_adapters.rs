//! Trait adapters (`OpportunityRepo`, `UpsertSink`) for
//! `SqliteOpportunityRepo`, moved verbatim from the former single file.

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};

use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::{Opportunity, OpportunityFilter, Page};
use place_me_core::traits::OpportunityRepo;

use crate::error::{DbError, Result};
use crate::row::*;

use super::shared::{cursor_for, escape_like, map_opportunity, Cursor, COLUMNS, REAL_ONLY};
use super::SqliteOpportunityRepo;

use place_me_core as core;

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
            // tab's number and the rows under it cannot disagree. Home is
            // the reader's chosen region, resolved once for this query.
            let region = super::shared::home_region(&self.pool).await;
            where_parts.push(format!(
                "{} = '{}'",
                place_me_core::location::bucket_predicate_sql_for(
                    region, "remote", "country", "location"
                ),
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

//! Extracted verbatim from `repo_opportunity.rs` (same impl block, split
//! only for navigability; behaviour unchanged).

use chrono::{DateTime, Utc};
use sqlx::Row;

use place_me_core::enums::*;
use place_me_core::ids::*;
use place_me_core::models::Opportunity;

use crate::error::{DbError, Result};
use crate::row::*;

use super::shared::{map_opportunity, COLUMNS, REAL_ONLY};
use super::types::UpsertOutcome;
use super::SqliteOpportunityRepo;

impl SqliteOpportunityRepo {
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

    /// Applies a status and/or score change (F-32).
    pub async fn patch(
        &self,
        id: OpportunityId,
        status: Option<OpportunityStatus>,
        score: Option<f64>,
        deadline_at: Option<String>,
    ) -> Result<Opportunity> {
        if let Some(v) = score {
            place_me_core::validate::score("opportunity", v)
                .map_err(|e| DbError::Query(e.to_string()))?;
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

        place_me_core::traits::OpportunityRepo::get(self, id)
            .await
            .map_err(DbError::from)
    }

    /// Reads one row by id.
    pub async fn get_one(&self, id: OpportunityId) -> Result<Opportunity> {
        place_me_core::traits::OpportunityRepo::get(self, id)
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

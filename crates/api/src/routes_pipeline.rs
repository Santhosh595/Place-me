//! `GET /api/pipeline/sources` — the Pipeline screen's data source.
//!
//! Every field here is derived from stored state rather than from a connector being
//! reachable *right now*, because the screen must agree with what the database
//! actually recorded. Concretely:
//!
//! - `health` comes from the source row, which `record_run` transitions on every run.
//! - `lastOkAt` is `last_success_at`, which is written **only** when a run actually
//!   succeeded. It is never set by a run that merely completed, so a source that has
//!   been failing since install shows `null` rather than "a while ago".
//! - `collected` is a real `COUNT(*)` over rows carrying that `source_id`. It counts
//!   what was written, so a connector that fetches 40 rows but writes 0 (every one a
//!   duplicate) reports 0 new material honestly instead of reporting 40.
//! - `nextRunAt` is the real next fire time computed from the source's own cron
//!   expression. It is `null` for a disabled source, because a disabled source has
//!   no next run — showing a time would imply work that will never happen.
//!
//! The counters at the top of the response are computed from these same rows rather
//! than counted separately, because two independent counts of one thing eventually
//! disagree, and then the UI shows numbers that contradict the list beneath it.

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Serialize;

use career_os_core::error::Error;
use career_os_core::models::Source;

use career_os_db::repo_ops::SqliteSourceRepo;

use crate::error::ApiError;
use crate::state::AppState;

/// One source's row on the Pipeline screen.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSource {
    /// Internal identifier. Identity only — the UI shows `name`, never this.
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub enabled: bool,
    /// The cron expression exactly as stored, so the screen shows what will actually
    /// be scheduled rather than a prettified version of it.
    pub schedule: String,
    /// `ok` | `stale` | `degraded` | `failing` | `disabled`.
    pub health: String,
    /// True only when a run has ever succeeded. Distinct from `health == "ok"`: a
    /// source can be healthy right now and still have no history on a fresh install.
    pub has_data: bool,
    pub last_run_at: Option<String>,
    /// True last success. `null` until one succeeds, and never advanced by a failure.
    pub last_ok_at: Option<String>,
    /// The stored error text from the most recent failed run, if any.
    pub last_error: Option<String>,
    pub consecutive_failures: i64,
    /// Rows in the database that carry this source's id.
    pub collected: i64,
    /// Next scheduled run, computed from `schedule`. `null` when disabled.
    pub next_run_at: Option<String>,
}

/// The counters shown above the list.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineCounters {
    /// Every row in the sources table.
    pub total: usize,
    /// Enabled sources. A source auto-disabled after repeated failures still counts as
    /// failing, not as enabled — otherwise the number hides the outage.
    pub enabled: usize,
    /// Sources whose health is `failing`.
    pub failing: usize,
    /// Sum of `collected` across all sources.
    pub collected: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineSourcesResponse {
    pub sources: Vec<PipelineSource>,
    pub counters: PipelineCounters,
}

pub async fn pipeline_sources(
    State(state): State<AppState>,
) -> Result<Json<PipelineSourcesResponse>, ApiError> {
    let sources = SqliteSourceRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    // One grouped query for every source at once. Doing this per source would be N
    // round trips against SQLite, which serialises writers.
    let counts: std::collections::HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>(
        "SELECT source_id, COUNT(*) FROM opportunities \
         WHERE source_id IS NOT NULL AND source_id != '' GROUP BY source_id",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::from(Error::Internal(e.to_string())))?
    .into_iter()
    .collect();

    let now = Utc::now();
    let rows: Vec<PipelineSource> = sources
        .into_iter()
        .map(|s| {
            let key = s.id.0.to_string();
            pipeline_source(s, counts.get(&key).copied().unwrap_or(0), now)
        })
        .collect();

    // Computed from `rows`, so the header can never contradict the list below it.
    let counters = PipelineCounters {
        total: rows.len(),
        enabled: rows.iter().filter(|r| r.enabled).count(),
        failing: rows.iter().filter(|r| r.health == "failing").count(),
        collected: rows.iter().map(|r| r.collected).sum(),
    };

    Ok(Json(PipelineSourcesResponse {
        sources: rows,
        counters,
    }))
}

fn pipeline_source(s: Source, collected: i64, now: DateTime<Utc>) -> PipelineSource {
    // A disabled source has no next run. Returning a timestamp anyway is how a UI
    // ends up promising a sync that will never fire.
    let next_run_at = if s.enabled {
        career_os_core::cron::next_after(&s.schedule, now).map(|t| t.to_rfc3339())
    } else {
        None
    };

    PipelineSource {
        id: s.id.0.to_string(),
        name: s.name.clone(),
        r#type: s.r#type.as_str().to_string(),
        enabled: s.enabled,
        schedule: s.schedule.clone(),
        health: s.health.as_str().to_string(),
        has_data: s.last_success_at.is_some(),
        last_run_at: s.last_run_at.clone(),
        last_ok_at: s.last_success_at.clone(),
        last_error: s.last_error.clone(),
        consecutive_failures: s.consecutive_failures,
        collected,
        next_run_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(
        enabled: bool,
        schedule: &str,
        ok: Option<&str>,
        err: Option<&str>,
        fails: i64,
    ) -> Source {
        Source {
            id: career_os_core::ids::SourceId::new(),
            r#type: career_os_core::enums::SourceType::Scrape,
            name: "s".into(),
            enabled,
            schedule: schedule.into(),
            config: serde_json::json!({}),
            last_run_at: Some("2026-10-05T00:00:00Z".into()),
            last_success_at: ok.map(str::to_string),
            last_error: err.map(str::to_string),
            consecutive_failures: fails,
            health: career_os_core::enums::SourceHealth::Ok,
        }
    }

    #[test]
    fn a_disabled_source_reports_no_next_run() {
        let row = pipeline_source(
            source(false, "0 */6 * * *", Some("2026-10-05T00:00:00Z"), None, 0),
            5,
            Utc::now(),
        );
        assert!(
            row.next_run_at.is_none(),
            "a disabled source has no next run"
        );
        assert_eq!(row.collected, 5);
    }

    #[test]
    fn an_enabled_source_gets_a_real_next_run_from_its_own_cron() {
        let now = Utc::now();
        let row = pipeline_source(
            source(true, "*/30 * * * *", Some("2026-10-05T00:00:00Z"), None, 0),
            0,
            now,
        );
        let next: DateTime<Utc> = row.next_run_at.as_deref().unwrap().parse().unwrap();
        assert!(next > now, "next run must be in the future");
        // Half-hourly schedule, so the next fire is at most 30 minutes away.
        assert!(next <= now + chrono::Duration::minutes(31), "got {next}");
    }

    #[test]
    fn a_source_that_has_never_succeeded_reports_no_last_ok() {
        // The distinction that matters: "ran" and "worked" are not the same thing.
        let row = pipeline_source(
            source(true, "0 */6 * * *", None, Some("rate limited"), 3),
            0,
            Utc::now(),
        );
        assert!(
            row.last_ok_at.is_none(),
            "a failure must not advance last-OK"
        );
        assert!(!row.has_data);
        assert_eq!(row.last_error.as_deref(), Some("rate limited"));
        assert_eq!(row.consecutive_failures, 3);
    }

    #[test]
    fn an_unparseable_schedule_yields_no_next_run_instead_of_panicking() {
        let row = pipeline_source(source(true, "not a cron", None, None, 0), 0, Utc::now());
        assert!(row.next_run_at.is_none());
    }
}

//! Activity repository, streaks, heatmap and reports (F-50, F-51, F-52, F-53).
//!
//! Streaks are **derived** from the activity rows rather than stored. A stored
//! streak has to be updated on every activity write and drifts the moment a day
//! is missed or a clock is wrong; deriving it makes the number correct by
//! construction at the cost of a cheap scan over one small table.

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use sqlx::{Row, SqlitePool};

use career_os_core as core;
use career_os_core::enums::*;
use career_os_core::ids::*;
use career_os_core::models::{Activity, Goal, RepoCacheEntry, StreakStatus};
use career_os_core::streak::{compute_combined_streak, compute_streak, Streak};
use career_os_core::traits::ActivityRepo;

use crate::error::Result;
use crate::row::*;

/// SQLite implementation of [`ActivityRepo`].
#[derive(Debug, Clone)]
pub struct SqliteActivityRepo {
    pool: SqlitePool,
}

impl SqliteActivityRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Records a *demo* activity row, flagged `is_seed = 1` (A5).
    ///
    /// Separate from [`record`] rather than a flag on it, because the difference
    /// is not a detail: a collector writing today's real count must land on
    /// `is_seed = 0`, and an optional `is_seed` argument invites a caller to pass
    /// the wrong one. `seed-demo` used to call `record`, so on a fresh database it
    /// produced 42 activity rows the dashboard reported as the user's productivity
    /// -- with every source disabled and `last_success_at` null.
    pub async fn record_demo(
        &self,
        source: ActivitySource,
        date: NaiveDate,
        count: i64,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO activity (id, source, date, count, details, is_seed)
             VALUES (?1, ?2, ?3, ?4, NULL, 1)
             ON CONFLICT (source, date) DO UPDATE SET count = excluded.count, is_seed = 1",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(source.as_str())
        .bind(wire_date(date))
        .bind(count)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Records activity for one day.
    ///
    /// `ON CONFLICT (source, date) DO UPDATE SET count = excluded.count` rather
    /// than an increment: a collector that runs twice must *correct* the count,
    /// and an increment would double-count the day and corrupt the streak.
    pub async fn record(&self, source: ActivitySource, date: NaiveDate, count: i64) -> Result<()> {
        sqlx::query(
            "INSERT INTO activity (id, source, date, count, details)
             VALUES (?, ?, ?, ?, NULL)
             ON CONFLICT (source, date) DO UPDATE SET count = excluded.count",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(source.as_str())
        .bind(wire_date(date))
        .bind(count)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Records activity with a detail payload.
    pub async fn record_with_details(
        &self,
        source: ActivitySource,
        date: NaiveDate,
        count: i64,
        details: Option<&serde_json::Value>,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO activity (id, source, date, count, details)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (source, date) DO UPDATE SET
                 count = excluded.count, details = excluded.details",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(source.as_str())
        .bind(wire_date(date))
        .bind(count)
        .bind(details.map(encode_json))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Adds `by` to one day's count for a source and returns the new total.
    ///
    /// Unlike [`record`], this is for human actions (a manual check-in or a
    /// completed mission), where two actions on the same day are two units, not
    /// two attempts to report the same measurement. Clamped at one because a
    /// zero or negative increment would let a caller quietly erase a day.
    pub async fn increment(&self, source: ActivitySource, date: NaiveDate, by: i64) -> Result<i64> {
        let by = by.max(1);
        let total: i64 = sqlx::query_scalar(
            "INSERT INTO activity (id, source, date, count, details)
             VALUES (?, ?, ?, ?, NULL)
             ON CONFLICT (source, date) DO UPDATE SET
                 count = activity.count + excluded.count,
                 is_seed = 0,
                 is_test = 0
             RETURNING count",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(source.as_str())
        .bind(wire_date(date))
        .bind(by)
        .fetch_one(&self.pool)
        .await?;
        Ok(total)
    }

    /// Every activity row on or after `since`, oldest first.
    pub async fn list_since(&self, since: NaiveDate) -> Result<Vec<Activity>> {
        let rows = sqlx::query(
            "SELECT id, source, date, count, details FROM activity
             WHERE date >= ? AND is_seed = 0 AND is_test = 0 ORDER BY date ASC, source ASC",
        )
        .bind(wire_date(since))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(map_activity).collect()
    }

    /// Days with at least one unit of activity.
    ///
    /// `count > 0` is the filter: a connector that reports "0 problems solved
    /// today" is not an active day, and counting it would let an empty day keep
    /// a streak alive forever.
    pub async fn active_days(
        &self,
        source: Option<ActivitySource>,
    ) -> Result<Vec<(ActivitySource, NaiveDate)>> {
        let (sql, params): (String, Vec<String>) = match source {
            Some(s) => (
                "SELECT source, date FROM activity WHERE source = ? AND count > 0 AND is_seed = 0 AND is_test = 0".to_string(),
                vec![s.as_str().to_string()],
            ),
            None => (
                "SELECT source, date FROM activity WHERE count > 0 AND is_seed = 0 AND is_test = 0".to_string(),
                vec![],
            ),
        };

        let mut q = sqlx::query(&sql);
        for p in &params {
            q = q.bind(p);
        }
        let rows = q.fetch_all(&self.pool).await?;

        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let raw = string(&r, "source");
            let s = decode("activity", "source", &raw, ActivitySource::parse)?;
            let d = date(&r, "activity", "date")?;
            out.push((s, d));
        }
        Ok(out)
    }

    /// Streaks for one source, or for every source when `source` is `None`.
    ///
    /// `today` must already be in the user's timezone: an event at 02:00 IST is
    /// the previous day in UTC, and getting this wrong is how a streak disagrees
    /// with its own heatmap.
    pub async fn streaks(
        &self,
        source: Option<ActivitySource>,
        today: NaiveDate,
    ) -> Result<Vec<StreakStatus>> {
        let sources: Vec<ActivitySource> = match source {
            Some(s) => vec![s],
            None => ActivitySource::ALL.to_vec(),
        };

        let mut out = Vec::with_capacity(sources.len());
        for s in sources {
            let days: Vec<NaiveDate> = self
                .active_days(Some(s))
                .await?
                .into_iter()
                .map(|(_, d)| d)
                .collect();
            let st = compute_streak(&days, today);
            out.push(streak_status(s, st));
        }
        Ok(out)
    }

    /// The "any source" streak the dashboard headline uses.
    pub async fn combined_streak(&self, today: NaiveDate) -> Result<Streak> {
        let mut per_source = Vec::new();
        for s in ActivitySource::ALL {
            let days: Vec<NaiveDate> = self
                .active_days(Some(s))
                .await?
                .into_iter()
                .map(|(_, d)| d)
                .collect();
            if !days.is_empty() {
                per_source.push(days);
            }
        }
        Ok(compute_combined_streak(&per_source, today))
    }

    /// Heatmap data for `GET /progress/heatmap?range=365d` (F-51).
    ///
    /// Merged across sources: one entry per day carrying the total and a
    /// per-source breakdown, because the frontend draws a single grid.
    pub async fn heatmap(&self, from: NaiveDate, to: NaiveDate) -> Result<Heatmap> {
        let rows = sqlx::query(
            "SELECT source, date, count FROM activity
             WHERE date >= ? AND date <= ? AND count > 0 AND is_seed = 0 AND is_test = 0
             ORDER BY date ASC",
        )
        .bind(wire_date(from))
        .bind(wire_date(to))
        .fetch_all(&self.pool)
        .await?;

        let mut days: Vec<HeatmapDay> = Vec::new();
        for r in rows {
            let raw = string(&r, "source");
            let s = decode("activity", "source", &raw, ActivitySource::parse)?;
            let d = date(&r, "activity", "date")?;
            let count = int(&r, "count");

            match days.iter_mut().find(|x| x.date == wire_date(d)) {
                Some(existing) => {
                    existing.total += count;
                    existing.per_source.push((s, count));
                }
                None => days.push(HeatmapDay {
                    date: wire_date(d),
                    total: count,
                    per_source: vec![(s, count)],
                }),
            }
        }

        // The frontend's heatmap needs the zero days too: it renders a fixed grid
        // and treats a missing day as an error otherwise.
        let span = (to - from).num_days().max(0);
        let mut all = Vec::with_capacity(span as usize + 1);
        let mut cursor = from;
        while cursor <= to {
            let key = wire_date(cursor);
            match days.iter().find(|d| d.date == key) {
                Some(d) => all.push(d.clone()),
                None => all.push(HeatmapDay {
                    date: key,
                    total: 0,
                    per_source: Vec::new(),
                }),
            }
            cursor += Duration::days(1);
        }

        Ok(Heatmap {
            from: wire_date(from),
            to: wire_date(to),
            active_days: all.iter().filter(|d| d.total > 0).count() as i64,
            days: all,
        })
    }

    /// Totals for the weekly and monthly report (F-52).
    pub async fn totals_between(&self, from: NaiveDate, to: NaiveDate) -> Result<PeriodTotals> {
        let rows = sqlx::query(
            "SELECT source, COUNT(*) AS active_days, COALESCE(SUM(count), 0) AS total
               FROM activity
              WHERE date >= ? AND date <= ? AND count > 0 AND is_seed = 0 AND is_test = 0
              GROUP BY source",
        )
        .bind(wire_date(from))
        .bind(wire_date(to))
        .fetch_all(&self.pool)
        .await?;

        let mut by_source = Vec::new();
        let mut total = 0i64;
        for r in rows {
            let raw = string(&r, "source");
            let s = decode("activity", "source", &raw, ActivitySource::parse)?;
            let t = int(&r, "total");
            total += t;
            by_source.push(SourceTotal {
                source: s,
                active_days: int(&r, "active_days"),
                total: t,
            });
        }

        Ok(PeriodTotals {
            from: wire_date(from),
            to: wire_date(to),
            total,
            by_source,
        })
    }

    /// Prunes activity rows older than `cutoff`. Activity is per-day, so this
    /// only matters for very long-lived installs.
    pub async fn prune_before(&self, cutoff: NaiveDate) -> Result<u64> {
        let res = sqlx::query("DELETE FROM activity WHERE date < ?")
            .bind(wire_date(cutoff))
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    // -------------------------------------------------- repo cache (F-46)

    /// Replaces the cached repo list for a user.
    ///
    /// Deleted then re-inserted in one transaction: the cache is derived state, so
    /// a full replace is simpler and cheaper than diffing, and there is never a
    /// window where a stale row is visible.
    pub async fn replace_repos(&self, repos: &[RepoCacheEntry]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM repos_cache")
            .execute(&mut *tx)
            .await?;
        for r in repos {
            sqlx::query(
                "INSERT INTO repos_cache (id, name, language, stars, pushed_at, topics, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (name) DO UPDATE SET
                     language = excluded.language, stars = excluded.stars,
                     pushed_at = excluded.pushed_at, topics = excluded.topics,
                     updated_at = excluded.updated_at",
            )
            .bind(r.id.0.to_string())
            .bind(&r.name)
            .bind(&r.language)
            .bind(r.stars)
            .bind(&r.pushed_at)
            .bind(encode_list(&r.topics))
            .bind(now_wire())
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn list_repos(&self) -> Result<Vec<RepoCacheEntry>> {
        let rows = sqlx::query(
            "SELECT id, name, language, stars, pushed_at, topics FROM repos_cache
             ORDER BY name",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|r| {
                Ok(RepoCacheEntry {
                    id: RepoId::parse(&string(r, "id")).unwrap_or_else(|_| RepoId::new()),
                    name: string(r, "name"),
                    language: opt_string(r, "language"),
                    stars: opt_int(r, "stars"),
                    pushed_at: opt_instant(r, "repos_cache", "pushed_at")?.map(wire_instant),
                    topics: string_list(r, "topics"),
                })
            })
            .collect()
    }

    /// Total commits implied by the activity table, used by the goals tracker.
    pub async fn sum_for_metric(
        &self,
        metric: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<f64> {
        let (sql, params): (&str, Vec<String>) = match metric {
            "leetcode_solves" => (
                "SELECT COALESCE(SUM(count), 0) FROM activity
                  WHERE source = 'leetcode' AND date >= ? AND date <= ? AND is_seed = 0 AND is_test = 0",
                vec![wire_date(from), wire_date(to)],
            ),
            "github_commits" => (
                "SELECT COALESCE(SUM(count), 0) FROM activity
                  WHERE source = 'github' AND date >= ? AND date <= ? AND is_seed = 0 AND is_test = 0",
                vec![wire_date(from), wire_date(to)],
            ),
            "picoctf_solves" => (
                "SELECT COALESCE(SUM(count), 0) FROM activity
                  WHERE source = 'picoctf' AND date >= ? AND date <= ? AND is_seed = 0 AND is_test = 0",
                vec![wire_date(from), wire_date(to)],
            ),
            // An unrecognised metric is reported as zero progress rather than
            // silently counting something unrelated.
            _ => return Ok(0.0),
        };

        let mut q = sqlx::query(sql);
        for p in &params {
            q = q.bind(p);
        }
        let row = q.fetch_one(&self.pool).await?;
        let total: i64 = row.get(0);
        Ok(total as f64)
    }

    /// Recomputes every goal's cached progress (F-53).
    pub async fn refresh_goal_progress(&self, goals: &mut [Goal]) -> Result<()> {
        for g in goals.iter_mut() {
            let from = date_str(&g.period_start);
            let to = date_str(&g.period_end);
            g.progress = self.sum_for_metric(&g.metric, from, to).await?;
        }
        Ok(())
    }
}

/// A single day of heatmap output.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeatmapDay {
    pub date: String,
    pub total: i64,
    pub per_source: Vec<(ActivitySource, i64)>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heatmap {
    pub from: String,
    pub to: String,
    pub active_days: i64,
    pub days: Vec<HeatmapDay>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTotal {
    pub source: ActivitySource,
    pub active_days: i64,
    pub total: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodTotals {
    pub from: String,
    pub to: String,
    pub total: i64,
    pub by_source: Vec<SourceTotal>,
}

/// Projects an internal `Streak` onto the wire type.
fn streak_status(source: ActivitySource, st: Streak) -> StreakStatus {
    StreakStatus {
        source,
        current: st.current,
        longest: st.longest,
        active_today: st.active_today,
    }
}

fn map_activity(row: &sqlx::sqlite::SqliteRow) -> Result<Activity> {
    let raw = string(row, "source");
    Ok(Activity {
        id: ActivityId::parse(&string(row, "id")).unwrap_or_else(|_| ActivityId::new()),
        source: decode("activity", "source", &raw, ActivitySource::parse)?,
        date: wire_date(date(row, "activity", "date")?),
        count: int(row, "count"),
        details: opt_json(row, "details"),
    })
}

/// Parses a `YYYY-MM-DD` string, defaulting to the epoch on nonsense rather than
/// failing: a bad period bound on one goal must not break the goals endpoint.
fn date_str(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .unwrap_or(NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid"))
}

/// Convenience for callers that hold an instant.
pub fn today_in(tz: chrono_tz::Tz, now: DateTime<Utc>) -> NaiveDate {
    now.with_timezone(&tz).date_naive()
}

#[async_trait]
impl ActivityRepo for SqliteActivityRepo {
    async fn record(
        &self,
        source: ActivitySource,
        date: NaiveDate,
        count: i64,
    ) -> core::Result<()> {
        SqliteActivityRepo::record(self, source, date, count)
            .await
            .map_err(core::Error::from)
    }

    async fn list_since(&self, since: NaiveDate) -> core::Result<Vec<Activity>> {
        SqliteActivityRepo::list_since(self, since)
            .await
            .map_err(core::Error::from)
    }

    async fn active_days(
        &self,
        source: Option<ActivitySource>,
    ) -> core::Result<Vec<(ActivitySource, NaiveDate)>> {
        SqliteActivityRepo::active_days(self, source)
            .await
            .map_err(core::Error::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::open_in_memory;

    async fn repo() -> SqliteActivityRepo {
        SqliteActivityRepo::new(open_in_memory().await.expect("in-memory db"))
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("valid date")
    }

    #[tokio::test]
    async fn records_and_reads_back() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 5)
            .await
            .expect("record");

        let rows = r.list_since(d("2026-01-01")).await.expect("list");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, ActivitySource::Github);
        assert_eq!(rows[0].count, 5);
        assert_eq!(rows[0].date, "2026-10-01");
    }

    #[tokio::test]
    async fn recording_the_same_day_twice_corrects_rather_than_adds() {
        // The critical property: an increment would double-count and corrupt the
        // streak, because connectors re-run on every sync.
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 5)
            .await
            .expect("first");
        r.record(ActivitySource::Github, d("2026-10-01"), 7)
            .await
            .expect("second");

        let rows = r.list_since(d("2026-01-01")).await.expect("list");
        assert_eq!(rows.len(), 1, "one row per (source, date)");
        assert_eq!(rows[0].count, 7, "the later reading wins");
    }

    #[tokio::test]
    async fn different_sources_on_one_day_are_separate_rows() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 5)
            .await
            .expect("gh");
        r.record(ActivitySource::Leetcode, d("2026-10-01"), 2)
            .await
            .expect("lc");

        let rows = r.list_since(d("2026-01-01")).await.expect("list");
        assert_eq!(rows.len(), 2);
    }

    #[tokio::test]
    async fn a_zero_count_is_not_an_active_day() {
        // Otherwise a connector reporting "0 solved today" keeps a streak alive
        // forever.
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 3)
            .await
            .expect("gh");
        r.record(ActivitySource::Github, d("2026-10-02"), 0)
            .await
            .expect("zero");

        let days = r
            .active_days(Some(ActivitySource::Github))
            .await
            .expect("days");
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].1, d("2026-10-01"));
    }

    #[tokio::test]
    async fn streaks_are_derived_and_correct() {
        let r = repo().await;
        for day in ["2026-09-29", "2026-09-30", "2026-10-01", "2026-10-02"] {
            r.record(ActivitySource::Github, d(day), 1)
                .await
                .expect("record");
        }

        let streaks = r
            .streaks(Some(ActivitySource::Github), d("2026-10-02"))
            .await
            .expect("streaks");
        assert_eq!(streaks[0].current, 4);
        assert_eq!(streaks[0].longest, 4);
        assert!(streaks[0].active_today);
    }

    #[tokio::test]
    async fn streaks_are_per_source() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-02"), 1)
            .await
            .expect("gh");
        r.record(ActivitySource::Leetcode, d("2026-10-02"), 3)
            .await
            .expect("lc");

        let gh = r
            .streaks(Some(ActivitySource::Github), d("2026-10-02"))
            .await
            .expect("gh");
        let lc = r
            .streaks(Some(ActivitySource::Leetcode), d("2026-10-02"))
            .await
            .expect("lc");
        assert_eq!(gh[0].current, 1);
        assert_eq!(lc[0].current, 1);

        // PicoCTF was never used: zero, not an error.
        let pc = r
            .streaks(Some(ActivitySource::Picoctf), d("2026-10-02"))
            .await
            .expect("pc");
        assert_eq!(pc[0].current, 0);
        assert!(!pc[0].active_today);
    }

    #[tokio::test]
    async fn combined_streak_spans_sources_without_double_counting() {
        let r = repo().await;
        // Same day on two sources must be one day of the combined streak.
        r.record(ActivitySource::Github, d("2026-10-01"), 1)
            .await
            .expect("gh");
        r.record(ActivitySource::Github, d("2026-10-02"), 1)
            .await
            .expect("gh2");
        r.record(ActivitySource::Leetcode, d("2026-10-02"), 1)
            .await
            .expect("lc");

        let s = r.combined_streak(d("2026-10-02")).await.expect("combined");
        assert_eq!(s.current, 2, "not 3: the shared day counts once");
    }

    #[tokio::test]
    async fn heatmap_fills_gaps_with_zero_days() {
        // The frontend renders a fixed grid and treats a missing day as an error.
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 3)
            .await
            .expect("gh");
        r.record(ActivitySource::Github, d("2026-10-04"), 1)
            .await
            .expect("gh2");

        let hm = r
            .heatmap(d("2026-10-01"), d("2026-10-04"))
            .await
            .expect("heatmap");
        assert_eq!(hm.days.len(), 4, "every day in range is present");
        assert_eq!(hm.active_days, 2);
        assert_eq!(hm.days[0].total, 3);
        assert_eq!(hm.days[1].total, 0, "the gap day is explicit");
        assert_eq!(hm.days[3].total, 1);
    }

    #[tokio::test]
    async fn heatmap_merges_sources_per_day() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 2)
            .await
            .expect("gh");
        r.record(ActivitySource::Leetcode, d("2026-10-01"), 3)
            .await
            .expect("lc");

        let hm = r
            .heatmap(d("2026-10-01"), d("2026-10-01"))
            .await
            .expect("heatmap");
        assert_eq!(hm.days.len(), 1);
        assert_eq!(hm.days[0].total, 5, "totals are summed across sources");
        assert_eq!(hm.days[0].per_source.len(), 2, "with a breakdown");
    }

    #[tokio::test]
    async fn totals_group_by_source() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2026-10-01"), 2)
            .await
            .expect("gh");
        r.record(ActivitySource::Github, d("2026-10-02"), 3)
            .await
            .expect("gh2");
        r.record(ActivitySource::Leetcode, d("2026-10-01"), 7)
            .await
            .expect("lc");

        let t = r
            .totals_between(d("2026-10-01"), d("2026-10-02"))
            .await
            .expect("totals");
        assert_eq!(t.total, 12);

        let gh = t
            .by_source
            .iter()
            .find(|s| s.source == ActivitySource::Github)
            .expect("gh");
        assert_eq!(gh.total, 5);
        assert_eq!(gh.active_days, 2);
    }

    #[tokio::test]
    async fn metric_totals_feed_the_goals_tracker() {
        let r = repo().await;
        r.record(ActivitySource::Leetcode, d("2026-10-01"), 4)
            .await
            .expect("lc");
        r.record(ActivitySource::Leetcode, d("2026-10-02"), 6)
            .await
            .expect("lc2");
        r.record(ActivitySource::Github, d("2026-10-01"), 99)
            .await
            .expect("gh");

        assert_eq!(
            r.sum_for_metric("leetcode_solves", d("2026-10-01"), d("2026-10-02"))
                .await
                .expect("metric"),
            10.0
        );
        // An unknown metric reports zero rather than counting something unrelated.
        assert_eq!(
            r.sum_for_metric("nonsense", d("2026-10-01"), d("2026-10-02"))
                .await
                .expect("metric"),
            0.0
        );
    }

    #[tokio::test]
    async fn repo_cache_round_trips_and_replaces() {
        let r = repo().await;
        let repos = vec![RepoCacheEntry {
            id: RepoId::new(),
            name: "dotfiles".into(),
            language: Some("Rust".into()),
            stars: Some(12),
            pushed_at: Some(now_wire()),
            topics: vec!["vim".into(), "rust".into()],
        }];
        r.replace_repos(&repos).await.expect("replace");

        let back = r.list_repos().await.expect("list");
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].name, "dotfiles");
        assert_eq!(back[0].topics, vec!["vim", "rust"]);

        // A second sync replaces rather than accumulating.
        r.replace_repos(&[]).await.expect("clear");
        assert!(r.list_repos().await.expect("list").is_empty());
    }

    #[tokio::test]
    async fn increment_adds_instead_of_replacing() {
        let r = repo().await;
        assert_eq!(
            r.increment(ActivitySource::Manual, d("2026-10-05"), 1)
                .await
                .expect("first"),
            1
        );
        assert_eq!(
            r.increment(ActivitySource::Manual, d("2026-10-05"), 1)
                .await
                .expect("second"),
            2,
            "two completed tasks are two units on the same day"
        );
        // A collector's absolute count can still correct the row afterwards.
        r.record(ActivitySource::Manual, d("2026-10-05"), 1)
            .await
            .expect("record");
        assert_eq!(
            r.increment(ActivitySource::Manual, d("2026-10-05"), 1)
                .await
                .expect("third"),
            2
        );
    }

    #[tokio::test]
    async fn pruning_removes_old_rows() {
        let r = repo().await;
        r.record(ActivitySource::Github, d("2020-01-01"), 1)
            .await
            .expect("old");
        r.record(ActivitySource::Github, d("2026-10-01"), 1)
            .await
            .expect("new");

        let removed = r.prune_before(d("2025-01-01")).await.expect("prune");
        assert_eq!(removed, 1);
        assert_eq!(r.list_since(d("2020-01-01")).await.expect("list").len(), 1);
    }
}

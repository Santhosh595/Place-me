//! A5: one query layer for activity numbers.
//!
//! # Why this exists
//!
//! Before this, four endpoints read the `activity` table independently:
//! `/progress/summary` called `combined_streak` + `totals_between`,
//! `/progress/streaks` called `streaks`, `/progress/heatmap` called `heatmap`, and
//! `/reports` called its own. Each picked its own date window and its own repo
//! method, so "identical numbers everywhere" was not a property anyone could check
//! -- it was a coincidence waiting for someone to change one window.
//!
//! It also let synthetic rows through: the dashboard was reporting a 21-day streak
//! from `career-os seed` data on a database where every connector was disabled.
//!
//! # The guarantee
//!
//! One method, [`ActivityQuery::read`], returns every user-facing activity number
//! derived from one pass over the `activity` table. The endpoints are projections
//! of that struct, so two of them cannot disagree unless a projection itself is
//! wrong -- and that is what `tests/activity_agreement.rs` checks.
//!
//! # Two bugs found on the way
//!
//! **A wrong label.** `/progress/summary` returns `streak.source`, and it was
//! hardcoded to `ActivitySource::Github` while the number came from
//! `combined_streak`, which merges *every* source. The dashboard was showing a
//! combined 21-day streak under a github label. `ActivitySource` has no "all"
//! variant, so [`CombinedStreak`] carries the honest label instead of borrowing a
//! wrong one.
//!
//! **Active days counted rows, not days.** Both counters incremented once per
//! qualifying *row*, but `activity` is unique on `(source, date)`, so a user active
//! on github *and* leetcode on the same day counted as two active days. Since every
//! seeded row pair has exactly this shape, the seeder made it look plausible. Fixed
//! by counting distinct dates.

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::NaiveDate;
use serde::Serialize;

use career_os_core::models::StreakStatus;
use career_os_db::repo_activity::{Heatmap, SqliteActivityRepo};

/// How far back `totals`, `active_days` and `peak_day` look.
const DEFAULT_WINDOW_DAYS: i64 = 7;

/// The wire label for a streak spanning every source.
pub const SOURCE_ALL: &str = "all";

/// The combined streak, honestly labelled.
///
/// Field-for-field identical to `StreakStatus` so the frontend's existing type
/// still reads it; only `source` differs, and only in that it can now say "all".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CombinedStreak {
    /// Always [`SOURCE_ALL`].
    pub source: String,
    pub current: i64,
    pub longest: i64,
    pub active_today: bool,
}

impl CombinedStreak {
    fn new(current: i64, longest: i64, active_today: bool) -> Self {
        CombinedStreak {
            source: SOURCE_ALL.to_string(),
            current,
            longest,
            active_today,
        }
    }
}

/// Every activity number the API can report, from one read.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySnapshot {
    /// The streak across all sources. `/progress/summary`.
    pub combined: CombinedStreak,
    /// Per-source streaks. `/progress/streaks`.
    pub streaks: Vec<StreakStatus>,
    /// Per-source totals over `window_days`. `/progress/summary`.
    pub totals: Vec<(String, i64)>,
    /// Distinct calendar days with `count > 0` inside `window_days`.
    pub active_days: usize,
    /// The date everything was computed against.
    pub today: String,
    /// The busiest single day in the window, and its count.
    ///
    /// `None` when there is no activity at all -- the honest answer for a user who
    /// has not started, as distinct from a zero, which would be indistinguishable
    /// from "you did nothing on your peak day".
    pub peak_day: Option<(String, i64)>,
    /// The window actually used.
    pub window_days: i64,
}

/// The one entry point for activity numbers.
///
/// `AppState::activity()` is the only constructor, so a new endpoint cannot
/// accidentally read `activity` behind the layer's back.
#[derive(Clone)]
pub struct ActivityQuery {
    repo: Arc<SqliteActivityRepo>,
    today: NaiveDate,
    window_days: i64,
}

impl ActivityQuery {
    pub fn new(repo: SqliteActivityRepo, today: NaiveDate) -> Self {
        ActivityQuery {
            repo: Arc::new(repo),
            today,
            window_days: DEFAULT_WINDOW_DAYS,
        }
    }

    /// Overrides the totals window. The heatmap keeps its own range, since a
    /// 90-day badge and a 7-day total answer different questions.
    pub fn with_window(mut self, days: i64) -> Self {
        self.window_days = days.clamp(1, 3650);
        self
    }

    pub fn today(&self) -> NaiveDate {
        self.today
    }

    /// Reads every number from one pass over the table.
    ///
    /// Sequential rather than concurrent on purpose: these are small indexed queries
    /// against a local SQLite file, running them in order on one connection is both
    /// cheaper than the coordination and gives a consistent view -- a collector
    /// writing between two of them cannot make the total disagree with the streak.
    pub async fn read(&self) -> Result<ActivitySnapshot, career_os_db::error::DbError> {
        let from = self.today - chrono::Duration::days(self.window_days - 1);

        let streak = self.repo.combined_streak(self.today).await?;
        let streaks = self.repo.streaks(None, self.today).await?;
        let totals = self.repo.totals_between(from, self.today).await?;

        // `list_since` is filtered by `is_seed`/`is_test` in the repository, so a
        // seed row cannot reach the peak day or the active-day count either. That is
        // why this is here rather than in each endpoint.
        let rows = self.repo.list_since(from).await?;

        // Distinct *dates*, not rows: the table is unique on (source, date), so a
        // user active on two sources on one day is one active day.
        let mut days: BTreeSet<&str> = BTreeSet::new();
        let mut peak_day: Option<(String, i64)> = None;
        for row in &rows {
            // `list_since` returns `count = 0` rows too: a collector that ran and
            // found nothing is still a fact about the day. For these two numbers
            // only the positive counts count.
            if row.count <= 0 {
                continue;
            }
            days.insert(row.date.as_str());
            if peak_day.as_ref().is_none_or(|(_, best)| row.count > *best) {
                peak_day = Some((row.date.clone(), row.count));
            }
        }

        Ok(ActivitySnapshot {
            combined: CombinedStreak::new(streak.current, streak.longest, streak.active_today),
            streaks,
            totals: totals
                .by_source
                .into_iter()
                .map(|t| (t.source.as_str().to_string(), t.total))
                .collect(),
            active_days: days.len(),
            today: self.today.to_string(),
            peak_day,
            window_days: self.window_days,
        })
    }

    /// The heatmap, from the same layer.
    ///
    /// Separate from [`ActivityQuery::read`] because it needs its own range. It is
    /// here so "one layer" means one *place activity is read*, not one shape.
    pub async fn heatmap(&self, days: i64) -> Result<Heatmap, career_os_db::error::DbError> {
        let to = self.today;
        let from = to - chrono::Duration::days(days.clamp(1, 3650));
        self.repo.heatmap(from, to).await
    }
}

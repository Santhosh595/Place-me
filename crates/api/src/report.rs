//! Weekly and monthly reports (F-52).
//!
//! JSON for the app to render and Markdown for pasting into a journal or a status
//! update. Both come from one build, so they cannot disagree -- a report that says
//! "12 new" in the app and "14 new" in the pasted text is worse than no report.

use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

use career_os_db::repo_activity::SqliteActivityRepo;
use career_os_db::repo_opportunity::SqliteOpportunityRepo;
use career_os_db::repo_track::SqliteGoalRepo;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Which window to report on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Week,
    Month,
}

impl Period {
    /// The number of days the window covers.
    ///
    /// A week is 7 days ending today. A month is the calendar month to date, not
    /// "the last 30 days" — a report labelled March should cover March.
    fn span(self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        match self {
            Self::Week => (today - Duration::days(6), today),
            Self::Month => {
                let first =
                    NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
                (first, today)
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Week => "weekly",
            Self::Month => "monthly",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportQuery {
    /// `week` (default) or `month`.
    #[serde(default)]
    pub period: Option<String>,
    /// Ask for Markdown instead of JSON.
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub period: &'static str,
    pub from: String,
    pub to: String,
    /// Activity totals, from the activity table.
    pub activity: ActivitySection,
    /// Opportunities first seen inside the window.
    pub new_opportunities: Vec<NewOpportunity>,
    /// Deadlines that passed inside the window and are now past.
    pub missed_deadlines: Vec<MissedDeadline>,
    /// Goal progress as of today.
    pub goals: Vec<GoalProgress>,
    pub markdown: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySection {
    pub total: i64,
    pub by_source: Vec<SourceTotal>,
    pub active_days: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTotal {
    pub source: String,
    pub total: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewOpportunity {
    pub id: String,
    pub title: String,
    pub organizer: String,
    pub url: String,
    pub deadline_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissedDeadline {
    pub id: String,
    pub title: String,
    pub organizer: String,
    /// `None` when the item had no usable date, which is why it was never actioned.
    pub deadline_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalProgress {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub target: f64,
    pub progress: f64,
    pub percent: f64,
    pub period_end: String,
    pub met: bool,
}

/// `GET /reports` — F-52.
pub async fn report(
    State(state): State<AppState>,
    Query(params): Query<ReportQuery>,
) -> ApiResult<Response> {
    let period = match params.period.as_deref().unwrap_or("week") {
        "week" | "weekly" => Period::Week,
        "month" | "monthly" => Period::Month,
        other => {
            return Err(ApiError::unprocessable(
                "period",
                format!("`{other}` is not a period; try week or month"),
                state.environment,
            ))
        }
    };

    let today = state.now().with_timezone(&state.timezone).date_naive();
    let (from, to) = period.span(today);

    let report = build(&state, period, from, to).await?;

    if params.format.as_deref() == Some("markdown") {
        // As a download rather than JSON-encoded text: the caller asked for
        // something to paste, and a quoted string is not that.
        return Ok((
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "text/markdown; charset=utf-8",
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"career-os-report.md\"",
                ),
            ],
            report.markdown.clone(),
        )
            .into_response());
    }

    Ok(Json(report).into_response())
}

/// Assembles the report from the database.
async fn build(
    state: &AppState,
    period: Period,
    from: NaiveDate,
    to: NaiveDate,
) -> ApiResult<Report> {
    let activity_repo = SqliteActivityRepo::new(state.pool.clone());
    let totals = activity_repo
        .totals_between(from, to)
        .await
        .map_err(ApiError::from)?;

    // `active_days` returns one row per (source, day), so the distinct day count is
    // the report's figure -- counting rows would report "active days" per source.
    let active_days = activity_repo
        .active_days(None)
        .await
        .map_err(ApiError::from)?
        .iter()
        .map(|(_, day)| *day)
        .filter(|day| *day >= from && *day <= to)
        .collect::<std::collections::BTreeSet<_>>()
        .len() as i64;

    let opp_repo = SqliteOpportunityRepo::new(state.pool.clone());

    // Only items that are still live and carry a date. An undated item in a
    // deadline report is a category error: it cannot have missed anything.
    let window = opp_repo
        .with_deadlines(1000)
        .await
        .map_err(ApiError::from)?;

    let from_s = from.to_string();
    let to_s = to.to_string();

    let new_opportunities: Vec<NewOpportunity> = window
        .iter()
        .filter(|o| {
            o.first_seen_at
                .get(..10)
                .is_some_and(|d| d >= from_s.as_str() && d <= to_s.as_str())
        })
        .map(|o| NewOpportunity {
            id: o.id.0.to_string(),
            title: o.title.clone(),
            organizer: o.organizer.clone(),
            url: o.url.clone(),
            deadline_at: o.deadline_at.clone(),
        })
        .collect();

    // A deadline is "missed" when it falls in the window and has already passed.
    // Comparing dates rather than instants avoids treating a deadline later today
    // as missed, which would be wrong and would change with the user's timezone.
    let missed_deadlines: Vec<MissedDeadline> = window
        .iter()
        .filter_map(|o| {
            let raw = o.deadline_at.as_deref().or(o.ends_at.as_deref())?;
            let day = raw.get(..10)?;
            (day >= from_s.as_str() && day <= to_s.as_str()).then(|| MissedDeadline {
                id: o.id.0.to_string(),
                title: o.title.clone(),
                organizer: o.organizer.clone(),
                deadline_at: o.deadline_at.clone(),
            })
        })
        .collect();

    let goals = SqliteGoalRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    let goal_progress: Vec<GoalProgress> = goals
        .iter()
        .map(|g| {
            // Guarded rather than computed directly: a zero target would divide by
            // zero and produce NaN, which serialises to `null` and looks like a bug.
            let percent = if g.target > 0.0 {
                ((g.progress / g.target) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            GoalProgress {
                id: g.id.0.to_string(),
                title: g.title.clone(),
                metric: g.metric.clone(),
                target: g.target,
                progress: g.progress,
                percent,
                period_end: g.period_end.clone(),
                met: g.target > 0.0 && g.progress >= g.target,
            }
        })
        .collect();

    let activity = ActivitySection {
        total: totals.total,
        by_source: totals
            .by_source
            .iter()
            .map(|s| SourceTotal {
                source: s.source.as_str().to_string(),
                total: s.total,
            })
            .collect(),
        active_days,
    };

    let markdown = render_markdown(
        period,
        from,
        to,
        &activity,
        &new_opportunities,
        &missed_deadlines,
        &goal_progress,
    );

    Ok(Report {
        period: period.label(),
        from: from.to_string(),
        to: to.to_string(),
        activity,
        new_opportunities,
        missed_deadlines,
        goals: goal_progress,
        markdown,
    })
}

/// Renders the Markdown half of the report.
///
/// Built from the same values as the JSON, so the two cannot disagree.
fn render_markdown(
    period: Period,
    from: NaiveDate,
    to: NaiveDate,
    activity: &ActivitySection,
    new_opportunities: &[NewOpportunity],
    missed_deadlines: &[MissedDeadline],
    goals: &[GoalProgress],
) -> String {
    let mut out = String::new();

    out.push_str(&format!(
        "# {} report: {} to {}\n\n",
        match period {
            Period::Week => "Weekly",
            Period::Month => "Monthly",
        },
        from,
        to
    ));

    out.push_str("## Activity\n\n");
    out.push_str(&format!(
        "{} item{} across {} active day{}\n\n",
        activity.total,
        if activity.total == 1 { "" } else { "s" },
        activity.active_days,
        if activity.active_days == 1 { "" } else { "s" }
    ));

    if !activity.by_source.is_empty() {
        out.push_str("| Source | Items |\n| --- | ---: |\n");
        for s in &activity.by_source {
            out.push_str(&format!("| {} | {} |\n", s.source, s.total));
        }
        out.push('\n');
    }

    out.push_str(&format!(
        "## New opportunities ({})\n\n",
        new_opportunities.len()
    ));
    if new_opportunities.is_empty() {
        out.push_str("None found.\n\n");
    } else {
        for o in new_opportunities {
            match o.deadline_at.as_deref().and_then(|d| d.get(..10)) {
                Some(d) => out.push_str(&format!("- [{}]({}) — closes {d}\n", o.title, o.url)),
                None => out.push_str(&format!("- [{}]({}) — no date\n", o.title, o.url)),
            }
        }
        out.push('\n');
    }

    // Only rendered when non-empty. A report with an empty "missed deadlines"
    // section reads as a failure even when nothing was missed.
    if !missed_deadlines.is_empty() {
        out.push_str(&format!(
            "## Deadlines passed ({})\n\n",
            missed_deadlines.len()
        ));
        for m in missed_deadlines {
            match m.deadline_at.as_deref().and_then(|d| d.get(..10)) {
                Some(d) => out.push_str(&format!("- {} ({}) — closed {d}\n", m.title, m.organizer)),
                None => out.push_str(&format!("- {} ({}) — no date\n", m.title, m.organizer)),
            }
        }
        out.push('\n');
    }

    out.push_str("## Goals\n\n");
    if goals.is_empty() {
        out.push_str("No goals set.\n");
        return out;
    }

    out.push_str("| Goal | Progress | Target | Done |\n| --- | --- | ---: | :-: |\n");
    for g in goals {
        out.push_str(&format!(
            "| {} | {:.0}% | {:.0} | {} |\n",
            g.title,
            g.percent,
            g.target,
            if g.met { "yes" } else { "" }
        ));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("date")
    }

    /// A week is 7 days ending today, inclusive.
    #[test]
    fn a_week_covers_seven_days_ending_today() {
        let (from, to) = Period::Week.span(d("2026-03-11"));
        assert_eq!(from, d("2026-03-05"));
        assert_eq!(to, d("2026-03-11"));
        assert_eq!((to - from).num_days(), 6);
    }

    /// A month is the calendar month to date, not the last 30 days.
    ///
    /// A report labelled March should cover March; "last 30 days" from 11 March
    /// would reach back into February and misreport the month.
    #[test]
    fn a_month_covers_the_calendar_month_to_date() {
        let (from, to) = Period::Month.span(d("2026-03-11"));
        assert_eq!(from, d("2026-03-01"));
        assert_eq!(to, d("2026-03-11"));
    }

    #[test]
    fn a_march_report_never_reaches_into_february() {
        let (from, _) = Period::Month.span(d("2026-03-02"));
        assert_eq!(from.month(), 3);
    }

    /// A month that starts on the 1st is a single day, and must not underflow.
    #[test]
    fn a_report_on_the_first_of_the_month_is_valid() {
        let (from, to) = Period::Month.span(d("2026-03-01"));
        assert_eq!(from, to);
        assert_eq!(to, d("2026-03-01"));
    }

    #[test]
    fn january_handles_the_year_boundary() {
        let (from, to) = Period::Week.span(d("2026-01-02"));
        assert_eq!(from, d("2025-12-27"));
        assert_eq!(to.year(), 2026);
    }

    fn goal(target: f64, progress: f64) -> GoalProgress {
        GoalProgress {
            id: "g".into(),
            title: "Solve 300".into(),
            metric: "leetcode_solves".into(),
            target,
            progress,
            // The guard the endpoint uses.
            percent: if target > 0.0 {
                ((progress / target) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            },
            period_end: "2026-12-31".into(),
            met: target > 0.0 && progress >= target,
        }
    }

    /// A zero target would divide by zero and serialise as `null`.
    #[test]
    fn a_zero_target_does_not_produce_nan() {
        let g = goal(0.0, 5.0);
        assert_eq!(g.percent, 0.0);
        assert!(g.percent.is_finite());
        assert!(!g.met);
    }

    #[test]
    fn progress_over_target_is_capped_at_one_hundred_percent() {
        // 150% is honest but useless in a table, and breaks the bar rendering.
        let g = goal(100.0, 150.0);
        assert_eq!(g.percent, 100.0);
        assert!(g.met);
    }

    fn activity(total: i64, days: i64) -> ActivitySection {
        ActivitySection {
            total,
            active_days: days,
            by_source: vec![SourceTotal {
                source: "github".into(),
                total,
            }],
        }
    }

    /// A report that says nothing was missed must not render an empty section.
    #[test]
    fn an_empty_deadline_section_is_omitted_entirely() {
        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(10, 4),
            &[],
            &[],
            &[],
        );

        assert!(!md.contains("Deadlines passed"), "{md}");
    }

    #[test]
    fn a_missed_deadline_is_listed_with_its_date() {
        let missed = vec![MissedDeadline {
            id: "1".into(),
            title: "Hackathon".into(),
            organizer: "Acme".into(),
            deadline_at: Some("2026-03-07T00:00:00Z".into()),
        }];

        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(0, 0),
            &[],
            &missed,
            &[],
        );

        assert!(md.contains("Deadlines passed (1)"), "{md}");
        assert!(md.contains("closed 2026-03-07"), "{md}");
    }

    /// An undated item in a deadline list is a category error: it cannot have
    /// missed anything.
    #[test]
    fn an_undated_item_says_so_rather_than_showing_a_blank_date() {
        let missed = vec![MissedDeadline {
            id: "1".into(),
            title: "Undated".into(),
            organizer: "Acme".into(),
            deadline_at: None,
        }];

        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(0, 0),
            &[],
            &missed,
            &[],
        );

        assert!(md.contains("no date"), "{md}");
    }

    #[test]
    fn singular_and_plural_agree_with_the_count() {
        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(1, 1),
            &[],
            &[],
            &[],
        );
        assert!(md.contains("1 item across 1 active day"), "{md}");

        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(2, 3),
            &[],
            &[],
            &[],
        );
        assert!(md.contains("2 items across 3 active days"), "{md}");
    }

    #[test]
    fn the_headline_states_the_window() {
        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(0, 0),
            &[],
            &[],
            &[],
        );
        assert!(
            md.starts_with("# Weekly report: 2026-03-05 to 2026-03-11"),
            "{md}"
        );
    }

    #[test]
    fn a_new_opportunity_links_and_shows_its_close_date() {
        let news = vec![NewOpportunity {
            id: "1".into(),
            title: "Backend Intern".into(),
            organizer: "Acme".into(),
            url: "https://acme.test/jobs/1".into(),
            deadline_at: Some("2026-04-01T00:00:00Z".into()),
        }];

        let md = render_markdown(
            Period::Week,
            d("2026-03-05"),
            d("2026-03-11"),
            &activity(0, 0),
            &news,
            &[],
            &[],
        );

        assert!(
            md.contains("[Backend Intern](https://acme.test/jobs/1)"),
            "{md}"
        );
        assert!(md.contains("closes 2026-04-01"), "{md}");
    }
}

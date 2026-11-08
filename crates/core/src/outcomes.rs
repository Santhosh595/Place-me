//! Application outcome analytics.
//!
//! These are counts over rows the reader already owns, not predictions. Every
//! denominator is printed beside the number: a "50% response rate" from two
//! applications is shown as two applications, so the reader can discount it.
//!
//! The funnel uses the current status of each row. History is deliberately not
//! reconstructed here: status moves are recorded as events, but only the first
//! one per application, so treating them as a full timeline would invent an
//! order the database does not hold.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::enums::ApplicationStatus;
use crate::models::Application;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeTotals {
    pub tracked: usize,
    /// Wishlist, applied, online assessment and interview.
    pub open: usize,
    pub applied: usize,
    /// Online assessment, interview, offer or rejection.
    pub responded: usize,
    pub interviewed: usize,
    pub offered: usize,
    pub rejected: usize,
    pub withdrawn: usize,
    pub response_rate: f64,
    pub interview_rate: f64,
    pub offer_rate: f64,
    /// Wishlist rows older than 14 days. The role is still on the list, but no
    /// application exists.
    pub stale_wishlist: usize,
    /// Open rows whose next step date has passed.
    pub overdue_next_steps: usize,
    /// Applied or later rows with no next step recorded.
    pub without_next_step: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeSegment {
    pub key: String,
    pub label: String,
    pub tracked: usize,
    pub applied: usize,
    pub responded: usize,
    pub interviewed: usize,
    pub offered: usize,
    pub response_rate: f64,
    pub offer_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeAnalytics {
    pub today: String,
    pub totals: OutcomeTotals,
    pub by_source: Vec<OutcomeSegment>,
    pub by_resume: Vec<OutcomeSegment>,
}

const STALE_WISHLIST_DAYS: i64 = 14;

/// Compute the funnel from the current application rows.
pub fn build(applications: &[Application], today: NaiveDate) -> OutcomeAnalytics {
    let mut totals = OutcomeTotals::default();
    let mut sources: Vec<(String, String, OutcomeSegment)> = Vec::new();
    let mut resumes: Vec<(String, String, OutcomeSegment)> = Vec::new();

    for app in applications {
        totals.tracked += 1;
        let applied = app.applied_at.is_some() || app.status != ApplicationStatus::Wishlist;
        let responded = matches!(
            app.status,
            ApplicationStatus::OnlineAssessment
                | ApplicationStatus::Interview
                | ApplicationStatus::Offer
                | ApplicationStatus::Rejected
        );
        let interviewed = matches!(
            app.status,
            ApplicationStatus::Interview | ApplicationStatus::Offer
        );
        let offered = app.status == ApplicationStatus::Offer;

        if app.status.is_open() {
            totals.open += 1;
        }
        if applied {
            totals.applied += 1;
        }
        if responded {
            totals.responded += 1;
        }
        if interviewed {
            totals.interviewed += 1;
        }
        if offered {
            totals.offered += 1;
        }
        match app.status {
            ApplicationStatus::Rejected => totals.rejected += 1,
            ApplicationStatus::Withdrawn => totals.withdrawn += 1,
            _ => {}
        }
        if app.status == ApplicationStatus::Wishlist
            && days_since(&app.created_at, today).is_some_and(|days| days >= STALE_WISHLIST_DAYS)
        {
            totals.stale_wishlist += 1;
        }
        if app.status.is_open()
            && app
                .next_step_at
                .as_deref()
                .and_then(day_of)
                .is_some_and(|date| date < today)
        {
            totals.overdue_next_steps += 1;
        }
        if applied
            && app.status.is_open()
            && app.next_step.as_deref().unwrap_or("").trim().is_empty()
        {
            totals.without_next_step += 1;
        }

        add_segment(
            &mut sources,
            app.source.as_deref(),
            "(not recorded)",
            applied,
            responded,
            interviewed,
            offered,
        );
        add_segment(
            &mut resumes,
            app.resume_variant_id.as_deref(),
            "(not linked)",
            applied,
            responded,
            interviewed,
            offered,
        );
    }

    totals.response_rate = rate(totals.responded, totals.applied);
    totals.interview_rate = rate(totals.interviewed, totals.applied);
    totals.offer_rate = rate(totals.offered, totals.applied);

    OutcomeAnalytics {
        today: today.to_string(),
        totals,
        by_source: finish_segments(sources),
        by_resume: finish_segments(resumes),
    }
}

#[allow(clippy::too_many_arguments)]
fn add_segment(
    segments: &mut Vec<(String, String, OutcomeSegment)>,
    raw: Option<&str>,
    missing_label: &str,
    applied: bool,
    responded: bool,
    interviewed: bool,
    offered: bool,
) {
    let (key, label) = match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => (value.to_lowercase(), value.to_string()),
        None => (missing_label.to_lowercase(), missing_label.to_string()),
    };
    let index = match segments
        .iter()
        .position(|(existing, _, _)| existing == &key)
    {
        Some(index) => index,
        None => {
            segments.push((
                key.clone(),
                label.clone(),
                OutcomeSegment {
                    key: key.clone(),
                    label,
                    tracked: 0,
                    applied: 0,
                    responded: 0,
                    interviewed: 0,
                    offered: 0,
                    response_rate: 0.0,
                    offer_rate: 0.0,
                },
            ));
            segments.len() - 1
        }
    };
    let segment = &mut segments[index].2;
    segment.tracked += 1;
    if applied {
        segment.applied += 1;
    }
    if responded {
        segment.responded += 1;
    }
    if interviewed {
        segment.interviewed += 1;
    }
    if offered {
        segment.offered += 1;
    }
}

fn finish_segments(mut segments: Vec<(String, String, OutcomeSegment)>) -> Vec<OutcomeSegment> {
    for (_, _, segment) in &mut segments {
        segment.response_rate = rate(segment.responded, segment.applied);
        segment.offer_rate = rate(segment.offered, segment.applied);
    }
    let mut out: Vec<OutcomeSegment> = segments
        .into_iter()
        .map(|(_, _, segment)| segment)
        .collect();
    out.sort_by(|a, b| {
        b.applied
            .cmp(&a.applied)
            .then_with(|| b.tracked.cmp(&a.tracked))
            .then_with(|| a.label.cmp(&b.label))
    });
    out
}

fn rate(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        return 0.0;
    }
    ((numerator as f64 / denominator as f64) * 1000.0).round() / 10.0
}

fn day_of(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.get(..10)?, "%Y-%m-%d").ok()
}

fn days_since(raw: &str, today: NaiveDate) -> Option<i64> {
    let then = day_of(raw)?;
    Some((today - then).num_days())
}

/// The current ISO week label, used only by tests and callers that want one
/// stable grouping key without a database.
pub fn week_label(today: NaiveDate) -> String {
    format!(
        "{}-W{:02}",
        today.iso_week().year(),
        today.iso_week().week()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::ApplicationId;

    fn app(status: ApplicationStatus, source: Option<&str>, resume: Option<&str>) -> Application {
        Application {
            id: ApplicationId::new(),
            opportunity_id: None,
            company: "Acme".into(),
            role: "Intern".into(),
            status,
            applied_at: (status != ApplicationStatus::Wishlist)
                .then(|| "2026-10-01T00:00:00Z".into()),
            source: source.map(str::to_string),
            resume_variant_id: resume.map(str::to_string),
            next_step: None,
            next_step_at: None,
            notes: None,
            links: Vec::new(),
            forced: false,
            created_at: "2026-10-01T00:00:00Z".into(),
            updated_at: "2026-10-01T00:00:00Z".into(),
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 7).unwrap()
    }

    #[test]
    fn the_funnel_counts_current_rows_and_prints_its_denominators() {
        let rows = vec![
            app(ApplicationStatus::Wishlist, Some("LinkedIn"), None),
            app(ApplicationStatus::Applied, Some("linkedin"), None),
            app(ApplicationStatus::OnlineAssessment, Some("Referral"), None),
            app(ApplicationStatus::Interview, Some("Referral"), Some("v1")),
            app(ApplicationStatus::Offer, Some("Referral"), Some("v1")),
            app(ApplicationStatus::Rejected, Some("Cold"), None),
        ];
        let report = build(&rows, today());
        assert_eq!(report.totals.tracked, 6);
        assert_eq!(report.totals.applied, 5);
        assert_eq!(report.totals.responded, 4);
        assert_eq!(report.totals.interviewed, 2);
        assert_eq!(report.totals.offered, 1);
        assert_eq!(report.totals.response_rate, 80.0);
        assert_eq!(report.totals.offer_rate, 20.0);

        let linkedin = report
            .by_source
            .iter()
            .find(|s| s.label == "LinkedIn")
            .unwrap();
        assert_eq!(linkedin.tracked, 2, "source grouping is case-insensitive");
        assert_eq!(linkedin.applied, 1);
        let referral = report
            .by_source
            .iter()
            .find(|s| s.label == "Referral")
            .unwrap();
        assert_eq!(referral.applied, 3);
        assert_eq!(referral.responded, 3);
    }

    #[test]
    fn a_stale_wishlist_is_counted_but_not_turned_into_an_application() {
        let mut row = app(ApplicationStatus::Wishlist, None, None);
        row.created_at = "2026-10-01T00:00:00Z".into();
        let report = build(&[row], today());
        assert_eq!(report.totals.stale_wishlist, 1);
        assert_eq!(report.totals.applied, 0);
        assert!(report.by_source.iter().any(|s| s.label == "(not recorded)"));
    }

    #[test]
    fn an_overdue_next_step_and_a_missing_next_step_are_separate_numbers() {
        let mut overdue = app(ApplicationStatus::Applied, None, None);
        overdue.next_step = Some("Follow up".into());
        overdue.next_step_at = Some("2026-11-01".into());
        let mut missing = app(ApplicationStatus::Interview, None, None);
        missing.next_step = None;
        let report = build(&[overdue, missing], today());
        assert_eq!(report.totals.overdue_next_steps, 1);
        assert_eq!(report.totals.without_next_step, 1);
    }

    #[test]
    fn no_applications_is_zero_not_a_division_panic() {
        let report = build(&[], today());
        assert_eq!(report.totals.tracked, 0);
        assert_eq!(report.totals.response_rate, 0.0);
        assert_eq!(report.totals.offer_rate, 0.0);
        assert!(report.by_source.is_empty());
    }

    #[test]
    fn the_week_label_is_stable() {
        assert_eq!(week_label(today()), "2026-W45");
    }
}

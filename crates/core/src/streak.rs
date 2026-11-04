//! Streak engine (F-50).
//!
//! Streaks are derived from activity rows rather than stored, so they cannot go
//! stale the way an incrementally-maintained counter does.
//!
//! Two decisions worth stating, because both are easy to get subtly wrong:
//!
//! 1. **"Active today" is computed in the user's timezone.** A commit at
//!    02:00 IST on Tuesday is Tuesday's activity, even though UTC says Monday.
//! 2. **A streak is not zeroed until the day after it lapses.** If today has no
//!    activity yet but yesterday did, the streak is still alive — it is "at
//!    risk", not broken. Zeroing it would make every morning dashboard show a
//!    false reset.

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};

/// Result of computing streaks for one source (or all sources combined).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Streak {
    /// Length of the run ending today, or ending yesterday if today is not yet
    /// logged. Zero when the last active day is two or more days ago.
    pub current: i64,
    /// Longest run ever seen in the window.
    pub longest: i64,
    /// Whether anything was logged on `today` in the user's timezone.
    pub active_today: bool,
    /// Whether the streak is alive but today's activity is still missing.
    /// Drives the "keep it going" hint in the UI.
    pub at_risk: bool,
}

/// Computes streaks from a set of active days.
///
/// `days` may contain duplicates and need not be sorted; both are handled.
/// `today` must already be expressed in the user's timezone.
pub fn compute_streak(days: &[NaiveDate], today: NaiveDate) -> Streak {
    if days.is_empty() {
        return Streak {
            current: 0,
            longest: 0,
            active_today: false,
            at_risk: false,
        };
    }

    let mut sorted: Vec<NaiveDate> = days.to_vec();
    sorted.sort_unstable();
    sorted.dedup();

    // Longest run anywhere in the window.
    let mut longest = 1i64;
    let mut run = 1i64;
    for w in sorted.windows(2) {
        if w[1] == w[0] + Duration::days(1) {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 1;
        }
    }

    let active_today = sorted.contains(&today);

    // The current run anchors at the end of the set. It counts whether the last
    // active day is today or yesterday — the latter being the not-yet-logged
    // morning, where the streak is alive but at risk. Anything earlier means the
    // streak has genuinely lapsed.
    //
    // Both anchors share one loop because the count is the same either way: the
    // run length backwards from the last active day.
    let anchored = active_today || sorted.contains(&(today - Duration::days(1)));
    let current = if anchored {
        let mut n = 1i64;
        for w in sorted.windows(2).rev() {
            if w[1] == w[0] + Duration::days(1) {
                n += 1;
            } else {
                break;
            }
        }
        n
    } else {
        0
    };

    Streak {
        current,
        longest,
        active_today,
        at_risk: !active_today && current > 0,
    }
}

/// Computes a streak across several sources' active days, for the combined
/// "any activity" streak the dashboard shows.
pub fn compute_combined_streak(per_source: &[Vec<NaiveDate>], today: NaiveDate) -> Streak {
    let all: Vec<NaiveDate> = per_source.iter().flatten().copied().collect();
    let mut combined = compute_streak(&all, today);
    // `longest` for the combined view is the best single day, and `active_today`
    // is true if any source logged today — both already fall out of `compute_streak`
    // because duplicates are deduped across the flattened set.
    if per_source.iter().flatten().any(|d| *d == today) {
        combined.active_today = true;
    }
    combined
}

/// Converts an instant to the calendar date it belongs to in `tz`.
///
/// This is the single place the timezone conversion happens; every caller that
/// needs "what day is this event on" goes through it, because getting it wrong
/// in two places is how streaks end up disagreeing with the heatmap.
pub fn local_date(instant: DateTime<Utc>, tz: chrono_tz::Tz) -> NaiveDate {
    instant.with_timezone(&tz).date_naive()
}

/// Local ISO week key, e.g. `2026-W41`, used by the weekly report (F-52).
pub fn iso_week_key(date: NaiveDate) -> String {
    let iso = date.iso_week();
    format!("{}-W{:02}", iso.year(), iso.week())
}

/// Local month key, e.g. `2026-10`.
pub fn month_key(date: NaiveDate) -> String {
    format!("{}-{:02}", date.year(), date.month())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").expect("valid date")
    }

    #[test]
    fn empty_input_is_an_empty_streak() {
        let s = compute_streak(&[], d("2026-10-02"));
        assert_eq!(s.current, 0);
        assert_eq!(s.longest, 0);
        assert!(!s.active_today);
        assert!(!s.at_risk);
    }

    #[test]
    fn single_day_today_is_a_one_day_streak() {
        let s = compute_streak(&[d("2026-10-02")], d("2026-10-02"));
        assert_eq!(s.current, 1);
        assert_eq!(s.longest, 1);
        assert!(s.active_today);
        assert!(!s.at_risk);
    }

    #[test]
    fn consecutive_days_count_up() {
        let days = vec![d("2026-09-30"), d("2026-10-01"), d("2026-10-02")];
        let s = compute_streak(&days, d("2026-10-02"));
        assert_eq!(s.current, 3);
        assert_eq!(s.longest, 3);
        assert!(s.active_today);
    }

    #[test]
    fn unsorted_input_is_handled() {
        let days = vec![d("2026-10-02"), d("2026-09-30"), d("2026-10-01")];
        assert_eq!(compute_streak(&days, d("2026-10-02")).current, 3);
    }

    #[test]
    fn duplicate_days_are_counted_once() {
        let days = vec![d("2026-10-02"), d("2026-10-02"), d("2026-10-01")];
        assert_eq!(compute_streak(&days, d("2026-10-02")).current, 2);
    }

    #[test]
    fn yesterday_only_is_at_risk_not_broken() {
        // The important case: it is morning, nothing logged yet today.
        let days = vec![d("2026-09-29"), d("2026-09-30"), d("2026-10-01")];
        let s = compute_streak(&days, d("2026-10-02"));
        assert_eq!(s.current, 3, "streak survives an unlogged today");
        assert!(!s.active_today);
        assert!(s.at_risk, "but it is reported as at risk");
    }

    #[test]
    fn two_days_gap_breaks_the_streak() {
        let days = vec![d("2026-09-20"), d("2026-09-21"), d("2026-09-22")];
        let s = compute_streak(&days, d("2026-10-02"));
        assert_eq!(s.current, 0, "lapsed streak reports zero");
        assert_eq!(s.longest, 3, "but the historical best is kept");
        assert!(!s.at_risk, "a broken streak is not 'at risk'");
    }

    #[test]
    fn longest_survives_a_new_shorter_run() {
        let days = vec![
            d("2026-08-01"),
            d("2026-08-02"),
            d("2026-08-03"),
            d("2026-08-04"),
            d("2026-08-05"),
            d("2026-10-01"),
            d("2026-10-02"),
        ];
        let s = compute_streak(&days, d("2026-10-02"));
        assert_eq!(s.current, 2);
        assert_eq!(s.longest, 5);
    }

    #[test]
    fn gap_in_the_middle_resets_the_run() {
        let days = vec![
            d("2026-10-02"),
            d("2026-10-01"),
            d("2026-09-30"),
            d("2026-09-28"),
        ];
        let s = compute_streak(&days, d("2026-10-02"));
        assert_eq!(s.current, 3);
        assert_eq!(s.longest, 3, "the 09-28 singleton does not extend the run");
    }

    #[test]
    fn combined_streak_spans_sources() {
        // GitHub active on the 1st and 2nd, LeetCode on the 3rd.
        let gh = vec![d("2026-10-01"), d("2026-10-02")];
        let lc = vec![d("2026-10-03")];
        let s = compute_combined_streak(&[gh, lc], d("2026-10-03"));
        assert_eq!(s.current, 3, "any activity keeps the combined streak alive");
        assert!(s.active_today);
    }

    #[test]
    fn combined_streak_is_not_double_counted() {
        let gh = vec![d("2026-10-01"), d("2026-10-02")];
        let lc = vec![d("2026-10-01"), d("2026-10-02")];
        let s = compute_combined_streak(&[gh, lc], d("2026-10-02"));
        assert_eq!(s.current, 2, "same day on two sources is one day");
    }

    #[test]
    fn local_date_uses_configured_timezone_not_utc() {
        // 2026-10-02T20:00Z is already the 3rd in Kolkata (+05:30).
        let instant: DateTime<Utc> = "2026-10-02T20:00:00Z".parse().expect("valid instant");
        let ist: chrono_tz::Tz = "Asia/Kolkata".parse().expect("valid tz");
        assert_eq!(local_date(instant, ist), d("2026-10-03"));
        assert_eq!(local_date(instant, chrono_tz::UTC), d("2026-10-02"));
    }

    #[test]
    fn iso_week_key_is_stable() {
        assert_eq!(iso_week_key(d("2026-10-02")), "2026-W40");
        assert_eq!(month_key(d("2026-10-02")), "2026-10");
    }
}

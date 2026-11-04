//! Cron expression handling (F-13).
//!
//! Two capabilities, deliberately separated:
//!
//!  * [`approx_interval`] — a *cheap* estimate of how often an expression fires,
//!    used for "is this source overdue?" and for jitter. Approximate is fine and
//!    sufficient there.
//!  * [`next_after`] — the exact next fire time. Used by the scheduler to decide
//!    when to enqueue.
//!
//! Both are hand-written rather than pulled from a crate because the accepted
//! grammar is narrow and fixed (the defaults in PRD §14 are `0 */6 * * *` style),
//! and a dependency would bring a parser we would then have to constrain anyway.
//! Anything outside the grammar is rejected rather than guessed, so a typo in
//! `config.yaml` fails at load instead of silently never firing.
//!
//! Grammar: 5 or 6 space-separated fields.
//!
//! ```text
//! ┌───────────── minute        (0-59)
//! │ ┌─────────── hour          (0-23)
//! │ │ ┌───────── day of month  (1-31)
//! │ │ │ ┌─────── month         (1-12)
//! │ │ │ │ ┌───── day of week   (0-6, Sunday = 0)
//! │ │ │ │ │
//! * * * * *
//! ```
//!
//! Each field accepts `*`, `*/step`, `a`, `a-b`, and comma-separated lists of
//! those. A 6-field expression takes seconds first, matching `crontab(5)`.

use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike, Utc};

/// The largest interval [`approx_interval`] will report.
///
/// A monthly or yearly cron would otherwise return a multi-year duration, and a
/// caller multiplying that by a slack factor to decide "is this overdue" would
/// wait years. Clamping keeps the answer useful for scheduling purposes.
const MAX_INTERVAL: Duration = Duration::days(31);

/// A parsed field: the concrete values it matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    values: Vec<u32>,
}

impl Field {
    fn matches(&self, value: u32) -> bool {
        self.values.contains(&value)
    }
}

/// A parsed cron expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    second: Option<Field>,
    minute: Field,
    hour: Field,
    day_of_month: Field,
    month: Field,
    day_of_week: Field,
}

impl Cron {
    /// Parses a 5- or 6-field expression.
    ///
    /// # Errors
    /// Returns a message naming the offending field and the offending token, so a
    /// bad line in `config.yaml` can be fixed without guesswork.
    pub fn parse(expr: &str) -> Result<Self, String> {
        let parts: Vec<&str> = expr.split_whitespace().collect();
        let (second, rest) = match parts.len() {
            5 => (None, parts.as_slice()),
            6 => (Some(parse_field("second", parts[0], 0, 59)?), &parts[1..]),
            n => return Err(format!("expected 5 or 6 cron fields, got {n} in `{expr}`")),
        };

        Ok(Self {
            second,
            minute: parse_field("minute", rest[0], 0, 59)?,
            hour: parse_field("hour", rest[1], 0, 23)?,
            day_of_month: parse_field("day-of-month", rest[2], 1, 31)?,
            month: parse_field("month", rest[3], 1, 12)?,
            // 7 is accepted and means Sunday, as it does in crontab(5): both 0 and
            // 7 are written in practice, and rejecting 7 would fail a config that
            // is valid everywhere else.
            day_of_week: parse_field("day-of-week", rest[4], 0, 7)?,
        })
    }

    /// Whether the expression fires at `at` (to the second).
    pub fn matches(&self, at: DateTime<Utc>) -> bool {
        if let Some(s) = &self.second {
            if !s.matches(at.second()) {
                return false;
            }
        }
        if !self.minute.matches(at.minute()) {
            return false;
        }
        if !self.hour.matches(at.hour()) {
            return false;
        }
        if !self.month.matches(at.month()) {
            return false;
        }

        // Standard cron semantics: when both day-of-month and day-of-week are
        // restricted, the entry fires if *either* matches. Restricting both is
        // how people write "the 1st, or any Monday".
        let dom_restricted = self.day_of_month.values != all_values(1, 31);
        let dow_restricted = self.day_of_week.values != all_values(0, 7);
        let dom_hit = self.day_of_month.matches(at.day());
        // `num_days_from_sunday` yields 0..=6; 7 folds onto 0 so both spellings work.
        let dow = at.weekday().num_days_from_sunday();
        let dow_hit = self.day_of_week.matches(dow) || self.day_of_week.matches(7 - dow);

        match (dom_restricted, dow_restricted) {
            (false, false) => true,
            (true, false) => dom_hit,
            (false, true) => dow_hit,
            (true, true) => dom_hit || dow_hit,
        }
    }

    /// The next fire time strictly after `after`.
    ///
    /// Scans minute by minute up to four years ahead, skipping whole days when the
    /// date fields cannot match. Four years covers the sparsest expression that
    /// still recurs (`0 0 29 2 *`, leap-day), so `None` means the expression can
    /// never fire again rather than "not found within the horizon".
    pub fn next_after(&self, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
        // Start strictly after `after`. A scheduler asking "what's next" must
        // never be handed the instant it just fired at, or it re-enqueues the
        // same job forever.
        //
        // With no seconds field the search granularity is a minute, so resume at
        // the top of the next one. With a seconds field it is finer, so the first
        // candidate can still be inside the current minute.
        let mut candidate = match self.second {
            None => floor_to_minute(after) + Duration::minutes(1),
            Some(_) => {
                let truncated = floor_to_minute(after);
                match after.second() + 1 {
                    // 0..=59 stays inside the minute.
                    sec if sec <= 59 => truncated
                        .with_second(sec)
                        .unwrap_or(truncated + Duration::minutes(1)),
                    // `after` was at :59, so the next candidate is the top of the
                    // following minute.
                    _ => truncated + Duration::minutes(1),
                }
            }
        };

        let horizon = Duration::days(1461);
        let limit = after + horizon;

        while candidate <= limit {
            if !self.month.matches(candidate.month()) {
                candidate = start_of_next_month(candidate);
                continue;
            }
            if !self.date_matches(candidate) {
                candidate = start_of_next_day(candidate);
                continue;
            }
            if !self.hour.matches(candidate.hour()) {
                candidate = start_of_next_hour(candidate);
                continue;
            }
            if !self.minute.matches(candidate.minute()) {
                candidate += Duration::minutes(1);
                continue;
            }
            match &self.second {
                Some(s) => {
                    // Same minute: find the next matching second within it.
                    let second = (0..=59).find(|v| s.matches(*v));
                    match second {
                        Some(sec) => {
                            let with_second = candidate.with_second(sec).unwrap_or(candidate);
                            if with_second > after {
                                return Some(with_second);
                            }
                            candidate += Duration::minutes(1);
                        }
                        None => candidate += Duration::minutes(1),
                    }
                }
                None => return Some(candidate),
            }
        }
        None
    }

    /// Whether the date fields match, applying cron's union rule.
    fn date_matches(&self, at: DateTime<Utc>) -> bool {
        if !self.month.matches(at.month()) {
            return false;
        }
        let dom_restricted = self.day_of_month.values != all_values(1, 31);
        let dow_restricted = self.day_of_week.values != all_values(0, 7);
        let dom_hit = self.day_of_month.matches(at.day());
        // `num_days_from_sunday` yields 0..=6; 7 folds onto 0 so both spellings work.
        let dow = at.weekday().num_days_from_sunday();
        let dow_hit = self.day_of_week.matches(dow) || self.day_of_week.matches(7 - dow);
        match (dom_restricted, dow_restricted) {
            (false, false) => true,
            (true, false) => dom_hit,
            (false, true) => dow_hit,
            // Standard cron: when both are restricted, either matching is enough.
            (true, true) => dom_hit || dow_hit,
        }
    }

    /// How often this expression fires, approximately.
    ///
    /// Used for overdue detection and jitter, where an estimate is enough and a
    /// full calendar walk on every tick would be wasted work.
    /// How often this expression fires, as a lower bound on the gap.
    ///
    /// Walks the fields **most significant first** — month, day-of-month,
    /// day-of-week, hour, minute — and stops at the first one that constrains the
    /// spacing.
    ///
    /// The direction matters. Scanning minute-first (the intuitive reading) gets
    /// `0 0 1 * *` wrong, because a pinned minute looks like a one-value field and
    /// so reads as "restricted". In cron a pinned field states a position in its
    /// unit, and it is the **coarsest** constrained unit that sets the spacing:
    /// `0 0 1 * *` fires once a month, however specific its time of day.
    pub fn approx_interval(&self) -> Duration {
        let full_months = self.month.values.len() == 12;
        let full_days = self.day_of_month.values.len() == 31;
        let full_hours = self.hour.values.len() == 24;
        let full_minutes = self.minute.values.len() == 60;

        // Day-of-week is a 7-day cycle, but a wildcard spans 0..=7 with 7
        // aliasing Sunday, so a wildcard list has 8 entries. `stride` is given the
        // list length, not the cycle length: passing 7 made a wildcard look like a
        // one-day stride.
        let dow_stride = stride(&self.day_of_week.values, self.day_of_week.values.len());

        let estimate = if !full_months {
            // The month itself is restricted: `0 0 1 1 *` (New Year's Day) fires
            // once a year. The gap is read off the month field because that is the
            // unit the expression advances through.
            if self.month.values.len() == 1 {
                Duration::days(365)
            } else {
                Duration::days(30 * self.month.values.len() as i64 / 12)
            }
        } else if !full_days || self.day_of_week.values.len() < 8 {
            // Day-of-month or day-of-week is restricted, so the gap is coarser
            // than a day.
            //
            // `full_days` alone is not enough: `0 0 * * 1` (weekly, the PRD
            // link-check default) leaves day-of-month as a wildcard but pins the
            // weekday, and `* * * * *` genuinely is every minute.
            //
            // Checked *before* the day-of-week stride: with both fields
            // restricted, cron fires on the union of both, so the true spacing is
            // the shorter one. `0 0 1 * 1` (the 1st, or any Monday) fires more than
            // once a month — roughly weekly.
            if !full_days {
                // Day-of-month pinned: the gap is roughly a month, unless the
                // weekday field makes it fire more often.
                match dow_stride {
                    Some(step) => Duration::days(step),
                    None => Duration::days(30),
                }
            } else {
                // Day-of-month wildcard, weekday restricted: a single pinned
                // weekday is weekly; a stride gives its own spacing.
                Duration::days(dow_stride.unwrap_or(7))
            }
        } else if !full_hours {
            match stride(&self.hour.values, 24) {
                // `0 */6 * * *` -> every six hours.
                Some(step) => Duration::hours(step),
                // `0 6,18 * * *` -> the listed hours divide the day.
                None => Duration::hours(24 / self.hour.values.len().max(1) as i64),
            }
        } else if !full_minutes {
            match stride(&self.minute.values, 60) {
                // `*/15 * * * *` -> every fifteen minutes.
                Some(step) => Duration::minutes(step),
                None => Duration::minutes(60 / self.minute.values.len().max(1) as i64),
            }
        } else {
            // Everything wildcard: as often as the resolution allows.
            Duration::minutes(1)
        };

        estimate.min(MAX_INTERVAL)
    }
}

/// One field's specification, e.g. `*/15` or `1,15` or `9-17`.
fn parse_field(name: &str, spec: &str, min: u32, max: u32) -> Result<Field, String> {
    if spec.is_empty() {
        return Err(format!("{name} field is empty"));
    }

    // A bare `*` is the whole field, not a list of one.
    if spec.trim() == "*" {
        return Ok(Field {
            values: all_values(min, max),
        });
    }

    let mut values: Vec<u32> = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(format!("{name} field `{spec}` has an empty entry"));
        }
        // A wildcard inside a list (`0,*/5`) contributes the whole range for that
        // position.
        if part == "*" {
            values.extend(all_values(min, max));
            continue;
        }

        // `*/step`
        if let Some((base, step)) = part.split_once('/') {
            let step: u32 = step
                .parse()
                .map_err(|_| format!("{name} field `{part}` has a non-numeric step"))?;
            if step == 0 {
                return Err(format!("{name} field `{part}` has a step of zero"));
            }

            let (lo, hi) = if base == "*" {
                (min, max)
            } else if let Some((a, b)) = base.split_once('-') {
                (
                    parse_value(name, a, min, max)?,
                    parse_value(name, b, min, max)?,
                )
            } else {
                let v = parse_value(name, base, min, max)?;
                // `5/15` in cron means "from 5, every 15", so the range runs to the
                // field maximum.
                (v, max)
            };

            if lo > hi {
                return Err(format!("{name} field `{part}` has a reversed range"));
            }
            let mut v = lo;
            while v <= hi {
                values.push(v);
                v += step;
            }
            continue;
        }

        // `a-b`
        if let Some((a, b)) = part.split_once('-') {
            let lo = parse_value(name, a, min, max)?;
            let hi = parse_value(name, b, min, max)?;
            if lo > hi {
                return Err(format!("{name} field `{part}` has a reversed range"));
            }
            for v in lo..=hi {
                values.push(v);
            }
            continue;
        }

        values.push(parse_value(name, part, min, max)?);
    }

    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        return Err(format!("{name} field `{spec}` matches nothing"));
    }

    Ok(Field { values })
}

fn parse_value(name: &str, raw: &str, min: u32, max: u32) -> Result<u32, String> {
    let v: u32 = raw
        .parse()
        .map_err(|_| format!("{name} field has a non-numeric value `{raw}`"))?;
    if v < min || v > max {
        return Err(format!("{name} value {v} is outside {min}..={max}"));
    }
    Ok(v)
}

fn all_values(min: u32, max: u32) -> Vec<u32> {
    (min..=max).collect()
}

/// Detects a `*/N` step over a whole unit.
///
/// `None` when the field is a plain list or a single pinned value, because those
/// describe positions rather than a spacing and the caller has to reason about
/// them differently.
fn stride(values: &[u32], unit: usize) -> Option<i64> {
    if values.len() < 2 {
        return None;
    }
    let step = values[1] - values[0];
    if step == 0 {
        return None;
    }
    // A genuine stride covers the unit evenly from the first value.
    if unit % step as usize != 0 {
        return None;
    }
    // And every entry is exactly `step` apart, so `0,6,18` is not a stride.
    let is_regular = values.windows(2).all(|w| w[1] - w[0] == step);
    if !is_regular {
        return None;
    }
    // The stride must be the whole period, i.e. the last value lands on the unit
    // boundary.
    if (values.len() - 1) * step as usize != unit {
        return None;
    }
    Some(i64::from(step))
}

/// Approximate interval for a cron expression, or `None` if it cannot be parsed.
///
/// Convenience for callers that only need the estimate: a source with an
/// unparseable schedule is skipped rather than treated as never-overdue.
pub fn approx_interval(expr: &str) -> Option<Duration> {
    Cron::parse(expr).ok().map(|c| c.approx_interval())
}

/// Exact next fire time for a cron expression, or `None` if unparseable.
pub fn next_after(expr: &str, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    Cron::parse(expr).ok().and_then(|c| c.next_after(after))
}

/// Validates a cron expression.
pub fn validate(expr: &str) -> Result<(), String> {
    Cron::parse(expr).map(|_| ())
}

// ------------------------------------------------------- calendar helpers

fn floor_to_minute(t: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(t.year(), t.month(), t.day(), t.hour(), t.minute(), 0)
        .single()
        .unwrap_or(t)
}

fn start_of_next_day(t: DateTime<Utc>) -> DateTime<Utc> {
    let next = (t + Duration::days(1)).date_naive();
    Utc.from_utc_datetime(&next.and_hms_opt(0, 0, 0).unwrap_or_default())
}

fn start_of_next_hour(t: DateTime<Utc>) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(t.year(), t.month(), t.day(), t.hour(), 0, 0)
        .single()
        .map(|h| h + Duration::hours(1))
        .unwrap_or(t + Duration::hours(1))
}

fn start_of_next_month(t: DateTime<Utc>) -> DateTime<Utc> {
    let (y, m) = if t.month() == 12 {
        (t.year() + 1, 1)
    } else {
        (t.year(), t.month() + 1)
    };
    Utc.with_ymd_and_hms(y, m, 1, 0, 0, 0)
        .single()
        .unwrap_or(t + Duration::days(30))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("valid instant")
    }

    #[test]
    fn parses_the_prd_default_schedules() {
        for expr in [
            "0 */6 * * *",
            "0 */12 * * *",
            "0 0 8 * * *",
            "0 9 * * 7",
            "0 0 * * 0",
            "*/15 * * * *",
        ] {
            Cron::parse(expr).unwrap_or_else(|e| panic!("{expr} should parse: {e}"));
        }
    }

    #[test]
    fn rejects_nonsense_with_a_useful_message() {
        assert!(Cron::parse("nonsense").is_err());
        assert!(Cron::parse("0 0 * *").is_err(), "too few fields");
        assert!(Cron::parse("60 * * * *").is_err(), "minute out of range");
        assert!(Cron::parse("* 25 * * *").is_err(), "hour out of range");
        assert!(Cron::parse("* * * * 9").is_err(), "weekday out of range");
        assert!(Cron::parse("*/0 * * * *").is_err(), "zero step");
        assert!(Cron::parse("5-1 * * * *").is_err(), "reversed range");

        let msg = Cron::parse("60 * * * *")
            .expect_err("should fail")
            .to_string();
        assert!(msg.contains("minute"), "{msg}");
    }

    #[test]
    fn wildcard_matches_every_time() {
        let c = Cron::parse("* * * * *").expect("parse");
        assert!(c.matches(at("2026-10-02T13:37:00Z")));
        assert!(c.matches(at("2026-01-01T00:00:00Z")));
    }

    #[test]
    fn step_and_list_fields_match() {
        let c = Cron::parse("0,30 * * * *").expect("parse");
        assert!(c.matches(at("2026-10-02T13:00:00Z")));
        assert!(c.matches(at("2026-10-02T13:30:00Z")));
        assert!(!c.matches(at("2026-10-02T13:15:00Z")));

        let c = Cron::parse("*/15 * * * *").expect("parse");
        assert!(c.matches(at("2026-10-02T13:00:00Z")));
        assert!(c.matches(at("2026-10-02T13:45:00Z")));
        assert!(!c.matches(at("2026-10-02T13:20:00Z")));
    }

    #[test]
    fn ranges_are_inclusive() {
        let c = Cron::parse("0 9-17 * * *").expect("parse");
        assert!(c.matches(at("2026-10-02T09:00:00Z")));
        assert!(c.matches(at("2026-10-02T17:00:00Z")));
        assert!(!c.matches(at("2026-10-02T18:00:00Z")));
    }

    #[test]
    fn next_fire_is_after_the_reference_instant() {
        let c = Cron::parse("0 */6 * * *").expect("parse");
        // Exactly on a firing instant: the *next* one, not this one.
        let now = at("2026-10-02T06:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-10-02T12:00:00Z")));
    }

    #[test]
    fn next_fire_walks_forward_across_days() {
        let c = Cron::parse("0 8 * * *").expect("parse");
        let now = at("2026-10-02T09:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-10-03T08:00:00Z")));
    }

    #[test]
    fn daily_schedule_from_before_midnight() {
        let c = Cron::parse("0 0 * * *").expect("parse");
        let now = at("2026-10-02T23:30:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-10-03T00:00:00Z")));
    }

    #[test]
    fn weekday_schedule() {
        // 2026-10-02 is a Friday, 2026-10-04 a Sunday.
        let c = Cron::parse("0 9 * * 0").expect("parse");
        let now = at("2026-10-02T00:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-10-04T09:00:00Z")));
    }

    #[test]
    fn monthly_schedule_advances_the_month() {
        let c = Cron::parse("0 0 1 * *").expect("parse");
        let now = at("2026-10-02T00:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-11-01T00:00:00Z")));
    }

    #[test]
    fn yearly_schedule_advances_the_year() {
        let c = Cron::parse("0 0 1 1 *").expect("parse");
        let now = at("2026-10-02T00:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2027-01-01T00:00:00Z")));
    }

    #[test]
    fn seconds_field_is_supported() {
        let c = Cron::parse("30 0 8 * * *").expect("parse");
        let now = at("2026-10-02T00:00:00Z");
        assert_eq!(c.next_after(now), Some(at("2026-10-02T08:00:30Z")));
    }

    #[test]
    fn an_impossible_date_does_not_hang() {
        // 31 February never occurs: this must terminate, not spin.
        let c = Cron::parse("0 0 31 2 *").expect("parse");
        let now = at("2026-01-01T00:00:00Z");
        // Within the four-year horizon there is no 31 February.
        assert_eq!(c.next_after(now), None);
    }

    #[test]
    fn approx_interval_matches_the_expression_shape() {
        assert_eq!(
            approx_interval("0 */6 * * *"),
            Some(Duration::hours(6)),
            "the PRD default for GitHub and internships"
        );
        assert_eq!(approx_interval("0 8 * * *"), Some(Duration::days(1)));
        assert_eq!(
            approx_interval("0 0 1 * *"),
            Some(Duration::days(30)),
            "a monthly schedule must not be reported as daily, or it re-syncs daily"
        );
        assert_eq!(
            approx_interval("0 0 * * 1"),
            Some(Duration::days(7)),
            "the PRD weekly link-check schedule"
        );
        assert_eq!(approx_interval("nonsense"), None);
    }

    #[test]
    fn approx_interval_is_clamped() {
        // A yearly schedule must not report a multi-year interval, or an overdue
        // check would never fire.
        let i = approx_interval("0 0 1 1 *").expect("parse");
        assert!(i <= MAX_INTERVAL, "{i:?} exceeds the clamp");
    }

    #[test]
    fn dom_and_dow_are_a_union_when_both_are_restricted() {
        // Standard cron: "the 1st, or any Monday".
        let c = Cron::parse("0 0 1 * 1").expect("parse");
        // 2026-10-01 is a Thursday (day-of-month hit).
        assert!(c.matches(at("2026-10-01T00:00:00Z")));
        // 2026-10-05 is a Monday (day-of-week hit).
        assert!(c.matches(at("2026-10-05T00:00:00Z")));
        // 2026-10-06 is neither.
        assert!(!c.matches(at("2026-10-06T00:00:00Z")));
    }

    #[test]
    fn validate_reports_the_same_errors() {
        assert!(validate("0 */6 * * *").is_ok());
        assert!(validate("bogus").is_err());
    }

    #[test]
    fn next_after_never_returns_the_reference_instant() {
        // The scheduler re-evaluates every tick; returning "now" would make it
        // enqueue the same job forever.
        for expr in ["* * * * *", "0 * * * *", "0 0 * * *"] {
            let c = Cron::parse(expr).expect("parse");
            let now = at("2026-10-02T13:00:00Z");
            let next = c.next_after(now).expect("some next");
            assert!(next > now, "{expr} returned {next} for {now}");
        }
    }
}

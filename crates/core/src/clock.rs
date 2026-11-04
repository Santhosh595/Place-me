//! The one place "what time is it" is answered.
//!
//! Every date calculation in the backend goes through [`ReferenceClock`]. That
//! sounds like ceremony for something as simple as `Utc::now()`, and it was not
//! — the reason it exists is that before this there were three separate answers:
//!
//!   * `AppState::now()` — the instant, UTC.
//!   * `AppState::today()` — that instant converted to the profile timezone.
//!   * `view::days_left` — given a date by whoever called it.
//!
//! Those agree today and drift the moment one of them is changed, which is how a
//! dashboard ends up saying "3 days left" on the same screen that says
//! "closes in 4". A `days_left` that disagrees with a closing-soon count is not
//! a rounding difference; one of the two is lying to the user.
//!
//! # `APP_REF_DATE`
//!
//! Overrides "now" for tests only. Without it, a test that seeds an item
//! "2 days from now" and asserts `daysLeft == 2` fails at midnight, on a leap
//! day, in any month whose length differs from the fixture's — a test suite that
//! reports a failure that is really the calendar moving.
//!
//! Deliberately restrictive, and the restrictions are the security property:
//!
//! * The name is `APP_REF_DATE`, not `CAREER_OS_*`, because it is *not* a
//!   deployment configuration option. It is a test seam. Anything matching the
//!   project's real env prefix is something an operator can set in production by
//!   accident, and a production server that thinks it is in 2021 is worse than
//!   one that is nine hours off.
//! * It is only honoured when the process looks like a test: `cfg!(debug_assertions)`
//!   must hold, or the value is ignored entirely. A release binary -- the thing
//!   that actually serves users -- cannot be made to lie about the date.
//!
//! See `tests/reference_clock.rs` for the mutation evidence that the override
//! actually does what this says.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

/// A point in time to answer "now" from.
///
/// Constructing one from a config gives the real clock. Constructing one in a
/// test with [`ReferenceClock::fixed`] gives a deterministic one. Both satisfy
/// the same [`Clock`] trait, so nothing downstream can tell which it got.
#[derive(Debug, Clone, Copy)]
pub struct ReferenceClock {
    /// `None` means "ask the system clock". `Some` is a pinned instant.
    fixed: Option<DateTime<Utc>>,
    tz: Tz,
}

impl ReferenceClock {
    /// The production clock: the system instant, read in `tz`.
    pub fn system(tz: Tz) -> Self {
        Self { fixed: None, tz }
    }

    /// A pinned clock, for tests.
    ///
    /// Deliberately always available, including in release builds: a test that
    /// can only run in debug mode is a test that does not run. The *environment
    /// variable* is the part that is restricted, not this constructor, because
    /// the constructor is only reachable from code a test already controls.
    pub fn fixed(at: DateTime<Utc>, tz: Tz) -> Self {
        Self {
            fixed: Some(at),
            tz,
        }
    }

    /// Reads `APP_REF_DATE`, if this is a debug build and the value parses.
    ///
    /// Returns `None` otherwise. The caller then gets a [`ReferenceClock::system`].
    pub fn from_env(tz: Tz) -> Self {
        match Self::env_override() {
            Some(at) => Self::fixed(at, tz),
            None => Self::system(tz),
        }
    }

    /// The override itself, isolated so it can be tested directly.
    fn env_override() -> Option<DateTime<Utc>> {
        if !cfg!(debug_assertions) {
            return None;
        }
        let raw = std::env::var("APP_REF_DATE").ok()?;
        parse_ref_date(&raw)
    }

    /// The instant, UTC.
    pub fn now(&self) -> DateTime<Utc> {
        self.fixed.unwrap_or_else(Utc::now)
    }

    /// The calendar date in the profile timezone.
    ///
    /// This is what "today" means everywhere in this project. Not the UTC date:
    /// for a user in `Asia/Kolkata` the UTC date is wrong for five and a half
    /// hours every day, which is long enough to make a deadline appear to be
    /// tomorrow when it closes tonight.
    pub fn today(&self) -> NaiveDate {
        self.now().with_timezone(&self.tz).date_naive()
    }

    /// The timezone this clock reports dates in.
    pub fn timezone(&self) -> Tz {
        self.tz
    }

    /// Whether this clock is pinned. For assertions that must not silently pass
    /// against the real clock.
    pub fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }
}

/// Parses `APP_REF_DATE`.
///
/// Accepts a full RFC3339 instant (`2026-10-05T09:30:00Z`) or a bare date
/// (`2026-10-05`), which is interpreted as midnight **UTC**. A bare date is the
/// convenient form for a test that seeds "2 days out" and does not care about
/// the hour, and choosing UTC rather than local for it is deliberate: a test that
/// means a specific calendar day should say so unambiguously, not inherit
/// whichever machine ran it.
fn parse_ref_date(raw: &str) -> Option<DateTime<Utc>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.with_timezone(&Utc));
    }

    // `2026-10-05` or `2026-10-05T00:00:00` (no offset).
    let naive = chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
        .or_else(|_| {
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(|d| d.and_hms_opt(0, 0, 0).expect("midnight is valid"))
        })
        .ok()?;

    Some(Utc.from_utc_datetime(&naive))
}

/// Whole days from `today` to `target`, signed.
///
/// The one definition used by every surface. Unclamped on purpose:
///
/// * positive — days remaining
/// * `0` — due today
/// * negative — overdue, and the magnitude is how overdue
///
/// Clamping overdue to `0` would merge "closes tonight" with "closed last week",
/// and those need opposite visual treatment.
pub fn days_between(today: NaiveDate, target: NaiveDate) -> i64 {
    (target - today).num_days()
}

/// Whether a deadline falls inside the closing-soon window.
///
/// The single definition of "closing soon", shared by the list, the count, the
/// digest and the weekly report. Inclusive of the window's far edge: an item
/// closing exactly `days` out is closing soon, not closing later.
pub fn is_closing_soon(today: NaiveDate, deadline: NaiveDate, days: i64) -> bool {
    let delta = days_between(today, deadline);
    // Expired items are not "closing soon" even though their delta is inside the
    // window from below. A negative delta means it already closed.
    delta >= 0 && delta <= days.max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `at(2026, 10, 5, 9, 30)` -- minutes are a parameter because a helper that
    /// silently floors them turns any minute-sensitive assertion into a lie.
    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    #[test]
    fn an_rfc3339_override_parses() {
        assert_eq!(
            parse_ref_date("2026-10-05T09:30:00Z"),
            Some(at(2026, 10, 5, 9, 30))
        );
    }

    #[test]
    fn a_bare_date_is_midnight_utc() {
        assert_eq!(parse_ref_date("2026-10-05"), Some(at(2026, 10, 5, 0, 0)));
    }

    #[test]
    fn a_date_with_an_offset_is_converted_to_utc() {
        // 05:30 +05:30 is midnight UTC on the 5th.
        assert_eq!(
            parse_ref_date("2026-10-05T05:30:00+05:30"),
            Some(at(2026, 10, 5, 0, 0))
        );
    }

    #[test]
    fn garbage_is_rejected_rather_than_defaulted() {
        // Defaulting a typo to "now" would silently un-pin a test and make it
        // pass for the wrong reason.
        for bad in ["", "   ", "not-a-date", "2026-13-45", "05/10/2026"] {
            assert_eq!(parse_ref_date(bad), None, "{bad:?} must not parse");
        }
    }

    #[test]
    fn a_fixed_clock_answers_today_in_its_own_timezone() {
        // 20:00 UTC on the 4th is already the 5th in Kolkata (UTC+5:30).
        let clock = ReferenceClock::fixed(at(2026, 10, 4, 20, 0), "Asia/Kolkata".parse().unwrap());
        assert_eq!(clock.today(), NaiveDate::from_ymd_opt(2026, 10, 5).unwrap());
        // ...and still the 4th in UTC.
        let utc_clock = ReferenceClock::fixed(at(2026, 10, 4, 20, 0), chrono_tz::UTC);
        assert_eq!(
            utc_clock.today(),
            NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()
        );
    }

    #[test]
    fn days_between_is_signed_and_counts_whole_days() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        assert_eq!(days_between(today, today), 0, "due today is 0");
        assert_eq!(
            days_between(today, NaiveDate::from_ymd_opt(2026, 10, 7).unwrap()),
            2
        );
        assert_eq!(
            days_between(today, NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()),
            -3,
            "overdue is negative, not clamped"
        );
    }

    #[test]
    fn closing_soon_includes_the_far_edge_and_excludes_expired() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 10, d).unwrap();

        assert!(is_closing_soon(today, day(5), 7), "due today");
        assert!(is_closing_soon(today, day(12), 7), "exactly on the edge");
        assert!(!is_closing_soon(today, day(13), 7), "one day past the edge");
        assert!(
            !is_closing_soon(today, day(4), 7),
            "expired is not closing soon, however close"
        );
    }

    #[test]
    fn a_zero_window_means_only_today() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        assert!(is_closing_soon(today, today, 0));
        assert!(!is_closing_soon(
            today,
            NaiveDate::from_ymd_opt(2026, 10, 6).unwrap(),
            0
        ));
    }
}

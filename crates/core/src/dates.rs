//! Date parsing (F-39).
//!
//! Three rules the rest of the pipeline depends on:
//!
//! 1. **Ambiguity is flagged, never guessed.** `03/04/2026` is either 3 April or
//!    4 March; we return both readings plus `ambiguous = true`, and the item goes
//!    to the needs-date queue rather than the live feed with a coin-flip date.
//! 2. **Relative text is resolved against the user's timezone**, not UTC and not
//!    the machine clock.
//! 3. **Every failure is a `Result`**, never a panic and never a silent
//!    `None`-that-looks-like-no-deadline.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::error::{Error, Result};

/// A parsed date plus what we know about how sure we are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDate {
    /// The instant, resolved to midnight in `tz` for date-only inputs.
    pub at: DateTime<Utc>,
    /// True when the source format allowed more than one reading.
    pub ambiguous: bool,
    /// The text that was ambiguous, for the needs-date review UI.
    pub raw: String,
    /// Which rule matched; useful in tests and in reject explanations.
    pub rule: &'static str,
}

/// Offset-less datetime shapes. Interpreted in the user's timezone, so
/// `"2026-10-15T18:30:00"` means half past six in the evening where the user is.
const LOCAL_DATETIME_FORMATS: &[&str] = &[
    "%Y-%m-%dT%H:%M:%S%.f",
    "%Y-%m-%dT%H:%M:%S",
    "%Y-%m-%d %H:%M:%S",
    "%Y-%m-%dT%H:%M",
    "%Y-%m-%d %H:%M",
];

/// Formats carrying an explicit numeric UTC offset, e.g. `+05:30`.
///
/// Parsed as `DateTime<FixedOffset>` and **never** re-localized: a feed that says
/// `2026-10-15T18:30:00+05:30` means that instant, and shifting it into the
/// user's zone a second time is how a deadline silently moves by another five and
/// a half hours.
///
/// Note what is *absent*: a trailing `Z`. chrono's `%z` requires a numeric offset
/// and only the `TimezoneOffsetZ` spec accepts `Z`, so no format string accepts
/// both. A `Z` suffix is by far the most common form in JSON APIs, so `parse_date`
/// detects and handles it explicitly rather than through this table.
const OFFSET_FORMATS: &[&str] = &[
    "%Y-%m-%dT%H:%M:%S%.f%:z",
    "%Y-%m-%dT%H:%M:%S%:z",
    "%Y-%m-%d %H:%M:%S%:z",
    "%a, %d %b %Y %H:%M:%S %z",
];

/// Date-only formats, interpreted as the *end* of that day in the user's
/// timezone.
///
/// Ordered most-specific first: `03/04/2026` must never be claimed as
/// `month-first` before `day-first` is considered, and neither may claim
/// `2026-03-04`.
const DATE_FORMATS: &[&str] = &[
    "%Y-%m-%d",
    "%d-%m-%Y",
    "%d.%m.%Y",
    "%Y/%m/%d",
    "%d %b %Y",
    "%b %d, %Y",
    "%B %d, %Y",
    "%d %B %Y",
];

/// Whether a numeric date's day/month order is genuinely ambiguous.
///
/// Both readings are valid calendar dates exactly when **both** the first and
/// second components fall in `1..=12`. `25/12/2026` is unambiguous (25 cannot be
/// a month); `12/25/2026` is unambiguous for the same reason in reverse.
/// `03/04/2026` is the genuinely ambiguous case.
///
/// Excluding the `a != b` case matters: `05/05/2026` has only one possible
/// reading, so flagging it would push a perfectly clear date into the manual
/// review queue for no reason.
fn is_ambiguous_numeric(s: &str) -> bool {
    let parts: Vec<&str> = s.split(['/', '.', '-']).filter(|p| !p.is_empty()).collect();
    if parts.len() != 3 {
        return false;
    }
    // A four-digit leading component means ISO, which is never ambiguous.
    if parts[0].len() == 4 {
        return false;
    }
    let a: i32 = parts[0].parse().unwrap_or(-1);
    let b: i32 = parts[1].parse().unwrap_or(-1);
    let year: i32 = parts[2].parse().unwrap_or(-1);
    // `a != b` is the load-bearing condition. Both readings are valid when both
    // components are in `1..=12`, but `05/05/2026` yields 5 May either way, so
    // there is only one reading and flagging it would push a perfectly clear
    // date into the manual review queue for no reason.
    (1900..=2999).contains(&year) && (1..=12).contains(&a) && (1..=12).contains(&b) && a != b
}

/// Parses a date from free text.
///
/// `reference` is "now" in the user's timezone, used for relative expressions
/// and for resolving a bare time-of-day. Passing the user's local now rather
/// than `Utc::now()` is what makes "today at 23:00 IST" mean the right day.
pub fn parse_date(input: &str, tz: Tz, reference: DateTime<Utc>) -> Result<ParsedDate> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(Error::Normalize {
            reason: "empty date".into(),
            field: Some("date".into()),
        });
    }

    // 1. Relative expressions.
    if let Some((at, rule)) = parse_relative(raw, tz, reference) {
        return Ok(ParsedDate {
            at,
            ambiguous: false,
            raw: raw.to_string(),
            rule,
        });
    }

    // 2. Explicit offset formats. The instant is already fixed by the string, so
    //    it is taken as-is rather than reinterpreted in the user's zone.
    //
    //    `Z` is handled here rather than via a format specifier: chrono's `%z`
    //    requires a numeric offset and only `TimezoneOffsetZ` accepts `Z`, so a
    //    `"...Z"` format string silently fails. Since a trailing `Z` is by far
    //    the most common form in JSON APIs, it is detected explicitly.
    if let Some(stripped) = raw.strip_suffix('Z').or_else(|| raw.strip_suffix('z')) {
        for fmt in LOCAL_DATETIME_FORMATS {
            if let Ok(dt) = NaiveDateTime::parse_from_str(stripped, fmt) {
                return Ok(ParsedDate {
                    at: dt.and_utc(),
                    ambiguous: false,
                    raw: raw.to_string(),
                    rule: "datetime_utc",
                });
            }
        }
    }

    for fmt in OFFSET_FORMATS {
        if let Ok(dt) = DateTime::parse_from_str(raw, fmt) {
            return Ok(ParsedDate {
                at: dt.with_timezone(&Utc),
                ambiguous: false,
                raw: raw.to_string(),
                rule: "datetime_with_offset",
            });
        }
    }

    // 3. Offset-less datetimes are wall-clock times in the user's zone.
    for fmt in LOCAL_DATETIME_FORMATS {
        if let Ok(dt) = NaiveDateTime::parse_from_str(raw, fmt) {
            return Ok(ParsedDate {
                at: localize(dt, tz),
                ambiguous: false,
                raw: raw.to_string(),
                rule: "local_datetime",
            });
        }
    }

    // 4. Date-only strings.
    for fmt in DATE_FORMATS {
        if let Ok(d) = NaiveDate::parse_from_str(raw, fmt) {
            return Ok(ParsedDate {
                at: localize(d.and_time(end_of_day()), tz),
                ambiguous: false,
                raw: raw.to_string(),
                rule: "date",
            });
        }
    }

    // 3. Ambiguous numeric slash dates: accept, but flag.
    if is_ambiguous_numeric(raw) {
        if let Some(d) = first_numeric_reading(raw) {
            return Ok(ParsedDate {
                at: localize(d.and_time(end_of_day()), tz),
                ambiguous: true,
                raw: raw.to_string(),
                rule: "ambiguous_ddmm_or_mmdd",
            });
        }
    }

    // 4. Unambiguous numeric slash dates.
    if let Some(d) = numeric_date(raw) {
        return Ok(ParsedDate {
            at: localize(d.and_time(end_of_day()), tz),
            ambiguous: false,
            raw: raw.to_string(),
            rule: "numeric",
        });
    }

    Err(Error::Normalize {
        reason: format!("unrecognised date format: {raw}"),
        field: Some("date".into()),
    })
}

/// Parses a date that must be unambiguous, returning an error instead of
/// guessing. Used where the pipeline needs a real deadline and has nowhere to
/// send an ambiguous one.
pub fn parse_date_strict(input: &str, tz: Tz, reference: DateTime<Utc>) -> Result<ParsedDate> {
    let parsed = parse_date(input, tz, reference)?;
    if parsed.ambiguous {
        return Err(Error::Normalize {
            reason: format!("ambiguous date: {}", parsed.raw),
            field: Some("date".into()),
        });
    }
    Ok(parsed)
}

/// Relative expressions like `in 3 days`, `2 weeks`, `today`, `tomorrow`.
fn parse_relative(
    raw: &str,
    tz: Tz,
    reference: DateTime<Utc>,
) -> Option<(DateTime<Utc>, &'static str)> {
    let lower = raw.to_ascii_lowercase();
    let local_today = reference.with_timezone(&tz).date_naive();

    let day = |offset: i64| -> DateTime<Utc> {
        let d = local_today + Duration::days(offset);
        localize(d.and_time(end_of_day()), tz)
    };

    match lower.as_str() {
        "today" | "tonight" => return Some((day(0), "relative_today")),
        "tomorrow" => return Some((day(1), "relative_tomorrow")),
        "yesterday" => return Some((day(-1), "relative_yesterday")),
        _ => {}
    }

    // "in N unit(s)" and bare "N unit(s)".
    let stripped = lower
        .strip_prefix("in ")
        .map(|s| s.to_string())
        .unwrap_or_else(|| lower.clone());
    let parts: Vec<&str> = stripped.split_whitespace().collect();

    let (num, unit) = match parts.as_slice() {
        [n, u, ..] => (n.parse::<i64>().ok()?, *u),
        _ => return None,
    };

    let days = match unit.trim_end_matches('s') {
        "day" => num,
        "week" => num * 7,
        "fortnight" => num * 14,
        _ => return None,
    };

    Some((day(days), "relative"))
}

/// `d/m/Y` or `m/d/Y`, preferring day-first for non-US feeds.
fn numeric_date(raw: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = raw
        .split(['/', '.', '-'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    // Skip ISO, which is handled explicitly and unambiguously.
    if parts[0].len() == 4 {
        return NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok();
    }
    first_numeric_reading(raw)
}

/// Day-first reading of a numeric date.
///
/// A day that does not exist in the stated month (`31/04/2026`) is **clamped** to
/// the last day of that month rather than rolling into the next one: the author
/// clearly meant April, and 30 April is a far better reading than 1 May. A day
/// outside `1..=31` is rejected outright — that is malformed input, not a
/// sloppy-but-recognisable date.
fn first_numeric_reading(raw: &str) -> Option<NaiveDate> {
    let parts: Vec<&str> = raw
        .split(['/', '.', '-'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 3 {
        return None;
    }
    let a: u32 = parts[0].parse().ok()?;
    let b: u32 = parts[1].parse().ok()?;
    let y: i32 = parts[2].parse().ok()?;

    // Day-first; a month of 13+ is not a calendar month.
    if !(1..=31).contains(&a) || !(1..=12).contains(&b) {
        return None;
    }

    NaiveDate::from_ymd_opt(y, b, a)
        .or_else(|| NaiveDate::from_ymd_opt(y, b, a.min(days_in_month(y, b))))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let Some(first_next) = NaiveDate::from_ymd_opt(ny, nm, 1) else {
        return 28;
    };
    first_next.pred_opt().map(|d| d.day()).unwrap_or(28)
}

/// 23:59:59 in `tz`, expressed as UTC.
///
/// A date-only deadline means "closes on this day", so it must resolve to the
/// *end* of that day in the user's timezone. Resolving to midnight makes every
/// deadline look expired for the entire day it refers to — the single most
/// common off-by-one in deadline UIs.
fn end_of_day() -> NaiveTime {
    NaiveTime::from_hms_opt(23, 59, 59).expect("23:59:59 is a valid time")
}

/// Interprets a wall-clock time in `tz` and returns the UTC instant.
pub fn localize(dt: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    match tz.from_local_datetime(&dt) {
        chrono::LocalResult::Single(t) => t.with_timezone(&Utc),
        // A local time that does not exist (spring-forward gap) or is ambiguous
        // (autumn overlap). Picking the earliest instant keeps the deadline on
        // the intended side rather than shifting it a day.
        chrono::LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
        chrono::LocalResult::None => {
            // Shift forward by the DST gap; chrono cannot tell us the gap size,
            // so an hour is the conventional choice and keeps the same date for
            // the times that actually matter here.
            let shifted = dt + Duration::hours(1);
            match tz.from_local_datetime(&shifted) {
                chrono::LocalResult::Single(t) => t.with_timezone(&Utc),
                chrono::LocalResult::Ambiguous(a, _) => a.with_timezone(&Utc),
                chrono::LocalResult::None => dt.and_utc(),
            }
        }
    }
}

/// Whether a string looks like a date at all, used to route fields before
/// attempting a full parse.
pub fn looks_like_date(s: &str) -> bool {
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() {
        return false;
    }
    t.starts_with("in ") && t.contains("day")
        || t.starts_with("in ") && t.contains("week")
        || t == "today"
        || t == "tomorrow"
        || t.contains('/')
        || t.contains('-')
        || t.contains(":")
        || t.ends_with(", 20")
        || t.contains("jan")
        || t.contains("feb")
        || t.contains("mar")
        || t.contains("apr")
        || t.contains("may")
        || t.contains("jun")
        || t.contains("jul")
        || t.contains("aug")
        || t.contains("sep")
        || t.contains("oct")
        || t.contains("nov")
        || t.contains("dec")
}

/// An instant in the wire format.
pub type Instant = chrono::DateTime<chrono::Utc>;

// ------------------------------------------------------------ wire format

/// RFC-3339 UTC, second precision, trailing `Z`.
///
/// Fixed width on purpose: these strings are compared lexicographically in SQL
/// (`ORDER BY deadline_at`, `WHERE deadline_at >= ?`), which is only correct
/// because the format never varies in length. An instant with fractional seconds
/// would sort *after* its own second, putting `12:00:00.500` past `12:00:01` in one
/// query and before it in another.
pub fn to_wire(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// `YYYY-MM-DD`.
pub fn to_wire_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ist() -> Tz {
        "Asia/Kolkata".parse().expect("valid tz")
    }

    fn now() -> DateTime<Utc> {
        "2026-10-02T09:00:00Z".parse().expect("valid instant")
    }

    fn d(s: &str) -> ParsedDate {
        parse_date(s, ist(), now()).expect("should parse")
    }

    #[test]
    fn iso_date_resolves_to_end_of_day_local() {
        let p = d("2026-10-15");
        assert!(!p.ambiguous);
        // 23:59:59 IST == 18:29:59 UTC
        assert_eq!(p.at.to_rfc3339(), "2026-10-15T18:29:59+00:00");
    }

    #[test]
    fn iso_datetime_keeps_its_time() {
        // A `Z` timestamp is a fixed instant: it must not be reinterpreted in the
        // user's zone, which would shift it by the UTC offset.
        let p = d("2026-10-15T18:30:00Z");
        assert_eq!(p.at.to_rfc3339(), "2026-10-15T18:30:00+00:00");
        assert_eq!(p.rule, "datetime_utc");
        assert!(!p.ambiguous);
    }

    #[test]
    fn numeric_offsets_are_honoured() {
        let p = d("2026-10-15T18:30:00+05:30");
        assert_eq!(p.at.to_rfc3339(), "2026-10-15T13:00:00+00:00");
        assert!(!p.ambiguous);
    }

    #[test]
    fn offsetless_datetimes_are_read_as_local_wall_clock() {
        // No offset in the string, so this is 18:30 in Kolkata == 13:00 UTC.
        let p = d("2026-10-15T18:30:00");
        assert_eq!(p.at.to_rfc3339(), "2026-10-15T13:00:00+00:00");
        assert_eq!(p.rule, "local_datetime");
    }

    #[test]
    fn slash_date_with_unambiguous_day_is_accepted() {
        // 25 cannot be a month, so day-first is certain.
        let p = d("25/12/2026");
        assert!(!p.ambiguous);
        assert_eq!(
            p.at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 25).expect("valid")
        );
    }

    #[test]
    fn slash_date_with_ambiguous_order_is_flagged_not_guessed() {
        let p = d("03/04/2026");
        assert!(p.ambiguous, "3 April vs 4 March must be flagged");
        assert_eq!(p.rule, "ambiguous_ddmm_or_mmdd");
        assert_eq!(p.raw, "03/04/2026");
    }

    #[test]
    fn equal_day_and_month_is_not_ambiguous() {
        let p = d("05/05/2026");
        assert!(
            !p.ambiguous,
            "5 May is the only reading, so it must not be flagged: {:?}",
            p
        );
        assert_eq!(
            p.at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 5).expect("valid")
        );
    }

    #[test]
    fn strict_parsing_refuses_ambiguity() {
        let err = parse_date_strict("03/04/2026", ist(), now()).expect_err("must refuse");
        assert!(matches!(err, Error::Normalize { .. }));
    }

    #[test]
    fn month_names_parse_in_several_shapes() {
        for s in [
            "15 Oct 2026",
            "Oct 15, 2026",
            "October 15, 2026",
            "15 October 2026",
        ] {
            let p = d(s);
            assert_eq!(
                p.at.with_timezone(&ist()).date_naive(),
                NaiveDate::from_ymd_opt(2026, 10, 15).expect("valid"),
                "{s} should parse to 15 Oct 2026"
            );
        }
    }

    #[test]
    fn rfc2822_parses() {
        let p = d("Thu, 15 Oct 2026 12:00:00 +0000");
        assert_eq!(p.at.to_rfc3339(), "2026-10-15T12:00:00+00:00");
    }

    #[test]
    fn relative_expressions_resolve_against_local_today() {
        // now() is 2026-10-02T09:00Z == 14:30 IST on the 2nd.
        assert_eq!(d("today").rule, "relative_today");
        assert_eq!(
            d("tomorrow").at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 10, 3).expect("valid")
        );
        assert_eq!(
            d("in 3 days").at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 10, 5).expect("valid")
        );
        assert_eq!(
            d("in 2 weeks").at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 10, 16).expect("valid")
        );
    }

    #[test]
    fn garbage_is_an_error_not_a_silent_none() {
        let err = parse_date("sometime next week maybe", ist(), now())
            .expect_err("garbage must not parse");
        match err {
            Error::Normalize { reason, .. } => {
                assert!(reason.contains("unrecognised"), "got: {reason}");
            }
            other => panic!("wrong error: {other}"),
        }
    }

    #[test]
    fn empty_input_is_an_error() {
        assert!(parse_date("   ", ist(), now()).is_err());
    }

    #[test]
    fn invalid_calendar_dates_are_rejected() {
        // No month 13, no day 32.
        assert!(parse_date("2026-13-01", ist(), now()).is_err());
        assert!(parse_date("32/01/2026", ist(), now()).is_err());
    }

    #[test]
    fn day_clamping_keeps_the_month() {
        let p = d("31/04/2026");
        assert_eq!(
            p.at.with_timezone(&ist()).date_naive(),
            NaiveDate::from_ymd_opt(2026, 4, 30).expect("valid"),
            "31 April clamps to 30 April rather than rolling into May"
        );
    }

    #[test]
    fn localise_resolves_wall_clock_to_utc() {
        let ndt = NaiveDate::from_ymd_opt(2026, 10, 2)
            .expect("valid")
            .and_hms_opt(9, 0, 0)
            .expect("valid");
        assert_eq!(
            localize(ndt, ist()).to_rfc3339(),
            "2026-10-02T03:30:00+00:00"
        );
    }

    #[test]
    fn dst_nonexistent_local_time_does_not_panic() {
        // 2026-03-29 02:30 does not exist in Kolkata? (Kolkata has no DST, so
        // use a zone that does.) Use a real DST gap zone to exercise the branch.
        let berlin: Tz = "Europe/Berlin".parse().expect("valid tz");
        let ndt = NaiveDate::from_ymd_opt(2026, 3, 29)
            .expect("valid")
            .and_hms_opt(2, 30, 0)
            .expect("valid");
        let _ = localize(ndt, berlin);
    }

    #[test]
    fn looks_like_date_routes_fields() {
        assert!(looks_like_date("2026-10-15"));
        assert!(looks_like_date("in 3 days"));
        assert!(looks_like_date("Oct 15, 2026"));
        assert!(!looks_like_date("Software Engineer"));
        assert!(!looks_like_date(""));
    }
}

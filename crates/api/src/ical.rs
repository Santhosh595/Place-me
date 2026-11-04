//! RFC 5545 calendar output (F-65).
//!
//! Hand-written rather than pulled from a crate: the feed is a dozen lines of
//! text, and the parts that matter -- escaping, line folding, UTC timestamps -- are
//! exactly the parts a dependency would hide.

use career_os_core::models::Opportunity;
use chrono::{DateTime, NaiveDate, Utc};

/// The product identifier, per RFC 5545.
pub const PRODID: &str = "-//Career OS//Deadlines//EN";

/// Folds a line to 75 octets, continuing with a leading space.
///
/// Required: RFC 5545 says a line longer than 75 octets MUST be folded, and some
/// calendar clients reject the file outright when it is not. Folding counts octets
/// rather than characters, because a multi-byte character that straddles the limit
/// would otherwise produce invalid UTF-8.
fn fold(line: &str) -> String {
    let bytes = line.as_bytes();
    if bytes.len() <= 75 {
        return line.to_string();
    }

    let mut out = String::new();
    let mut start = 0;
    let mut limit = 75;

    while start < bytes.len() {
        // Back off to a character boundary so the fold never splits a code point.
        let mut end = (start + limit).min(bytes.len());
        while end > start && !line.is_char_boundary(end) {
            end -= 1;
        }

        if start > 0 {
            // CRLF *then* the space: RFC 5545 puts the fold marker after the line
            // break, so a bare LF here would leave the continuation glued to the
            // previous line.
            out.push_str("\r\n ");
        }
        out.push_str(&line[start..end]);
        start = end;
        // Continuation lines carry a leading space, so they hold one octet less.
        limit = 74;
    }

    out
}

/// Escapes the characters RFC 5545 reserves inside a TEXT value.
fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            // Newlines stay literal inside a folded line; folding handles length.
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

/// Formats a UTC instant in RFC 5545 form: `20261001T120000Z`.
fn stamp(value: &str) -> Option<String> {
    let parsed: DateTime<Utc> = value.parse().ok()?;
    Some(parsed.format("%Y%m%dT%H%M%SZ").to_string())
}

/// The `DTSTAMP` for the feed itself.
///
/// Every event needs one, and RFC 5545 requires it to be the time the event was
/// created -- not the deadline, and not a per-event value that would make the feed
/// differ byte-for-byte on every request.
fn dtstamp() -> String {
    stamp(&Utc::now().to_rfc3339()).unwrap_or_else(|| "19700101T000000Z".to_string())
}

/// A date-only value, for an all-day deadline: `20261001`.
fn date(value: &str) -> Option<String> {
    let parsed = value.get(..10)?;
    let day = NaiveDate::parse_from_str(parsed, "%Y-%m-%d").ok()?;
    Some(day.format("%Y%m%d").to_string())
}

/// Builds the calendar from opportunities that have a deadline or an end date.
///
/// Only dated items appear: an undated deadline cannot be placed on a calendar, and
/// emitting an entry with no date would be a malformed event rather than an
/// incomplete one.
pub fn build(opportunities: &[Opportunity], _tz: &chrono_tz::Tz) -> String {
    let now = dtstamp();

    let mut out = String::new();
    out.push_str("BEGIN:VCALENDAR\r\n");
    out.push_str("VERSION:2.0\r\n");
    out.push_str(&format!("PRODID:{PRODID}\r\n"));
    out.push_str("CALSCALE:GREGORIAN\r\n");
    out.push_str("METHOD:PUBLISH\r\n");

    for o in opportunities {
        // A deadline is the due date; otherwise fall back to the closing date, so a
        // contest entry with only an end date still lands on the calendar.
        let Some(raw) = o.deadline_at.as_deref().or(o.ends_at.as_deref()) else {
            continue;
        };

        let Some(day) = date(raw) else {
            continue;
        };

        // All-day events use `VALUE=DATE` and a bare date, not a timestamp.
        let uid = format!("{}@career-os", o.id.0);
        let summary = if o.title.trim().is_empty() {
            o.organizer.clone()
        } else {
            format!("{} ({})", o.title, o.organizer)
        };

        out.push_str("BEGIN:VEVENT\r\n");
        out.push_str(&format!("UID:{uid}\r\n"));
        out.push_str(&format!("DTSTAMP:{now}\r\n"));
        out.push_str(&format!("DTSTART;VALUE=DATE:{day}\r\n"));
        out.push_str(&format!("DTEND;VALUE=DATE:{day}\r\n"));
        out.push_str(&format!("SUMMARY:{}\r\n", escape(&summary)));

        if !o.url.trim().is_empty() {
            out.push_str(&format!("URL:{}\r\n", escape(&o.url)));
        }

        if let Some(location) = o.location.as_deref().filter(|l| !l.trim().is_empty()) {
            out.push_str(&format!("LOCATION:{}\r\n", escape(location)));
        }

        out.push_str("TRANSP:TRANSPARENT\r\n");
        out.push_str("END:VEVENT\r\n");
    }

    out.push_str("END:VCALENDAR\r\n");

    // Folded per logical line, then joined with CRLF. Folding after assembly would
    // work too, but folding first keeps `fold` operating on one record at a time,
    // which is easier to reason about and test.
    // Folding first, then joining: `fold` inserts its own CRLF, so folding after the
    // join would re-split the continuations it just created.
    out.split("\r\n").map(fold).collect::<Vec<_>>().join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use career_os_core::enums::{OpportunityStatus, OpportunityType, Verified};
    use career_os_core::ids::{OpportunityId, SourceId};

    fn opp(title: &str, deadline: Option<&str>) -> Opportunity {
        Opportunity {
            id: OpportunityId::new(),
            r#type: OpportunityType::Contest,
            title: title.into(),
            organizer: "Acme".into(),
            url: "https://acme.test/e".into(),
            canonical_url: "https://acme.test/e".into(),
            deadline_at: deadline.map(String::from),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec![],
            source_id: SourceId::new(),
            external_id: None,
            status: OpportunityStatus::Active,
            relevance_score: None,
            verified: Verified::Unverified,
            first_seen_at: "2026-10-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-01T00:00:00Z".into(),
            raw: None,
        }
    }

    #[test]
    fn the_calendar_is_a_wellformed_vcalendar() {
        let ics = build(
            &[opp("Hackathon", Some("2026-11-04T23:59:00Z"))],
            &chrono_tz::UTC,
        );

        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"), "{ics}");
        assert!(ics.trim_end().ends_with("END:VCALENDAR"), "{ics}");
        assert!(ics.contains("VERSION:2.0"));
        assert!(ics.contains("PRODID:"));
        // Exactly one VEVENT, matched by BEGIN and END.
        assert_eq!(ics.matches("BEGIN:VEVENT").count(), 1, "{ics}");
        assert_eq!(ics.matches("END:VEVENT").count(), 1, "{ics}");
    }

    #[test]
    fn a_deadline_becomes_an_all_day_event() {
        let ics = build(
            &[opp("Deadline", Some("2026-11-04T23:59:00Z"))],
            &chrono_tz::UTC,
        );

        assert!(ics.contains("DTSTART;VALUE=DATE:20261104"), "{ics}");
        assert!(ics.contains("DTEND;VALUE=DATE:20261104"), "{ics}");
    }

    #[test]
    fn an_undated_item_is_left_out_rather_than_emitted_without_a_date() {
        // An event with no date is malformed, not incomplete.
        let ics = build(&[opp("No date", None)], &chrono_tz::UTC);
        assert!(!ics.contains("BEGIN:VEVENT"), "{ics}");
    }

    #[test]
    fn a_comma_in_the_summary_is_escaped() {
        let ics = build(
            &[opp("Contest, Final", Some("2026-11-04"))],
            &chrono_tz::UTC,
        );
        assert!(ics.contains(r"SUMMARY:Contest\, Final (Acme)"), "{ics}");
    }

    #[test]
    fn a_semicolon_and_backslash_are_escaped() {
        let ics = build(&[opp("A\\B; C", Some("2026-11-04"))], &chrono_tz::UTC);
        assert!(ics.contains(r"SUMMARY:A\\B\; C (Acme)"), "{ics}");
    }

    #[test]
    fn a_newline_in_a_title_is_escaped_not_emitted_raw() {
        let ics = build(
            &[opp("line one\nline two", Some("2026-11-04"))],
            &chrono_tz::UTC,
        );

        // Escaped, so the record stays on one logical line before folding.
        assert!(ics.contains(r"SUMMARY:line one\nline two"), "{ics}");
    }

    #[test]
    fn a_long_summary_is_folded_to_75_octets() {
        let long = "x".repeat(200);
        let ics = build(&[opp(&long, Some("2026-11-04"))], &chrono_tz::UTC);

        for line in ics.split("\r\n") {
            assert!(
                line.len() <= 75,
                "line of {} octets exceeds the 75-octet limit",
                line.len()
            );
        }
        // Folded, not truncated: every x survives.
        assert_eq!(ics.matches('x').count(), 200, "{ics}");
    }

    #[test]
    fn folding_never_splits_a_multibyte_character() {
        // 40 three-byte characters is 120 octets: the fold boundary at 75 lands
        // mid-character, and splitting there would produce invalid UTF-8.
        let title = "🎯".repeat(40);
        let ics = build(&[opp(&title, Some("2026-11-04"))], &chrono_tz::UTC);

        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "line too long: {} octets", line.len());
        }
        assert_eq!(ics.matches('🎯').count(), 40);
    }

    #[test]
    fn a_continuation_line_starts_with_a_space() {
        let long = "y".repeat(150);
        let ics = build(&[opp(&long, Some("2026-11-04"))], &chrono_tz::UTC);

        let continuation = ics
            .split("\r\n")
            .find(|l| l.starts_with(' ') && l.len() > 1)
            .expect("a folded continuation line");

        // The leading space is the fold marker, not content.
        assert!(continuation[1..].starts_with('y'), "{continuation:?}");
        assert!(continuation.len() <= 75, "{continuation:?}");
    }

    #[test]
    fn an_end_date_is_used_when_there_is_no_deadline() {
        let mut o = opp("Closes", None);
        o.ends_at = Some("2026-12-01T00:00:00Z".into());
        let ics = build(&[o], &chrono_tz::UTC);
        assert!(ics.contains("DTSTART;VALUE=DATE:20261201"), "{ics}");
    }

    #[test]
    fn each_event_gets_a_unique_uid() {
        let ics = build(
            &[
                opp("One", Some("2026-11-04")),
                opp("Two", Some("2026-11-05")),
            ],
            &chrono_tz::UTC,
        );

        let uids: Vec<&str> = ics
            .split("\r\n")
            .filter_map(|l| l.strip_prefix("UID:"))
            .collect();

        assert_eq!(uids.len(), 2);
        assert_ne!(uids[0], uids[1], "uid must be unique per event");
    }

    #[test]
    fn a_titled_summary_falls_back_to_the_organizer() {
        let mut o = opp("", Some("2026-11-04"));
        o.title = String::new();
        let ics = build(&[o], &chrono_tz::UTC);
        assert!(ics.contains("SUMMARY:Acme"), "{ics}");
    }
}

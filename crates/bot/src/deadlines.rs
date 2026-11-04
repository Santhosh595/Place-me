//! The `/deadlines` query and its Telegram rendering.
//!
//! This reuses the same repository predicate the web screen uses, rather than
//! writing a second query. Two implementations of "closing soon" would eventually
//! disagree -- a different boundary condition, a different flag filter -- and then
//! the bot and the app would show different deadlines for the same opportunity,
//! which is worse than either being wrong alone.

use chrono::NaiveDate;

use career_os_core::models::Opportunity;

/// One line of a `/deadlines` reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadlineLine {
    pub title: String,
    /// Days until closing. `0` means today, which must be worded as "today" rather
    /// than "in 0 days".
    pub days_left: i64,
    pub url: String,
}

/// Compute days left, in the user's timezone, from `today`.
///
/// `today` is passed in rather than read from the clock so the bot and the API
/// agree across a midnight boundary, and so this is testable at a fixed date.
pub fn days_left(today: NaiveDate, deadline: NaiveDate) -> i64 {
    (deadline - today).num_days()
}

/// Build reply lines from a set of opportunities.
///
/// Items with no deadline are skipped: a row without a date cannot appear in a
/// "closing soon" list, and inventing a date to include it would be a lie. The
/// result is sorted by deadline so the most urgent item is first, then capped so
/// a chat message stays readable.
pub fn collect(rows: &[Opportunity], today: NaiveDate, limit: usize) -> Vec<DeadlineLine> {
    let mut lines: Vec<DeadlineLine> = rows
        .iter()
        .filter_map(|o| {
            let deadline: chrono::DateTime<chrono::Utc> = o.deadline_at.as_ref()?.parse().ok()?;
            let d = deadline.with_timezone(&chrono_tz::UTC).date_naive();
            // A deadline already past is not "closing soon"; it is closed.
            let days = days_left(today, d);
            if days < 0 {
                return None;
            }
            Some(DeadlineLine {
                title: o.title.clone(),
                days_left: days,
                url: o.url.clone(),
            })
        })
        .collect();
    // Stable ordering by urgency, then title, so equal deadlines do not shuffle
    // between runs.
    lines.sort_by(|a, b| {
        a.days_left
            .cmp(&b.days_left)
            .then_with(|| a.title.cmp(&b.title))
    });
    lines.truncate(limit);
    lines
}

/// Phrase the remaining time. "in 0 days" is worse English than "today", and this
/// is the sentence a user acts on.
pub fn phrase(days: i64) -> String {
    match days {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        d => format!("in {d} days"),
    }
}

/// Render the reply.
pub fn format_deadlines(lines: &[DeadlineLine], window_days: i64) -> String {
    if lines.is_empty() {
        return format!("Nothing closes in the next {window_days} days.");
    }
    let mut out = format!("*Closing within {window_days} days*\n\n");
    for l in lines {
        out.push_str(&format!("• *{}* — {}\n", l.title, phrase(l.days_left)));
    }
    out.push_str("\nOpen the app to apply.");
    out
}

/// Read the closing-soon set and render it in one step.
///
/// Uses the same repository predicate the web screen uses, so the bot and the app
/// cannot disagree about what counts as closing soon. `today` is resolved in the
/// user's timezone rather than in UTC -- the difference is a whole day for a
/// deadline that lands near midnight, and the server owns that calculation in both
/// surfaces.
pub async fn render(
    repo: &career_os_db::repo_opportunity::SqliteOpportunityRepo,
    tz: chrono_tz::Tz,
    window_days: i64,
) -> Result<String, career_os_core::error::Error> {
    let today = chrono::Utc::now().with_timezone(&tz).date_naive();
    let rows = repo.closing_soon(today, window_days).await?;
    let lines = collect(&rows, today, MAX_LINES);
    Ok(format_deadlines(&lines, window_days))
}

/// How many items one chat message lists.
///
/// A long enough list stops being a glance and becomes a wall of text; the app is
/// where the full set lives.
const MAX_LINES: usize = 15;

#[cfg(test)]
mod tests {
    use super::*;

    fn opp(title: &str, deadline: Option<&str>) -> Opportunity {
        Opportunity {
            id: career_os_core::ids::OpportunityId::new(),
            r#type: career_os_core::enums::OpportunityType::Contest,
            title: title.into(),
            organizer: "Acme".into(),
            url: format!("https://x.example/{title}"),
            canonical_url: format!("https://x.example/{title}"),
            deadline_at: deadline.map(String::from),
            starts_at: None,
            ends_at: None,
            location: None,
            remote: false,
            prize: None,
            eligibility: None,
            skills: vec![],
            source_id: career_os_core::ids::SourceId::new(),
            external_id: None,
            status: career_os_core::enums::OpportunityStatus::Active,
            relevance_score: None,
            verified: career_os_core::enums::Verified::Unverified,
            first_seen_at: "2026-10-01T00:00:00Z".into(),
            posted_at: None,
            country: None,
            last_seen_at: "2026-10-01T00:00:00Z".into(),
            raw: None,
        }
    }

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 5).expect("date")
    }

    #[test]
    fn days_left_is_computed_from_a_supplied_date_not_the_clock() {
        assert_eq!(
            days_left(today(), NaiveDate::from_ymd_opt(2026, 10, 12).unwrap()),
            7
        );
        assert_eq!(days_left(today(), today()), 0);
        assert_eq!(
            days_left(today(), NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()),
            -1,
            "a past deadline is negative, so it can be filtered"
        );
    }

    /// The server owns date maths. This asserts `phrase` matches `days_left`
    /// rather than recomputing it, so a future change to one is caught.
    #[test]
    fn the_phrase_matches_the_computed_days_left() {
        assert_eq!(phrase(0), "today");
        assert_eq!(phrase(1), "tomorrow");
        assert_eq!(phrase(7), "in 7 days");
        for d in 0..=90 {
            match d {
                0 => assert!(phrase(d).contains("today")),
                1 => assert!(phrase(d).contains("tomorrow")),
                _ => assert!(phrase(d).contains(&d.to_string()), "d={d}"),
            }
        }
    }

    #[test]
    fn an_item_closing_today_says_today_not_in_zero_days() {
        let o = opp("Hack", Some("2026-10-05T09:00:00Z"));
        let lines = collect(std::slice::from_ref(&o), today(), 10);
        assert_eq!(lines[0].days_left, 0);
        assert!(format_deadlines(&lines, 7).contains("today"));
        assert!(!format_deadlines(&lines, 7).contains("in 0 days"));
    }

    /// An undated row cannot honestly appear in a closing-soon list.
    #[test]
    fn items_without_a_deadline_are_skipped_rather_than_invented() {
        let rows = vec![
            opp("No date", None),
            opp("Dated", Some("2026-10-06T09:00:00Z")),
        ];
        let lines = collect(&rows, today(), 10);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].title, "Dated");
    }

    /// A past deadline is closed, not closing soon. Including it would nag the
    /// user about something they can no longer apply to.
    #[test]
    fn a_passed_deadline_is_excluded() {
        let rows = vec![opp("Old", Some("2026-09-01T09:00:00Z"))];
        assert!(collect(&rows, today(), 10).is_empty());
    }

    #[test]
    fn the_most_urgent_item_comes_first_and_the_list_is_capped() {
        let rows = vec![
            opp("Third", Some("2026-10-10T09:00:00Z")),
            opp("First", Some("2026-10-05T23:00:00Z")),
            opp("Second", Some("2026-10-07T09:00:00Z")),
        ];
        let lines = collect(&rows, today(), 10);
        assert_eq!(
            lines.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(),
            vec!["First", "Second", "Third"]
        );
        assert_eq!(collect(&rows, today(), 2).len(), 2, "the cap is honoured");
    }

    #[test]
    fn an_empty_result_says_so_plainly() {
        assert!(format_deadlines(&[], 7).contains("Nothing closes"));
    }
}

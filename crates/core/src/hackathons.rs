//! Hackathon participation records.
//!
//! This is the reader's own history, not the opportunity feed. A hackathon in
//! the feed is something they could enter; a row here is something they did
//! enter, with the project, repo, result and story that make it useful on a
//! resume. The two are deliberately separate so deleting a feed item never
//! deletes the reader's work.
//!
//! Validation is pure so the API and the UI cannot disagree about what a date
//! or a URL means. Empty optional fields are `None`, never the string "null" or
//! "unknown": a fact the reader did not supply is absent.

use serde::{Deserialize, Serialize};

/// Lifecycle values stored in SQLite and sent on the wire.
pub const STATUSES: &[&str] = &["planned", "participating", "completed"];
/// How the reader attended. "remote" is the reader's word; "virtual" is the
/// stored value so there is one canonical spelling.
pub const MODES: &[&str] = &["in-person", "virtual", "hybrid"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HackathonStatus {
    Planned,
    Participating,
    Completed,
}

impl HackathonStatus {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "planned" | "planning" => Some(Self::Planned),
            "participating" | "active" => Some(Self::Participating),
            "completed" | "participated" | "done" => Some(Self::Completed),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Participating => "participating",
            Self::Completed => "completed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::Participating => "Participating",
            Self::Completed => "Completed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HackathonMode {
    InPerson,
    Virtual,
    Hybrid,
}

impl HackathonMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "in-person" | "in person" | "onsite" | "on-site" => Some(Self::InPerson),
            "virtual" | "remote" | "online" => Some(Self::Virtual),
            "hybrid" => Some(Self::Hybrid),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::InPerson => "in-person",
            Self::Virtual => "virtual",
            Self::Hybrid => "hybrid",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::InPerson => "In person",
            Self::Virtual => "Virtual / remote",
            Self::Hybrid => "Hybrid",
        }
    }
}

/// The stored record. `resume_entry_id` is the profile entry this row last
/// wrote; it is how "update the resume copy" finds the same entry instead of
/// appending a duplicate on every click.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hackathon {
    pub id: String,
    pub name: String,
    pub status: String,
    pub mode: String,
    pub location: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub role: Option<String>,
    pub project_name: Option<String>,
    pub repo_url: Option<String>,
    pub demo_url: Option<String>,
    pub tech_stack: Option<String>,
    pub team: Option<String>,
    pub outcome: Option<String>,
    pub summary: Option<String>,
    pub highlights: Option<String>,
    pub resume_entry_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// What the API accepts on create or replace. Kept separate from the stored row
/// so a client cannot set `id`, `createdAt` or `resumeEntryId`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HackathonInput {
    pub name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub project_name: Option<String>,
    #[serde(default)]
    pub repo_url: Option<String>,
    #[serde(default)]
    pub demo_url: Option<String>,
    #[serde(default)]
    pub tech_stack: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub highlights: Option<String>,
}

/// Trim and turn blank optional strings into `None`.
pub fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The reader-facing date line. Built only from supplied facts: no invented
/// "present", no current month for an empty range.
pub fn date_label(start: Option<&str>, end: Option<&str>) -> String {
    match (
        start.filter(|s| !s.is_empty()),
        end.filter(|s| !s.is_empty()),
    ) {
        (Some(a), Some(b)) if a == b => a.to_string(),
        (Some(a), Some(b)) => format!("{a} → {b}"),
        (Some(a), None) => format!("{a} → ongoing"),
        (None, Some(b)) => format!("until {b}"),
        (None, None) => String::new(),
    }
}

/// True when both dates parse as `YYYY-MM-DD` and the range is not backwards.
pub fn date_range_ok(start: Option<&str>, end: Option<&str>) -> bool {
    let parse = |raw: &str| chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok();
    match (start, end) {
        (Some(a), Some(b)) => match (parse(a), parse(b)) {
            (Some(a), Some(b)) => a <= b,
            _ => false,
        },
        (Some(a), None) => parse(a).is_some(),
        (None, Some(b)) => parse(b).is_some(),
        (None, None) => true,
    }
}

/// Accept only URLs a browser can follow. `javascript:` in a field rendered as
/// an `href` is the one input path here that could execute.
pub fn url_ok(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Validate an input before it reaches SQL. The field name is returned so the
/// API can put it in the error envelope rather than saying "bad request".
pub fn validate(input: &HackathonInput) -> Result<(), (&'static str, String)> {
    if input.name.trim().is_empty() {
        return Err(("name", "a hackathon needs a name".into()));
    }
    if HackathonStatus::parse(&input.status).is_none() {
        return Err((
            "status",
            "status must be planned, participating or completed".into(),
        ));
    }
    if HackathonMode::parse(&input.mode).is_none() {
        return Err(("mode", "mode must be in-person, virtual or hybrid".into()));
    }
    if !date_range_ok(
        clean(input.start_date.clone()).as_deref(),
        clean(input.end_date.clone()).as_deref(),
    ) {
        return Err((
            "dateRange",
            "dates must be YYYY-MM-DD and the end cannot come before the start".into(),
        ));
    }
    for (field, value) in [
        ("repoUrl", input.repo_url.as_deref()),
        ("demoUrl", input.demo_url.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
            if !url_ok(value) {
                return Err((field, "the link must start with http:// or https://".into()));
            }
        }
    }
    Ok(())
}

/// Compose a resume entry from a record.
pub fn resume_entry(hackathon: &Hackathon, entry_id: &str) -> crate::profile_doc::Entry {
    let title = match hackathon
        .project_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(project) => format!("{} — {}", hackathon.name.trim(), project),
        None => hackathon.name.trim().to_string(),
    };
    let mut subtitle_parts = Vec::new();
    if let Some(outcome) = hackathon
        .outcome
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        subtitle_parts.push(outcome.to_string());
    }
    if let Some(location) = hackathon
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        subtitle_parts.push(location.to_string());
    }
    if subtitle_parts.is_empty() {
        if let Some(mode) = HackathonMode::parse(&hackathon.mode) {
            subtitle_parts.push(mode.label().to_string());
        }
    }

    let mut body = hackathon
        .highlights
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            hackathon
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_default()
        .to_string();
    for (label, url) in [
        ("Repo", hackathon.repo_url.as_deref()),
        ("Demo", hackathon.demo_url.as_deref()),
    ] {
        if let Some(url) = url.map(str::trim).filter(|s| !s.is_empty()) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&format!("{label}: {url}"));
        }
    }

    let ongoing = HackathonStatus::parse(&hackathon.status) == Some(HackathonStatus::Participating)
        && hackathon.end_date.as_deref().unwrap_or("").is_empty();

    crate::profile_doc::Entry {
        id: entry_id.to_string(),
        title,
        subtitle: subtitle_parts.join(" · "),
        detail: body,
        start: hackathon.start_date.clone().unwrap_or_default(),
        end: hackathon.end_date.clone().unwrap_or_default(),
        ongoing,
        marks: String::new(),
        marks_kind: crate::profile_doc::MarksKind::None,
        upload_id: None,
        include: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> HackathonInput {
        HackathonInput {
            name: "Example Hack".into(),
            status: "completed".into(),
            mode: "virtual".into(),
            start_date: Some("2026-03-01".into()),
            end_date: Some("2026-03-02".into()),
            ..Default::default()
        }
    }

    #[test]
    fn dates_must_be_iso_and_ordered() {
        assert!(date_range_ok(Some("2026-03-01"), Some("2026-03-02")));
        assert!(!date_range_ok(Some("2026-03-03"), Some("2026-03-02")));
        assert!(!date_range_ok(Some("March 1"), None));
        assert!(date_range_ok(None, None));
    }

    #[test]
    fn remote_is_stored_as_virtual() {
        assert_eq!(
            HackathonMode::parse("remote").map(HackathonMode::as_str),
            Some("virtual")
        );
    }

    #[test]
    fn a_blank_name_is_refused() {
        let mut value = input();
        value.name = "  ".into();
        assert_eq!(validate(&value).unwrap_err().0, "name");
    }

    #[test]
    fn a_javascript_link_is_refused() {
        let mut value = input();
        value.repo_url = Some("javascript:alert(1)".into());
        assert_eq!(validate(&value).unwrap_err().0, "repoUrl");
    }

    #[test]
    fn the_resume_entry_does_not_invent_dates_or_links() {
        let mut value = input();
        value.start_date = None;
        value.end_date = None;
        let hackathon = Hackathon {
            id: "h1".into(),
            name: value.name,
            status: value.status,
            mode: value.mode,
            location: None,
            start_date: value.start_date,
            end_date: value.end_date,
            role: None,
            project_name: None,
            repo_url: None,
            demo_url: None,
            tech_stack: None,
            team: None,
            outcome: None,
            summary: None,
            highlights: None,
            resume_entry_id: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        };
        let entry = resume_entry(&hackathon, "e1");
        assert_eq!(entry.start, "");
        assert_eq!(entry.end, "");
        assert!(!entry.ongoing);
    }
}

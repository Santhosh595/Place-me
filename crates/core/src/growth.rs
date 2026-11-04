//! Career-growth records.
//!
//! The growth workspace holds the things a student does around the application
//! itself: wins worth remembering, interview stories, contacts, company notes,
//! learning tasks, offers and weekly commitments. The kinds share one table
//! because they are all "a titled record with a due date and some structured
//! detail"; the per-kind fields are enforced here, not by a second database.
//!
//! No value is invented. A blank optional field is `None`, an unknown kind is
//! rejected, and a date that is not `YYYY-MM-DD` never reaches SQL.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const KINDS: &[&str] = &[
    "brag",
    "resume_variant",
    "star_story",
    "interview_drill",
    "follow_up",
    "contact",
    "referral",
    "company_dossier",
    "skill_evidence",
    "learning_task",
    "case_study",
    "github_audit",
    "public_profile",
    "offer",
    "career_path",
    "weekly_review",
    "commitment",
];

pub const STATUSES: &[&str] = &["open", "active", "done", "archived"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrowthKind {
    Brag,
    ResumeVariant,
    StarStory,
    InterviewDrill,
    FollowUp,
    Contact,
    Referral,
    CompanyDossier,
    SkillEvidence,
    LearningTask,
    CaseStudy,
    GithubAudit,
    PublicProfile,
    Offer,
    CareerPath,
    WeeklyReview,
    Commitment,
}

impl GrowthKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "brag" => Some(Self::Brag),
            "resume_variant" => Some(Self::ResumeVariant),
            "star_story" => Some(Self::StarStory),
            "interview_drill" => Some(Self::InterviewDrill),
            "follow_up" => Some(Self::FollowUp),
            "contact" => Some(Self::Contact),
            "referral" => Some(Self::Referral),
            "company_dossier" => Some(Self::CompanyDossier),
            "skill_evidence" => Some(Self::SkillEvidence),
            "learning_task" => Some(Self::LearningTask),
            "case_study" => Some(Self::CaseStudy),
            "github_audit" => Some(Self::GithubAudit),
            "public_profile" => Some(Self::PublicProfile),
            "offer" => Some(Self::Offer),
            "career_path" => Some(Self::CareerPath),
            "weekly_review" => Some(Self::WeeklyReview),
            "commitment" => Some(Self::Commitment),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Brag => "brag",
            Self::ResumeVariant => "resume_variant",
            Self::StarStory => "star_story",
            Self::InterviewDrill => "interview_drill",
            Self::FollowUp => "follow_up",
            Self::Contact => "contact",
            Self::Referral => "referral",
            Self::CompanyDossier => "company_dossier",
            Self::SkillEvidence => "skill_evidence",
            Self::LearningTask => "learning_task",
            Self::CaseStudy => "case_study",
            Self::GithubAudit => "github_audit",
            Self::PublicProfile => "public_profile",
            Self::Offer => "offer",
            Self::CareerPath => "career_path",
            Self::WeeklyReview => "weekly_review",
            Self::Commitment => "commitment",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Brag => "Brag entry",
            Self::ResumeVariant => "Resume variant",
            Self::StarStory => "STAR story",
            Self::InterviewDrill => "Interview drill",
            Self::FollowUp => "Follow-up",
            Self::Contact => "Contact",
            Self::Referral => "Referral",
            Self::CompanyDossier => "Company dossier",
            Self::SkillEvidence => "Skill evidence",
            Self::LearningTask => "Learning task",
            Self::CaseStudy => "Case study",
            Self::GithubAudit => "GitHub audit",
            Self::PublicProfile => "Public profile",
            Self::Offer => "Offer",
            Self::CareerPath => "Career path",
            Self::WeeklyReview => "Weekly review",
            Self::Commitment => "Commitment",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub due_date: Option<String>,
    pub company: Option<String>,
    pub role: Option<String>,
    pub url: Option<String>,
    pub tags: Vec<String>,
    pub data: Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrowthInput {
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub data: Value,
}

pub fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for tag in tags {
        let tag = tag.trim();
        if !tag.is_empty() && !out.iter().any(|existing| existing == tag) {
            out.push(tag.to_string());
        }
    }
    out
}

fn date_ok(raw: &str) -> bool {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").is_ok()
}

pub fn url_ok(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Validate a record before it reaches SQL. The field name lets the API put the
/// error beside the control rather than saying "bad request".
pub fn validate(input: &GrowthInput) -> Result<(), (&'static str, String)> {
    if GrowthKind::parse(&input.kind).is_none() {
        return Err(("kind", format!("kind must be one of: {}", KINDS.join(", "))));
    }
    if input.title.trim().is_empty() {
        return Err(("title", "a record needs a title".into()));
    }
    if input.title.chars().count() > 200 {
        return Err(("title", "the title is limited to 200 characters".into()));
    }
    let status = input.status.trim();
    if !status.is_empty() && !STATUSES.contains(&status) {
        return Err((
            "status",
            "status must be open, active, done or archived".into(),
        ));
    }
    if let Some(date) = clean(input.due_date.clone()) {
        if !date_ok(&date) {
            return Err(("dueDate", "the due date must be YYYY-MM-DD".into()));
        }
    }
    if let Some(url) = clean(input.url.clone()) {
        if !url_ok(&url) {
            return Err(("url", "the link must start with http:// or https://".into()));
        }
    }
    if clean(input.company.clone()).is_some_and(|v| v.chars().count() > 200) {
        return Err(("company", "the company is limited to 200 characters".into()));
    }
    if clean(input.role.clone()).is_some_and(|v| v.chars().count() > 200) {
        return Err(("role", "the role is limited to 200 characters".into()));
    }
    let tags = clean_tags(&input.tags);
    if tags.len() > 12 {
        return Err(("tags", "use at most 12 tags".into()));
    }
    if tags.iter().any(|tag| tag.chars().count() > 40) {
        return Err(("tags", "each tag is limited to 40 characters".into()));
    }
    if !input.data.is_object() && !input.data.is_null() {
        return Err(("data", "the detail field must be a JSON object".into()));
    }
    if serde_json::to_string(&input.data).map_or(0, |s| s.len()) > 32_000 {
        return Err(("data", "the detail is limited to 32000 characters".into()));
    }
    Ok(())
}

/// A short, deterministic share card for the public-profile record. It contains
/// only fields the reader put on the record; no application, contact or college
/// data is pulled in implicitly.
pub fn share_card(item: &GrowthItem) -> String {
    let mut lines = Vec::new();
    lines.push(item.title.trim().to_string());
    for key in ["headline", "about", "location", "links"] {
        if let Some(value) = item.data.get(key).and_then(Value::as_str) {
            if !value.trim().is_empty() {
                lines.push(String::new());
                lines.push(value.trim().to_string());
            }
        }
    }
    if let Some(skills) = item.data.get("skills") {
        let names: Vec<&str> = match skills {
            Value::Array(values) => values
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect(),
            // The growth form stores this field as one comma-separated string;
            // a hand-written record may store an array. Both are real input, so
            // neither is dropped from the card.
            Value::String(text) => text
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        if !names.is_empty() {
            lines.push(String::new());
            lines.push(format!("Skills: {}", names.join(", ")));
        }
    }
    lines.join("\n")
}

pub fn data_object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(kind: &str, title: &str) -> GrowthInput {
        GrowthInput {
            kind: kind.into(),
            title: title.into(),
            data: json!({}),
            ..Default::default()
        }
    }

    #[test]
    fn every_declared_kind_parses_and_round_trips() {
        for kind in KINDS {
            let parsed = GrowthKind::parse(kind).expect(kind);
            assert_eq!(parsed.as_str(), *kind);
        }
    }

    #[test]
    fn an_unknown_kind_is_rejected() {
        let err = validate(&input("mystery", "x")).unwrap_err();
        assert_eq!(err.0, "kind");
    }

    #[test]
    fn a_title_is_required_and_bounded() {
        assert!(validate(&input("brag", " ")).is_err());
        assert!(validate(&input("brag", &"x".repeat(201))).is_err());
    }

    #[test]
    fn dates_and_links_are_checked() {
        let mut item = input("commitment", "Ship the draft");
        item.due_date = Some("2026-13-01".into());
        assert_eq!(validate(&item).unwrap_err().0, "dueDate");
        item.due_date = Some("2026-11-01".into());
        item.url = Some("javascript:alert(1)".into());
        assert_eq!(validate(&item).unwrap_err().0, "url");
        item.url = Some("https://example.com".into());
        assert!(validate(&item).is_ok());
    }

    #[test]
    fn tags_are_trimmed_deduplicated_and_bounded() {
        let mut item = input("skill_evidence", "Rust");
        item.tags = vec![" Rust ".into(), "Rust".into(), "".into(), "SQL".into()];
        assert!(validate(&item).is_ok());
        assert_eq!(clean_tags(&item.tags), vec!["Rust", "SQL"]);
        item.tags = (0..13).map(|i| format!("t{i}")).collect();
        assert_eq!(validate(&item).unwrap_err().0, "tags");
    }

    #[test]
    fn detail_must_be_an_object() {
        let mut item = input("brag", "Won");
        item.data = json!([1, 2]);
        assert_eq!(validate(&item).unwrap_err().0, "data");
        item.data = json!({"impact": "cut p95 by 40%"});
        assert!(validate(&item).is_ok());
    }

    #[test]
    fn share_card_uses_only_the_supplied_profile_fields() {
        let item = GrowthItem {
            id: "1".into(),
            kind: "public_profile".into(),
            title: "Ari".into(),
            status: "active".into(),
            due_date: None,
            company: None,
            role: None,
            url: None,
            tags: vec![],
            data: json!({"headline": "Backend engineer", "skills": ["Rust", "SQL"]}),
            created_at: String::new(),
            updated_at: String::new(),
        };
        let card = share_card(&item);
        assert!(card.contains("Backend engineer"));
        assert!(card.contains("Skills: Rust, SQL"));
    }

    #[test]
    fn share_card_accepts_the_form_string_for_skills() {
        let item = GrowthItem {
            id: "1".into(),
            kind: "public_profile".into(),
            title: "Ari".into(),
            status: "active".into(),
            due_date: None,
            company: None,
            role: None,
            url: None,
            tags: vec![],
            data: json!({"headline": "Backend engineer", "skills": "Rust, SQL"}),
            created_at: String::new(),
            updated_at: String::new(),
        };
        assert!(share_card(&item).contains("Skills: Rust, SQL"));
    }
}

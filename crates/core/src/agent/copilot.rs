//! The Place Me Copilot: what it is allowed to see, and what shape its answer
//! has to take.
//!
//! Two rules shape this module. The context is built from rows the reader
//! actually owns, and the model's reply is **validated** before it is stored:
//! an answer that does not match the schema is an error run, not a draft the
//! reader has to spot-check. Opportunity suggestions are the strictest case --
//! every URL must be one of the URLs the feed gave us, so the copilot cannot
//! invent an event with a plausible-looking link.
//!
//! Nothing here calls a model or touches a database.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::{Error, Result};

pub const MAX_FOCUS_CHARS: usize = 500;
pub const MAX_ITEM_TEXT_CHARS: usize = 400;
pub const MAX_RESUME_CHARS: usize = 6000;

/// The six answers the copilot can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopilotKind {
    DailyPlan,
    Goals,
    Opportunities,
    Roadmap,
    ResumeReview,
    Perks,
}

impl CopilotKind {
    pub const ALL: [Self; 6] = [
        Self::DailyPlan,
        Self::Goals,
        Self::Opportunities,
        Self::Roadmap,
        Self::ResumeReview,
        Self::Perks,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DailyPlan => "daily_plan",
            Self::Goals => "goals",
            Self::Opportunities => "opportunities",
            Self::Roadmap => "roadmap",
            Self::ResumeReview => "resume_review",
            Self::Perks => "perks",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "daily_plan" => Some(Self::DailyPlan),
            "goals" => Some(Self::Goals),
            "opportunities" => Some(Self::Opportunities),
            "roadmap" => Some(Self::Roadmap),
            "resume_review" => Some(Self::ResumeReview),
            "perks" => Some(Self::Perks),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DailyPlan => "a plan for today",
            Self::Goals => "goals worth setting",
            Self::Opportunities => "events, hackathons and internships",
            Self::Roadmap => "roadmap milestones",
            Self::ResumeReview => "a resume review",
            Self::Perks => "student and workplace perks",
        }
    }

    /// The exact JSON shape the model must return. Used both in the prompt and
    /// in the contract, so the two cannot drift apart.
    pub fn schema(self) -> Value {
        match self {
            Self::DailyPlan => json!({
                "items": [{"title": "…", "why": "…", "minutes": 30}]
            }),
            Self::Goals => json!({
                "items": [{
                    "title": "…", "metric": "leetcode_solves",
                    "target": 20.0, "why": "…"
                }]
            }),
            Self::Opportunities => json!({
                "items": [{
                    "title": "…", "type": "hackathon",
                    "url": "https://…", "why": "…"
                }]
            }),
            Self::Roadmap => json!({
                "items": [{
                    "title": "…", "description": "…",
                    "definitionOfDone": "…", "tag": "practice"
                }]
            }),
            Self::ResumeReview => json!({
                "strengths": ["…"], "gaps": ["…"], "edits": ["…"]
            }),
            Self::Perks => json!({
                "student": [{"name": "…", "what": "…", "where": "…"}],
                "workplace": [{"name": "…", "what": "…", "where": "…"}]
            }),
        }
    }
}

/// `POST /agent/copilot/generate` body.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopilotInput {
    pub kind: String,
    #[serde(default)]
    pub focus: Option<String>,
}

impl CopilotInput {
    pub fn resolved(&self) -> Result<(CopilotKind, Option<String>)> {
        let kind = CopilotKind::parse(&self.kind).ok_or_else(|| {
            Error::validation(
                "copilot",
                "kind",
                "must be daily_plan, goals, opportunities, roadmap, resume_review or perks",
            )
        })?;
        let focus = match self.focus.as_deref().map(str::trim) {
            Some(text) if !text.is_empty() => {
                if text.chars().count() > MAX_FOCUS_CHARS {
                    return Err(Error::validation(
                        "copilot",
                        "focus",
                        format!("a focus is limited to {MAX_FOCUS_CHARS} characters"),
                    ));
                }
                Some(text.to_string())
            }
            _ => None,
        };
        Ok((kind, focus))
    }
}

/// The reader's own rows, in the shape the prompt and the page both read.
///
/// `resume_text` is skipped when serialising: the page may show that a resume is
/// available and how long it is, but the text itself only travels to the model,
/// and only for a resume review.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotContext {
    pub today: String,
    pub profile: CopilotProfile,
    pub skills: Vec<CopilotSkill>,
    pub goals: Vec<CopilotGoal>,
    pub roadmap: Vec<CopilotMilestone>,
    pub applications: i64,
    /// The window a generated goal would run for, computed on the server so the
    /// page never does date arithmetic.
    pub goal_period: CopilotPeriod,
    pub opportunities: Vec<CopilotOpportunity>,
    pub resume: CopilotResume,
    #[serde(skip, default)]
    pub resume_text: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotProfile {
    pub name: String,
    pub college: String,
    pub target_roles: Vec<String>,
    pub target_locations: Vec<String>,
    pub remote_ok: bool,
    pub graduation_year: Option<i32>,
    pub goals_text: Option<String>,
    pub timezone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotSkill {
    pub name: String,
    pub category: String,
    pub status: String,
    pub level: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotGoal {
    pub title: String,
    pub metric: String,
    pub target: f64,
    pub progress: f64,
    pub period_end: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotMilestone {
    pub title: String,
    pub tag: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotOpportunity {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub organizer: String,
    pub url: String,
    pub deadline_at: Option<String>,
    pub location: Option<String>,
    pub remote: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotPeriod {
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotResume {
    pub available: bool,
    pub title: Option<String>,
    pub chars: usize,
}

/// The prompt for one kind. The context is rendered as JSON so the model reads
/// the same field names the page shows.
pub fn system_prompt(kind: CopilotKind, context: &CopilotContext, focus: Option<&str>) -> String {
    let mut data = match kind {
        CopilotKind::Perks => json!({ "profile": context.profile }),
        _ => serde_json::to_value(context).unwrap_or(Value::Null),
    };
    if kind == CopilotKind::ResumeReview {
        if let Some(text) = &context.resume_text {
            if let Some(obj) = data.as_object_mut() {
                obj.insert("resumeText".to_string(), json!(text));
            }
        }
    }
    let shape = kind.schema();
    let focus_line = focus
        .map(|f| format!("\nThe reader asked you to focus on: {f}\n"))
        .unwrap_or_default();
    format!(
        "You are the Place Me Copilot inside PLACE_ME, a student's career tracker.\n\
         Return ONLY one JSON object, with no prose, no markdown and no code fences.\n\
         The reader's data is below. Use only facts in it; never invent a company, \
         deadline, link or achievement. If the data is thin, say less.\n\
         Every string is a plain sentence under {MAX_ITEM_TEXT_CHARS} characters.\n\
         Keep it short: at most three items in any list.\n\
         Use these exact enum values: goal metric is leetcode_solves, github_commits, \
         applications or manual; roadmap tag is foundation, practice, portfolio or \
         job-search.\n\
         Never claim you took an action; you suggest, the reader applies.\n\
         {focus_line}\n\
         SHAPE (this is the whole answer, not an example of a larger object):\n\
         {shape}\n\n\
         DATA:\n{data}"
    )
}

fn invalid(reason: impl std::fmt::Display) -> Error {
    Error::validation("copilot", "output", reason)
}

fn obj(value: &Value) -> Result<&Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| invalid("the reply was not a JSON object"))
}

fn text(item: &Map<String, Value>, key: &str) -> Result<String> {
    let value = item
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if value.is_empty() {
        return Err(invalid(format!("\"{key}\" must be a non-empty string")));
    }
    if value.chars().count() > MAX_ITEM_TEXT_CHARS {
        return Err(invalid(format!("\"{key}\" is too long")));
    }
    Ok(value.to_string())
}

fn items(value: &Map<String, Value>, min: usize, max: usize) -> Result<Vec<Value>> {
    let list = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("\"items\" must be an array"))?;
    if list.len() < min || list.len() > max {
        return Err(invalid(format!(
            "expected between {min} and {max} items, got {}",
            list.len()
        )));
    }
    Ok(list.clone())
}

fn string_list(value: &Map<String, Value>, key: &str) -> Result<Vec<String>> {
    let list = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| invalid(format!("\"{key}\" must be an array")))?;
    if list.len() > 10 {
        return Err(invalid(format!("\"{key}\" has more than 10 entries")));
    }
    list.iter()
        .map(|entry| {
            let text = entry.as_str().map(str::trim).unwrap_or_default();
            if text.is_empty() {
                return Err(invalid(format!("\"{key}\" contains an empty entry")));
            }
            if text.chars().count() > MAX_ITEM_TEXT_CHARS {
                return Err(invalid(format!(
                    "\"{key}\" contains an entry that is too long"
                )));
            }
            Ok(text.to_string())
        })
        .collect()
}

/// Validate a model reply against its kind and normalise it to the stored shape.
///
/// Unknown keys are dropped rather than stored: the schema is the contract, and
/// a model that adds `"confidence"` should not quietly widen it.
pub fn validate_output(
    kind: CopilotKind,
    value: &Value,
    context: &CopilotContext,
) -> Result<Value> {
    let root = obj(value)?;
    match kind {
        CopilotKind::DailyPlan => {
            let list = items(root, 1, 8)?;
            let mut out = Vec::with_capacity(list.len());
            for entry in list {
                let item = obj(&entry)?;
                let minutes = item
                    .get("minutes")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| invalid("\"minutes\" must be a number"))?;
                if !(5.0..=480.0).contains(&minutes) {
                    return Err(invalid("\"minutes\" must be between 5 and 480"));
                }
                out.push(json!({
                    "title": text(item, "title")?,
                    "why": text(item, "why")?,
                    "minutes": minutes.round() as u64,
                }));
            }
            Ok(json!({ "items": out }))
        }
        CopilotKind::Goals => {
            let list = items(root, 1, 6)?;
            let mut out = Vec::with_capacity(list.len());
            for entry in list {
                let item = obj(&entry)?;
                let metric = text(item, "metric")?;
                if ![
                    "leetcode_solves",
                    "github_commits",
                    "applications",
                    "manual",
                ]
                .contains(&metric.as_str())
                {
                    return Err(invalid(
                        "\"metric\" must be leetcode_solves, github_commits, applications or manual",
                    ));
                }
                let target = item
                    .get("target")
                    .and_then(Value::as_f64)
                    .ok_or_else(|| invalid("\"target\" must be a number"))?;
                if !target.is_finite() || target <= 0.0 || target > 1_000_000.0 {
                    return Err(invalid("\"target\" must be a positive number"));
                }
                out.push(json!({
                    "title": text(item, "title")?,
                    "metric": metric,
                    "target": target,
                    "why": text(item, "why")?,
                }));
            }
            Ok(json!({ "items": out }))
        }
        CopilotKind::Opportunities => {
            let list = items(root, 1, 10)?;
            let mut out = Vec::with_capacity(list.len());
            for entry in list {
                let item = obj(&entry)?;
                let url = text(item, "url")?;
                if !context.opportunities.iter().any(|o| o.url == url) {
                    return Err(invalid(
                        "an opportunity was suggested that is not in the current feed",
                    ));
                }
                out.push(json!({
                    "title": text(item, "title")?,
                    "type": text(item, "type")?,
                    "url": url,
                    "why": text(item, "why")?,
                }));
            }
            Ok(json!({ "items": out }))
        }
        CopilotKind::Roadmap => {
            let list = items(root, 1, 8)?;
            let mut out = Vec::with_capacity(list.len());
            for entry in list {
                let item = obj(&entry)?;
                let tag = text(item, "tag")?;
                if !["foundation", "practice", "portfolio", "job-search"].contains(&tag.as_str()) {
                    return Err(invalid(
                        "\"tag\" must be foundation, practice, portfolio or job-search",
                    ));
                }
                out.push(json!({
                    "title": text(item, "title")?,
                    "description": text(item, "description")?,
                    "definitionOfDone": text(item, "definitionOfDone")?,
                    "tag": tag,
                }));
            }
            Ok(json!({ "items": out }))
        }
        CopilotKind::ResumeReview => {
            let strengths = string_list(root, "strengths")?;
            let gaps = string_list(root, "gaps")?;
            let edits = string_list(root, "edits")?;
            if strengths.len() + gaps.len() + edits.len() == 0 {
                return Err(invalid("the review was empty"));
            }
            Ok(json!({ "strengths": strengths, "gaps": gaps, "edits": edits }))
        }
        CopilotKind::Perks => {
            let read = |key: &str| -> Result<Vec<Value>> {
                let list = root
                    .get(key)
                    .and_then(Value::as_array)
                    .ok_or_else(|| invalid(format!("\"{key}\" must be an array")))?;
                if list.len() > 8 {
                    return Err(invalid(format!("\"{key}\" has more than 8 entries")));
                }
                list.iter()
                    .map(|entry| {
                        let item = obj(entry)?;
                        Ok(json!({
                            "name": text(item, "name")?,
                            "what": text(item, "what")?,
                            "where": text(item, "where")?,
                        }))
                    })
                    .collect()
            };
            let student = read("student")?;
            let workplace = read("workplace")?;
            if student.is_empty() && workplace.is_empty() {
                return Err(invalid("no perks were offered"));
            }
            Ok(json!({ "student": student, "workplace": workplace }))
        }
    }
}

/// Pull a JSON object out of a model reply.
///
/// Models wrap JSON in fences or add a sentence before it even when told not
/// to. Accepting the object is kinder than failing on punctuation, but the
/// result still has to pass [`validate_output`].
pub fn extract_json(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```")
        .map(|rest| rest.strip_prefix("json").unwrap_or(rest))
        .map(|rest| rest.trim().strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);
    if let Ok(value) = serde_json::from_str::<Value>(unfenced) {
        return Some(value);
    }
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&trimmed[start..=end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> CopilotContext {
        CopilotContext {
            today: "2026-10-20".into(),
            opportunities: vec![CopilotOpportunity {
                id: "o1".into(),
                title: "Hack Night".into(),
                kind: "hackathon".into(),
                organizer: "MLH".into(),
                url: "https://example.test/hack".into(),
                deadline_at: Some("2026-11-01T00:00:00Z".into()),
                location: None,
                remote: true,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn perks_prompt_omits_the_feed_and_names_the_enum_values() {
        let prompt = system_prompt(CopilotKind::Perks, &context(), None);
        assert!(!prompt.contains("Hack Night"));
        assert!(!prompt.contains("\"opportunities\""));
        assert!(prompt.contains("leetcode_solves"));
        assert!(prompt.contains("at most three items"));
    }

    #[test]
    fn kinds_round_trip() {
        for kind in CopilotKind::ALL {
            assert_eq!(CopilotKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn input_names_the_kind_and_bounds_the_focus() {
        let input = CopilotInput {
            kind: "goals".into(),
            focus: Some("  backend roles ".into()),
        };
        let (kind, focus) = input.resolved().unwrap();
        assert_eq!(kind, CopilotKind::Goals);
        assert_eq!(focus.as_deref(), Some("backend roles"));

        let unknown = CopilotInput {
            kind: "cover_letter".into(),
            focus: None,
        };
        assert!(unknown.resolved().is_err());

        let long = CopilotInput {
            kind: "goals".into(),
            focus: Some("x".repeat(MAX_FOCUS_CHARS + 1)),
        };
        assert!(long.resolved().is_err());
    }

    #[test]
    fn daily_plan_needs_a_reason_and_a_sane_duration() {
        let good = json!({"items": [
            {"title": "Ship the parser", "why": "it unblocks the demo", "minutes": 45},
        ]});
        let out = validate_output(CopilotKind::DailyPlan, &good, &context()).unwrap();
        assert_eq!(out["items"][0]["minutes"], 45);

        let no_why = json!({"items": [{"title": "X", "minutes": 30}]});
        assert!(validate_output(CopilotKind::DailyPlan, &no_why, &context()).is_err());

        let too_long = json!({"items": [{"title": "X", "why": "y", "minutes": 900}]});
        assert!(validate_output(CopilotKind::DailyPlan, &too_long, &context()).is_err());

        let empty = json!({"items": []});
        assert!(validate_output(CopilotKind::DailyPlan, &empty, &context()).is_err());
    }

    #[test]
    fn goal_metrics_have_to_be_ones_the_tracker_computes() {
        let good = json!({"items": [{
            "title": "Solve 40 problems", "metric": "leetcode_solves",
            "target": 40.0, "why": "practice"
        }]});
        assert!(validate_output(CopilotKind::Goals, &good, &context()).is_ok());

        let invented = json!({"items": [{
            "title": "Sleep more", "metric": "hours_slept", "target": 8.0, "why": "x"
        }]});
        assert!(validate_output(CopilotKind::Goals, &invented, &context()).is_err());
    }

    #[test]
    fn opportunity_links_must_come_from_the_feed() {
        let good = json!({"items": [{
            "title": "Hack Night", "type": "hackathon",
            "url": "https://example.test/hack", "why": "matches Rust"
        }]});
        assert!(validate_output(CopilotKind::Opportunities, &good, &context()).is_ok());

        let invented = json!({"items": [{
            "title": "Big Fake Hack", "type": "hackathon",
            "url": "https://example.test/fake", "why": "great prize"
        }]});
        assert!(validate_output(CopilotKind::Opportunities, &invented, &context()).is_err());
    }

    #[test]
    fn roadmap_items_carry_a_tag_and_a_checkable_definition() {
        let good = json!({"items": [{
            "title": "Ship one API", "description": "One endpoint, tested",
            "definitionOfDone": "curl returns 200 from a fresh clone",
            "tag": "portfolio"
        }]});
        assert!(validate_output(CopilotKind::Roadmap, &good, &context()).is_ok());

        let no_definition = json!({"items": [{
            "title": "Ship one API", "description": "…", "tag": "portfolio"
        }]});
        assert!(validate_output(CopilotKind::Roadmap, &no_definition, &context()).is_err());

        let unknown_tag = json!({"items": [{
            "title": "Ship one API", "description": "…",
            "definitionOfDone": "…", "tag": "vibes"
        }]});
        assert!(validate_output(CopilotKind::Roadmap, &unknown_tag, &context()).is_err());
    }

    #[test]
    fn resume_review_accepts_sections_and_rejects_an_empty_one() {
        let good = json!({
            "strengths": ["real projects"], "gaps": ["no metrics"], "edits": ["add numbers"]
        });
        assert!(validate_output(CopilotKind::ResumeReview, &good, &context()).is_ok());
        let empty = json!({"strengths": [], "gaps": [], "edits": []});
        assert!(validate_output(CopilotKind::ResumeReview, &empty, &context()).is_err());
    }

    #[test]
    fn perks_can_be_one_sided_but_not_empty() {
        let one_side = json!({
            "student": [{"name": "GitHub Student", "what": "free Pro", "where": "education.github.com"}],
            "workplace": []
        });
        assert!(validate_output(CopilotKind::Perks, &one_side, &context()).is_ok());
        let empty = json!({"student": [], "workplace": []});
        assert!(validate_output(CopilotKind::Perks, &empty, &context()).is_err());
    }

    #[test]
    fn json_is_extracted_from_fences_and_prose() {
        let fenced = "```json\n{\"items\": []}\n```";
        assert!(extract_json(fenced).is_some());
        let prose = "Here you go: {\"a\": 1} hope it helps";
        assert_eq!(extract_json(prose).unwrap()["a"], 1);
        assert!(extract_json("no json here").is_none());
    }

    #[test]
    fn resume_text_only_reaches_the_prompt_that_needs_it() {
        let mut ctx = context();
        ctx.resume_text = Some("SECRET-RESUME-BODY".into());
        let review = system_prompt(CopilotKind::ResumeReview, &ctx, None);
        assert!(review.contains("SECRET-RESUME-BODY"));
        let goals = system_prompt(CopilotKind::Goals, &ctx, None);
        assert!(!goals.contains("SECRET-RESUME-BODY"));
        assert!(!serde_json::to_string(&ctx)
            .unwrap()
            .contains("SECRET-RESUME-BODY"));
    }
}

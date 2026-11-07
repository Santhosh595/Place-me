//! Student eligibility checks: what the posting requires, against what the reader
//! has actually told us.
//!
//! The engine only answers from text it can quote. A requirement it cannot parse
//! is `unknown`, never `eligible`, and a missing profile fact is `unknown` rather
//! than a guess. That is the difference between a useful filter and a tool that
//! tells a final-year student to spend an evening on a role reserved for graduates.
//!
//! The verdict is a reading of one posting, not a legal determination. Work
//! authorization in particular is decided by the employer and the law, so the
//! result says what the text says and which fact it compared.

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityFacts {
    pub graduation_year: Option<i32>,
    pub degree: Option<String>,
    pub branch: Option<String>,
    pub needs_sponsorship: Option<bool>,
    pub available_months: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityRequest {
    pub text: String,
    #[serde(default)]
    pub facts: EligibilityFacts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckStatus {
    Eligible,
    NotEligible,
    Unknown,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityCheck {
    pub code: String,
    pub label: String,
    pub status: CheckStatus,
    /// The requirement as the posting stated it.
    pub requirement: String,
    /// The fact it was compared against, when one was supplied.
    pub profile: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityReport {
    /// `eligible`, `not-eligible`, `needs-review`, or `no-requirements`.
    pub verdict: String,
    pub checks: Vec<EligibilityCheck>,
    pub eligible: usize,
    pub not_eligible: usize,
    pub unknown: usize,
    pub notes: usize,
}

/// Run every check the text supports.
pub fn check(request: &EligibilityRequest) -> EligibilityReport {
    let text = request.text.trim();
    let mut checks = Vec::new();
    if !text.is_empty() {
        graduation_year(text, &request.facts, &mut checks);
        degree(text, &request.facts, &mut checks);
        branch(text, &request.facts, &mut checks);
        authorization(text, &request.facts, &mut checks);
        duration(text, &request.facts, &mut checks);
        unpaid(text, &mut checks);
    }

    let eligible = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Eligible)
        .count();
    let not_eligible = checks
        .iter()
        .filter(|c| c.status == CheckStatus::NotEligible)
        .count();
    let unknown = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Unknown)
        .count();
    let notes = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Note)
        .count();

    let verdict = if checks.is_empty() {
        "no-requirements"
    } else if not_eligible > 0 {
        "not-eligible"
    } else if unknown > 0 {
        "needs-review"
    } else {
        "eligible"
    };

    EligibilityReport {
        verdict: verdict.to_string(),
        checks,
        eligible,
        not_eligible,
        unknown,
        notes,
    }
}

fn graduation_year(text: &str, facts: &EligibilityFacts, out: &mut Vec<EligibilityCheck>) {
    let Ok(re) = Regex::new(
        r"(?i)(?:(?:batch|graduating|graduation|passing out|pass out|class of|year of passing|graduates?)[^\n.]{0,45}?(20\d{2})(?:[^\n.]{0,12}?(?:-|–|to|or)[^\n.]{0,6}?(20\d{2}))?|((20\d{2})(?:\s*(?:-|–|to|or)\s*(20\d{2}))?[^\n.]{0,30}?(?:batch|graduating|graduation|passing out|class of|graduates?)))",
    ) else {
        return;
    };
    let Some(caps) = re.captures(text) else {
        return;
    };
    let first = caps.get(1).or_else(|| caps.get(4));
    let second = caps.get(2).or_else(|| caps.get(5));
    let start: i32 = first.and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
    let end: i32 = second
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(start);
    let (low, high) = (start.min(end), start.max(end));
    let requirement = if low == high {
        format!("Graduating in {low}")
    } else {
        format!("Graduating in {low}–{high}")
    };
    let status = match facts.graduation_year {
        Some(year) if year >= low && year <= high => CheckStatus::Eligible,
        Some(_) => CheckStatus::NotEligible,
        None => CheckStatus::Unknown,
    };
    out.push(EligibilityCheck {
        code: "graduation_year".into(),
        label: "Graduation year".into(),
        status,
        requirement,
        profile: facts.graduation_year.map(|y| format!("Graduating in {y}")),
        detail: match status {
            CheckStatus::Eligible => format!("Your graduation year falls inside {low}–{high}."),
            CheckStatus::NotEligible => format!(
                "The posting restricts this to {low}–{high}; your profile says {}.",
                facts.graduation_year.unwrap_or_default()
            ),
            _ => "Add your graduation year in the profile to resolve this.".into(),
        },
    });
}

fn degree(text: &str, facts: &EligibilityFacts, out: &mut Vec<EligibilityCheck>) {
    let Ok(re) = Regex::new(
        r"(?i)\b(b\.?tech|b\.?e\.?|b\.?sc|b\.?s\.?|b\.?c\.?a|m\.?tech|m\.?e\.?|m\.?sc|m\.?c\.?a|m\.?b\.?a|bachelor(?:'?s)?|master(?:'?s)?|any degree)\b",
    ) else {
        return;
    };
    let required: Vec<String> = re
        .find_iter(text)
        .map(|m| canonical_degree(m.as_str()))
        .filter(|d| !d.is_empty())
        .collect();
    if required.is_empty() {
        return;
    }
    let unique: Vec<String> = dedupe(required);
    let shown: Vec<&str> = unique.iter().map(|d| display_degree(d)).collect();
    let requirement = format!("Degree: {}", shown.join(" or "));
    let profile = facts
        .degree
        .as_deref()
        .map(canonical_degree)
        .filter(|d| !d.is_empty());
    let any = unique.iter().any(|d| d == "any");
    let status = match profile.as_deref() {
        Some(value) if any || unique.iter().any(|d| d == value) => CheckStatus::Eligible,
        Some(_) => CheckStatus::NotEligible,
        None => CheckStatus::Unknown,
    };
    out.push(EligibilityCheck {
        code: "degree".into(),
        label: "Degree".into(),
        status,
        requirement,
        profile: profile.clone(),
        detail: match status {
            CheckStatus::Eligible => "Your degree matches the stated requirement.".into(),
            CheckStatus::NotEligible => format!(
                "The posting asks for {}; your profile says {}.",
                shown.join(" or "),
                profile.as_deref().map(display_degree).unwrap_or("")
            ),
            _ => "Add your degree to compare it with this posting.".into(),
        },
    });
}

fn branch(text: &str, facts: &EligibilityFacts, out: &mut Vec<EligibilityCheck>) {
    let Ok(re) = Regex::new(
        r"(?i)\b(cse|cs|computer science(?: and engineering)?|information technology|ece|electronics(?: and communication(?: engineering)?)?|eee|electrical(?: engineering)?|mechanical(?: engineering)?|civil(?: engineering)?|chemical(?: engineering)?)\b",
    ) else {
        return;
    };
    let required: Vec<String> = re
        .find_iter(text)
        .map(|m| canonical_branch(m.as_str()))
        .collect();
    if required.is_empty() {
        return;
    }
    let unique: Vec<String> = dedupe(required);
    let shown: Vec<&str> = unique.iter().map(|b| display_branch(b)).collect();
    let requirement = format!("Branch: {}", shown.join(", "));
    let profile = facts
        .branch
        .as_deref()
        .map(canonical_branch)
        .filter(|b| !b.is_empty());
    let status = match profile.as_deref() {
        Some(value) if unique.iter().any(|b| b == value) => CheckStatus::Eligible,
        Some(_) => CheckStatus::NotEligible,
        None => CheckStatus::Unknown,
    };
    out.push(EligibilityCheck {
        code: "branch".into(),
        label: "Branch".into(),
        status,
        requirement,
        profile: profile.clone(),
        detail: match status {
            CheckStatus::Eligible => "Your branch is one the posting names.".into(),
            CheckStatus::NotEligible => format!(
                "The posting lists {}; your profile says {}.",
                shown.join(" or "),
                profile.as_deref().map(display_degree).unwrap_or("")
            ),
            _ => "Add your branch to compare it with this posting.".into(),
        },
    });
}

fn authorization(text: &str, facts: &EligibilityFacts, out: &mut Vec<EligibilityCheck>) {
    let Ok(no_sponsor) = Regex::new(
        r"(?i)\b(no (?:visa )?sponsorship|sponsorship (?:is )?not available|unable to sponsor|without sponsorship)\b",
    ) else {
        return;
    };
    let Ok(auth) = Regex::new(
        r"(?i)\b(?:must be (?:legally )?authorized to work in|authorized to work in|work authorization in)\s+([a-z][a-z .]{1,30})",
    ) else {
        return;
    };
    let no_sponsorship = no_sponsor.is_match(text);
    let location = auth.captures(text).and_then(|c| c.get(1)).map(|m| {
        m.as_str()
            .trim_matches(|c: char| c == '.' || c.is_whitespace())
            .to_string()
    });
    if !no_sponsorship && location.is_none() {
        return;
    }
    let requirement = match (&location, no_sponsorship) {
        (Some(place), _) => format!("Authorized to work in {place}"),
        (None, true) => "Sponsorship is not available".to_string(),
        (None, false) => "Work authorization".to_string(),
    };
    let status = match facts.needs_sponsorship {
        Some(false) => CheckStatus::Eligible,
        Some(true) if no_sponsorship => CheckStatus::NotEligible,
        Some(true) => CheckStatus::Unknown,
        None => CheckStatus::Unknown,
    };
    out.push(EligibilityCheck {
        code: "work_authorization".into(),
        label: "Work authorization".into(),
        status,
        requirement,
        profile: facts
            .needs_sponsorship
            .map(|needs| if needs { "Needs sponsorship".into() } else { "No sponsorship needed".into() }),
        detail: match status {
            CheckStatus::Eligible => "You said you do not need sponsorship.".into(),
            CheckStatus::NotEligible => {
                "The posting says it cannot sponsor, and your profile says you need sponsorship."
                    .into()
            }
            _ => "Answer the sponsorship question to resolve this. The employer makes the final call.".into(),
        },
    });
}

fn duration(text: &str, facts: &EligibilityFacts, out: &mut Vec<EligibilityCheck>) {
    let Ok(re) = Regex::new(r"(?i)\b(\d{1,2})\s*(?:-|to)?\s*months?\b") else {
        return;
    };
    let Some(caps) = re.captures(text) else {
        return;
    };
    let required: i32 = caps[1].parse().unwrap_or(0);
    if !(1..=36).contains(&required) {
        return;
    }
    let status = match facts.available_months {
        Some(available) if available >= required => CheckStatus::Eligible,
        Some(_) => CheckStatus::NotEligible,
        None => CheckStatus::Unknown,
    };
    out.push(EligibilityCheck {
        code: "duration".into(),
        label: "Duration".into(),
        status,
        requirement: format!("{required} months"),
        profile: facts
            .available_months
            .map(|m| format!("{m} months available")),
        detail: match status {
            CheckStatus::Eligible => "Your available window covers the stated duration.".into(),
            CheckStatus::NotEligible => format!(
                "The role runs {required} months; your profile says {} available.",
                facts.available_months.unwrap_or_default()
            ),
            _ => "Add how many months you are available to resolve this.".into(),
        },
    });
}

fn unpaid(text: &str, out: &mut Vec<EligibilityCheck>) {
    let Ok(re) =
        Regex::new(r"(?i)\b(unpaid|without (?:a )?stipend|no stipend|stipend is not provided)\b")
    else {
        return;
    };
    let Some(m) = re.find(text) else { return };
    out.push(EligibilityCheck {
        code: "unpaid".into(),
        label: "Compensation".into(),
        status: CheckStatus::Note,
        requirement: "Unpaid".into(),
        profile: None,
        detail: format!(
            "The posting says “{}”. That is a preference to weigh, not an eligibility rule.",
            m.as_str()
        ),
    });
}

fn display_degree(value: &str) -> &str {
    match value {
        "bachelor" => "bachelor's",
        "master" => "master's",
        "any" => "any degree",
        other => other,
    }
}

fn display_branch(value: &str) -> &str {
    match value {
        "cse" => "CSE",
        "it" => "IT",
        "ece" => "ECE",
        "eee" => "EEE",
        "mechanical" => "Mechanical",
        "civil" => "Civil",
        "chemical" => "Chemical",
        other => other,
    }
}

fn canonical_degree(raw: &str) -> String {
    let value = raw.to_lowercase().replace(['.', ' '], "");
    match value.as_str() {
        "btech" | "be" | "bsc" | "bs" | "bca" | "bachelors" | "bachelor" => "bachelor".into(),
        "mtech" | "me" | "msc" | "mca" | "mba" | "masters" | "master" => "master".into(),
        "anydegree" => "any".into(),
        _ => value,
    }
}

fn canonical_branch(raw: &str) -> String {
    let value = raw.to_lowercase();
    if value.contains("computer") || value == "cs" || value == "cse" {
        "cse".into()
    } else if value.contains("information technology") || value == "it" {
        "it".into()
    } else if value.contains("electronics") || value == "ece" {
        "ece".into()
    } else if value.contains("electrical") || value == "eee" {
        "eee".into()
    } else if value.contains("mechanical") {
        "mechanical".into()
    } else if value.contains("civil") {
        "civil".into()
    } else if value.contains("chemical") {
        "chemical".into()
    } else {
        value.trim().to_string()
    }
}

fn dedupe(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for value in values {
        if !value.is_empty() && !out.iter().any(|existing| existing == &value) {
            out.push(value);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> EligibilityFacts {
        EligibilityFacts {
            graduation_year: Some(2027),
            degree: Some("B.Tech".into()),
            branch: Some("Computer Science".into()),
            needs_sponsorship: Some(false),
            available_months: Some(6),
        }
    }

    #[test]
    fn a_matching_student_is_eligible() {
        let report = check(&EligibilityRequest {
            text: "Final-year students graduating in 2027 with a B.Tech in CSE. 6 months internship. No sponsorship needed.".into(),
            facts: facts(),
        });
        assert_eq!(report.verdict, "eligible", "{report:?}");
        assert_eq!(report.not_eligible, 0);
    }

    #[test]
    fn a_wrong_graduation_year_is_not_eligible() {
        let report = check(&EligibilityRequest {
            text: "Open to the 2025-2026 graduating batch.".into(),
            facts: facts(),
        });
        assert_eq!(report.verdict, "not-eligible", "{report:?}");
        let row = report
            .checks
            .iter()
            .find(|c| c.code == "graduation_year")
            .unwrap();
        assert_eq!(row.status, CheckStatus::NotEligible);
    }

    #[test]
    fn a_missing_fact_is_unknown_not_eligible() {
        let report = check(&EligibilityRequest {
            text: "Open to the 2027 graduating batch.".into(),
            facts: EligibilityFacts::default(),
        });
        assert_eq!(report.verdict, "needs-review", "{report:?}");
        assert_eq!(report.unknown, 1);
    }

    #[test]
    fn sponsorship_block_is_a_failure_when_needed() {
        let report = check(&EligibilityRequest {
            text: "We are unable to sponsor visas for this role.".into(),
            facts: EligibilityFacts {
                needs_sponsorship: Some(true),
                ..facts()
            },
        });
        assert_eq!(report.verdict, "not-eligible", "{report:?}");
    }

    #[test]
    fn an_unpaid_role_is_a_note_not_a_rejection() {
        let report = check(&EligibilityRequest {
            text: "This is an unpaid internship for 3 months.".into(),
            facts: facts(),
        });
        assert_eq!(report.notes, 1, "{report:?}");
        assert_eq!(report.verdict, "eligible", "{report:?}");
    }

    #[test]
    fn no_parseable_requirement_says_so() {
        let report = check(&EligibilityRequest {
            text: "We build developer tools.".into(),
            facts: facts(),
        });
        assert_eq!(report.verdict, "no-requirements", "{report:?}");
    }
}

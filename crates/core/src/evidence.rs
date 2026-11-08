//! The Evidence Ledger: what the reader can point at, grouped by the skill it
//! supports.
//!
//! This does not invent a second store. Growth records and skill-tagged learning
//! resources already hold the proof a student collects, so the ledger is a
//! projection over those rows. A skill marked done with no linked proof is
//! `unsupported`, not `demonstrated`, and the UI is expected to say so.
//!
//! Proof strength is a label, not a score. A deployed case study with a URL is
//! stronger evidence than a bare skill name, but no arithmetic can turn that into
//! "78% ready". The ledger reports counts and the strongest label present.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::enums::SkillStatus;
use crate::growth::GrowthItem;
use crate::models::{Resource, Skill};

/// Growth kinds that can support a claim. Plan and network records are
/// deliberately absent: a coffee chat is useful, but it is not proof of a skill.
pub const PROOF_KINDS: &[&str] = &[
    "brag",
    "skill_evidence",
    "case_study",
    "github_audit",
    "public_profile",
    "offer",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerItem {
    pub id: String,
    /// The growth kind, or `resource` for a saved learning resource.
    pub kind: String,
    pub title: String,
    pub detail: Option<String>,
    pub url: Option<String>,
    pub skills: Vec<String>,
    pub status: String,
    /// `strong`, `medium`, `light`, or `learning`.
    pub strength: String,
    pub occurred_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillCoverage {
    pub skill: String,
    pub tracked: bool,
    pub done: bool,
    pub evidence_count: usize,
    /// `demonstrated`, `unsupported`, `learning`, or `untracked`.
    pub state: String,
    /// The strongest proof linked to this skill, or `none`.
    pub strength: String,
    pub last_evidence_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerTotals {
    pub evidence: usize,
    pub skills_tracked: usize,
    pub demonstrated: usize,
    pub unsupported: usize,
    pub learning: usize,
    pub untracked_skills: usize,
    /// `demonstrated / skills_tracked`, one decimal place. Zero when there are no
    /// tracked skills; "100% of nothing" is not a result.
    pub evidence_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceLedger {
    pub items: Vec<LedgerItem>,
    pub skills: Vec<SkillCoverage>,
    pub totals: LedgerTotals,
}

/// Project growth records, tagged resources and tracked skills into one ledger.
pub fn build(growth: &[GrowthItem], resources: &[Resource], skills: &[Skill]) -> EvidenceLedger {
    let mut items = Vec::new();

    for item in growth {
        if !PROOF_KINDS.contains(&item.kind.as_str()) || item.status == "archived" {
            continue;
        }
        items.push(LedgerItem {
            id: format!("growth:{}", item.id),
            kind: item.kind.clone(),
            title: item.title.clone(),
            detail: detail_for(item),
            url: url_for(item),
            skills: skills_for_growth(item),
            status: item.status.clone(),
            strength: strength_for(item, item.url.as_deref()),
            occurred_at: item.updated_at.clone(),
        });
    }

    for resource in resources {
        if resource.skill_tags.is_empty() {
            continue;
        }
        items.push(LedgerItem {
            id: format!("resource:{}", resource.id.0),
            kind: "resource".to_string(),
            title: resource.title.clone(),
            detail: resource.description.clone(),
            url: Some(resource.url.clone()),
            skills: clean_skills(resource.skill_tags.iter()),
            status: resource.status.as_str().to_string(),
            strength: "learning".to_string(),
            occurred_at: resource.updated_at.clone(),
        });
    }

    items.sort_by(|a, b| {
        strength_rank(&b.strength)
            .cmp(&strength_rank(&a.strength))
            .then_with(|| b.occurred_at.cmp(&a.occurred_at))
            .then_with(|| a.title.cmp(&b.title))
    });

    let mut evidence_by_skill: BTreeMap<String, Vec<&LedgerItem>> = BTreeMap::new();
    for item in &items {
        for skill in &item.skills {
            evidence_by_skill
                .entry(skill.to_lowercase())
                .or_default()
                .push(item);
        }
    }

    let tracked: BTreeMap<String, &Skill> = skills
        .iter()
        .map(|skill| (skill.name.trim().to_lowercase(), skill))
        .filter(|(name, _)| !name.is_empty())
        .collect();

    let mut coverage: Vec<SkillCoverage> = Vec::new();
    for (key, skill) in &tracked {
        let linked = evidence_by_skill.get(key).map(Vec::as_slice).unwrap_or(&[]);
        let done = skill.status == SkillStatus::Done;
        let state = match (done, linked.is_empty()) {
            (true, false) => "demonstrated",
            (true, true) => "unsupported",
            (false, false) => "learning",
            (false, true) => "learning",
        };
        coverage.push(SkillCoverage {
            skill: skill.name.clone(),
            tracked: true,
            done,
            evidence_count: linked.len(),
            state: state.to_string(),
            strength: best_strength(linked),
            last_evidence_at: linked.iter().map(|i| i.occurred_at.clone()).max(),
        });
    }
    for (key, linked) in &evidence_by_skill {
        if tracked.contains_key(key) {
            continue;
        }
        coverage.push(SkillCoverage {
            skill: linked
                .first()
                .and_then(|item| {
                    item.skills
                        .iter()
                        .find(|name| name.eq_ignore_ascii_case(key))
                        .cloned()
                })
                .unwrap_or_else(|| key.clone()),
            tracked: false,
            done: false,
            evidence_count: linked.len(),
            state: "untracked".to_string(),
            strength: best_strength(linked),
            last_evidence_at: linked.iter().map(|i| i.occurred_at.clone()).max(),
        });
    }

    coverage.sort_by(|a, b| {
        state_rank(&a.state)
            .cmp(&state_rank(&b.state))
            .then_with(|| b.evidence_count.cmp(&a.evidence_count))
            .then_with(|| a.skill.to_lowercase().cmp(&b.skill.to_lowercase()))
    });

    let demonstrated = coverage
        .iter()
        .filter(|c| c.state == "demonstrated")
        .count();
    let unsupported = coverage.iter().filter(|c| c.state == "unsupported").count();
    let learning = coverage.iter().filter(|c| c.state == "learning").count();
    let untracked = coverage.iter().filter(|c| c.state == "untracked").count();
    let tracked_count = tracked.len();
    let evidence_count = items.iter().filter(|i| !i.skills.is_empty()).count();

    EvidenceLedger {
        items,
        skills: coverage,
        totals: LedgerTotals {
            evidence: evidence_count,
            skills_tracked: tracked_count,
            demonstrated,
            unsupported,
            learning,
            untracked_skills: untracked,
            evidence_percent: if tracked_count == 0 {
                0.0
            } else {
                ((demonstrated as f64 / tracked_count as f64) * 1000.0).round() / 10.0
            },
        },
    }
}

fn detail_for(item: &GrowthItem) -> Option<String> {
    const KEYS: &[&str] = &[
        "proof",
        "result",
        "impact",
        "evidence",
        "metrics",
        "summary",
        "answer",
        "problem",
        "compensation",
        "headline",
        "about",
        "gaps",
    ];
    if item.kind == "github_audit" {
        if let Some(next) = json_text(item.data.get("nextChange")) {
            return Some(format!("Next change: {next}"));
        }
    }
    KEYS.iter().find_map(|key| json_text(item.data.get(key)))
}

fn url_for(item: &GrowthItem) -> Option<String> {
    item.url
        .clone()
        .or_else(|| json_text(item.data.get("evidenceUrl")))
        .or_else(|| json_text(item.data.get("repo")))
        .or_else(|| json_text(item.data.get("website")))
        .or_else(|| {
            json_text(item.data.get("links")).and_then(|links| {
                links
                    .split([',', ' ', '\n'])
                    .map(str::trim)
                    .find(|value| value.starts_with("http://") || value.starts_with("https://"))
                    .map(str::to_string)
            })
        })
}

fn skills_for_growth(item: &GrowthItem) -> Vec<String> {
    let mut names = item.tags.clone();
    if item.kind == "skill_evidence" {
        names.push(item.title.clone());
    }
    if let Some(raw) = item.data.get("skills") {
        match raw {
            serde_json::Value::Array(values) => {
                names.extend(
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_string)),
                );
            }
            serde_json::Value::String(text) => {
                names.extend(text.split(',').map(str::to_string));
            }
            _ => {}
        }
    }
    clean_skills(names.iter())
}

fn clean_skills<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in values {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        let key = name.to_lowercase();
        if seen.insert(key) {
            out.push(name.to_string());
        }
    }
    out
}

fn json_text(value: Option<&serde_json::Value>) -> Option<String> {
    match value? {
        serde_json::Value::String(text) => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_string())
        }
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::Array(values) => {
            let parts: Vec<String> = values
                .iter()
                .filter_map(|value| json_text(Some(value)))
                .collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        }
        _ => None,
    }
}

fn strength_for(item: &GrowthItem, url: Option<&str>) -> String {
    let has_url = url.is_some_and(|url| !url.trim().is_empty());
    match item.kind.as_str() {
        "offer" => "strong".to_string(),
        "case_study" | "github_audit" if has_url => "strong".to_string(),
        "case_study" | "github_audit" => "medium".to_string(),
        "skill_evidence" if has_url => "strong".to_string(),
        "skill_evidence" => "light".to_string(),
        "brag" if has_url => "medium".to_string(),
        "brag" => "light".to_string(),
        "public_profile" if has_url => "medium".to_string(),
        _ => "light".to_string(),
    }
}

fn strength_rank(strength: &str) -> u8 {
    match strength {
        "strong" => 3,
        "medium" => 2,
        "light" => 1,
        _ => 0,
    }
}

fn best_strength(items: &[&LedgerItem]) -> String {
    items
        .iter()
        .max_by_key(|item| strength_rank(&item.strength))
        .map(|item| item.strength.clone())
        .unwrap_or_else(|| "none".to_string())
}

fn state_rank(state: &str) -> u8 {
    match state {
        "unsupported" => 0,
        "demonstrated" => 1,
        "learning" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::growth::GrowthKind;

    fn skill(name: &str, status: SkillStatus) -> Skill {
        Skill {
            id: crate::ids::SkillId(uuid::Uuid::nil()),
            name: name.to_string(),
            category: "language".to_string(),
            status,
            level: 3,
            target_date: None,
            notes: None,
            source: crate::enums::SkillSource::Manual,
            completed_at: None,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    fn growth(kind: GrowthKind, title: &str, skills: &str, url: Option<&str>) -> GrowthItem {
        GrowthItem {
            id: uuid::Uuid::nil().to_string(),
            kind: kind.as_str().to_string(),
            title: title.to_string(),
            status: "done".to_string(),
            due_date: None,
            company: None,
            role: None,
            url: url.map(str::to_string),
            tags: Vec::new(),
            data: serde_json::json!({ "skills": skills, "proof": "A shipped project" }),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-02T00:00:00Z".to_string(),
        }
    }

    fn resource(skill: &str) -> Resource {
        Resource {
            id: crate::ids::ResourceId(uuid::Uuid::nil()),
            url: "https://example.com/course".to_string(),
            title: "A course".to_string(),
            description: None,
            r#type: crate::enums::ResourceType::Course,
            skill_tags: vec![skill.to_string()],
            status: crate::enums::ResourceStatus::Done,
            favicon: None,
            last_checked_at: None,
            link_ok: None,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn a_done_skill_with_proof_is_demonstrated() {
        let ledger = build(
            &[growth(
                GrowthKind::CaseStudy,
                "Search API",
                "Rust",
                Some("https://example.com"),
            )],
            &[],
            &[skill("Rust", SkillStatus::Done)],
        );
        assert_eq!(ledger.totals.demonstrated, 1);
        assert_eq!(ledger.skills[0].state, "demonstrated");
        assert_eq!(ledger.skills[0].strength, "strong");
        assert_eq!(ledger.items[0].skills, vec!["Rust"]);
    }

    #[test]
    fn a_done_skill_without_proof_is_unsupported() {
        let ledger = build(&[], &[], &[skill("Rust", SkillStatus::Done)]);
        assert_eq!(ledger.totals.unsupported, 1);
        assert_eq!(ledger.totals.demonstrated, 0);
        assert_eq!(ledger.skills[0].state, "unsupported");
        assert_eq!(ledger.skills[0].strength, "none");
    }

    #[test]
    fn evidence_for_an_untracked_skill_is_surfaced_not_counted() {
        let ledger = build(
            &[growth(GrowthKind::Brag, "Won a hackathon", "Go", None)],
            &[],
            &[skill("Rust", SkillStatus::Done)],
        );
        assert_eq!(ledger.totals.untracked_skills, 1);
        assert_eq!(ledger.totals.demonstrated, 0);
        assert!(ledger
            .skills
            .iter()
            .any(|s| s.skill == "Go" && s.state == "untracked"));
    }

    #[test]
    fn tagged_resources_are_learning_evidence() {
        let ledger = build(
            &[],
            &[resource("Rust")],
            &[skill("Rust", SkillStatus::Done)],
        );
        assert_eq!(ledger.items.len(), 1);
        assert_eq!(ledger.items[0].strength, "learning");
        assert_eq!(ledger.skills[0].state, "demonstrated");
    }

    #[test]
    fn percent_is_zero_with_no_tracked_skills() {
        let ledger = build(&[], &[], &[]);
        assert_eq!(ledger.totals.evidence_percent, 0.0);
        assert_eq!(ledger.totals.skills_tracked, 0);
    }
}

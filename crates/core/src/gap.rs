//! The Gap Analyzer: what a job description asks for, against what the reader
//! can actually show.
//!
//! # Three states, and why there are exactly three
//!
//! | state | meaning |
//! |---|---|
//! | **Demonstrated** | the skill is marked done in Learning *and* something backs it up — a URL, a repository, a note |
//! | **Claimed** | the reader has the skill, with nothing behind it |
//! | **Missing** | the job asks for it and the reader has not claimed it |
//!
//! The middle state is the whole point. A tool that only counts "have / have
//! not" tells a student that listing React gets them the same credit as a
//! deployed project that uses it, and the honest answer is that it does not —
//! but neither is an unsupported claim the same as no claim at all.
//!
//! # Coverage, and why it is not called a readiness score
//!
//! Coverage is `demonstrated + claimed` over `required`, shown as a count AND
//! a percentage WITH THE FORMULA ON THE PAGE. Two reasons for the formula
//! being visible:
//!
//! 1. It is checkable. A reader can disagree with the number and see exactly
//!    what it was computed from.
//! 2. It stops the number being read as a verdict on the person. A percentage
//!    of a list of skills is a measurement of a list. The same number labelled
//!    "job readiness" is a claim about someone's employability that this data
//!    cannot support, and the brief rules it out.
//!
//! `evidence_coverage` is reported separately and is the number worth optimising:
//! demonstrated over required. It answers "how much of this can I point at",
//! which is a different and much more useful question.

use serde::{Deserialize, Serialize};

use crate::skills::Taxonomy;

/// What the reader claims to have, and what backs it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// The canonical skill name.
    pub skill: String,
    /// True when the reader has marked it done in Learning.
    pub done: bool,
    /// A URL, a repository, a note -- anything that can be opened. `None` is
    /// what makes a claim "claimed" rather than "demonstrated".
    pub evidence: Option<String>,
}

impl Claim {
    fn state(&self) -> SkillState {
        if self.done
            && self
                .evidence
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some()
        {
            SkillState::Demonstrated
        } else if self.done {
            SkillState::Claimed
        } else {
            SkillState::Missing
        }
    }
}

/// Where a skill stands against the job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillState {
    Demonstrated,
    Claimed,
    Missing,
}

impl SkillState {
    pub fn label(self) -> &'static str {
        match self {
            SkillState::Demonstrated => "Demonstrated",
            SkillState::Claimed => "Claimed",
            SkillState::Missing => "Missing",
        }
    }

    /// Why a skill is in this state, in words the reader can act on.
    ///
    /// The `Claimed` line is the one that matters. "Mark it done and add a link"
    /// tells a student that the thing that would move this row is not more
    /// skill but more evidence, which is usually not what they expect.
    pub fn explain(self) -> &'static str {
        match self {
            SkillState::Demonstrated => "Done, with something you can point at.",
            SkillState::Claimed => {
                "Marked done, with nothing behind it yet. Add a link and this becomes demonstrated."
            }
            SkillState::Missing => "The job asks for this and you have not claimed it.",
        }
    }
}

/// One row of the analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillGap {
    pub skill: String,
    pub category: Option<String>,
    pub state: SkillState,
    pub evidence: Option<String>,
    /// How many times the job description asked for it. The brief ranks next
    /// actions by this first, so it is part of the row rather than a report
    /// somewhere else.
    pub mentions: usize,
}

/// A term in the job description that looks technical but is not in the
/// dictionary.
///
/// This is the honesty panel. A fixed dictionary will always be missing things,
/// and silently dropping them makes the analysis look complete when it is not.
/// Showing them says: "here is what I could not place, check whether it
/// matters".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnrecognizedTerm {
    pub term: String,
    pub mentions: usize,
}

/// The whole analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GapAnalysis {
    pub required: Vec<SkillGap>,
    /// Terms that look technical and are not in the dictionary.
    pub unrecognized: Vec<UnrecognizedTerm>,
    pub demonstrated: usize,
    pub claimed: usize,
    pub missing: usize,
    /// `(demonstrated + claimed) / required`.
    pub coverage_numerator: usize,
    pub coverage_denominator: usize,
    /// Rounded to one decimal place. 0 when there is nothing required, because
    /// "100% of nothing" is not a result.
    pub coverage_percent: f64,
    /// `demonstrated / required`. The number worth watching.
    pub evidence_numerator: usize,
    pub evidence_denominator: usize,
    pub evidence_percent: f64,
    /// The formula, rendered. Shown on the page so the numbers are checkable.
    pub coverage_formula: String,
    pub evidence_formula: String,
}

/// Analyse one job description against the reader's claims.
///
/// `taxonomy` supplies both the dictionary and the extraction; `claims` is what
/// the reader has told us, already canonicalised by the caller.
pub fn analyze(taxonomy: &Taxonomy, job_text: &str, claims: &[Claim]) -> GapAnalysis {
    // How often each canonical skill appears, so "rank by frequency in the JD"
    // has a number behind it rather than a first-mention heuristic. This comes
    // from the taxonomy's own counting pass rather than from `extract`, which
    // deduplicates -- a description that says Python three times has to count
    // as three.
    let mentions = taxonomy.count_occurrences(job_text);

    let required: Vec<SkillGap> = mentions
        .iter()
        .map(|(name, count)| {
            let claim = claims.iter().find(|c| c.skill.eq_ignore_ascii_case(name));
            let state = claim.map(Claim::state).unwrap_or(SkillState::Missing);
            SkillGap {
                skill: name.clone(),
                category: taxonomy.category_of(name).map(str::to_string),
                state,
                evidence: claim.and_then(|c| c.evidence.clone()),
                mentions: *count,
            }
        })
        .collect();

    let demonstrated = required
        .iter()
        .filter(|g| g.state == SkillState::Demonstrated)
        .count();
    let claimed = required
        .iter()
        .filter(|g| g.state == SkillState::Claimed)
        .count();
    let missing = required
        .iter()
        .filter(|g| g.state == SkillState::Missing)
        .count();

    // 100 * numerator / denominator, to one decimal. Written this way so the
    // page's formula and this computation are the same expression.
    let pct = |num: usize, den: usize| -> f64 {
        if den == 0 {
            0.0
        } else {
            ((num as f64 * 1000.0) / den as f64).round() / 10.0
        }
    };

    GapAnalysis {
        coverage_numerator: demonstrated + claimed,
        coverage_denominator: required.len(),
        coverage_percent: pct(demonstrated + claimed, required.len()),
        coverage_formula: "(demonstrated + claimed) ÷ required skills × 100".to_string(),
        evidence_numerator: demonstrated,
        evidence_denominator: required.len(),
        evidence_percent: pct(demonstrated, required.len()),
        evidence_formula: "demonstrated ÷ required skills × 100".to_string(),
        demonstrated,
        claimed,
        missing,
        unrecognized: unrecognized_terms(taxonomy, job_text),
        required,
    }
}

/// The next thing to do, ranked.
///
/// The brief's order: **frequency in the job description first, then
/// dependency**. "Dependency" is taken as the reader's own learning order --
/// the skill they have listed before this one. A skill that everything else
/// needs is worth doing before a skill nothing else needs, even when the
/// description mentions it once.
pub fn next_actions(analysis: &GapAnalysis, claims: &[Claim]) -> Vec<String> {
    let mut gaps: Vec<&SkillGap> = analysis
        .required
        .iter()
        .filter(|g| g.state != SkillState::Demonstrated)
        .collect();
    gaps.sort_by(|a, b| {
        b.mentions
            .cmp(&a.mentions)
            .then_with(|| dependency_rank(a, claims).cmp(&dependency_rank(b, claims)))
            .then_with(|| a.skill.cmp(&b.skill))
    });
    gaps.into_iter().take(3).map(|g| g.skill.clone()).collect()
}

/// Position in the reader's own learning queue. 0 means "not in the queue at
/// all", which sorts first -- a skill they have not queued is more actionable
/// than one buried at the end of a long list.
fn dependency_rank(g: &SkillGap, claims: &[Claim]) -> usize {
    claims
        .iter()
        .position(|c| c.skill.eq_ignore_ascii_case(&g.skill))
        .unwrap_or(0)
}

/// Technical-looking words the dictionary does not know.
///
/// The heuristic is deliberately blunt: a word that is not in the dictionary,
/// appears in Title Case or ALL CAPS in the original text, and is not a
/// sentence-initial ordinary word. This over-reports rather than under-reports,
/// because a panel with one irrelevant word in it is a small cost, and a
/// silently-missing requirement is the failure the whole feature exists to
/// prevent.
pub fn unrecognized_terms(taxonomy: &Taxonomy, job_text: &str) -> Vec<UnrecognizedTerm> {
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for word in job_text.split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#') {
        let w = word.trim();
        // Long enough to be a term, short enough not to be a sentence.
        if w.len() < 3 || w.len() > 24 {
            continue;
        }
        if taxonomy.knows(w) {
            continue;
        }
        // Must look like a proper noun or an acronym to be interesting.
        let first = w.chars().next().unwrap_or(' ');
        let all_upper = w.chars().all(|c| !c.is_lowercase());
        let title_case =
            first.is_uppercase() && w.chars().filter(|c| c.is_uppercase()).count() >= 2;
        if !(all_upper || title_case) {
            continue;
        }
        *counts.entry(w.to_string()).or_insert(0) += 1;
    }
    let mut out: Vec<UnrecognizedTerm> = counts
        .into_iter()
        .map(|(term, mentions)| UnrecognizedTerm { term, mentions })
        .collect();
    // Most-mentioned first, then alphabetical, so the list is stable.
    out.sort_by(|a, b| {
        b.mentions
            .cmp(&a.mentions)
            .then_with(|| a.term.cmp(&b.term))
    });
    out.truncate(12);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const JD: &str = "We need a backend engineer with Python and PostgreSQL. \
        Docker experience required. Some Kubernetes. You will work with React \
        and TypeScript. Python is used heavily here.";

    fn claim(skill: &str, done: bool, evidence: Option<&str>) -> Claim {
        Claim {
            skill: skill.to_string(),
            done,
            evidence: evidence.map(str::to_string),
        }
    }

    #[test]
    fn a_skill_with_evidence_and_done_is_demonstrated() {
        let t = Taxonomy::embedded();
        let a = analyze(
            &t,
            "Python",
            &[claim("Python", true, Some("https://x.dev"))],
        );
        assert_eq!(a.required[0].state, SkillState::Demonstrated);
    }

    #[test]
    fn a_done_skill_with_no_evidence_is_claimed_not_demonstrated() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Python", &[claim("Python", true, None)]);
        assert_eq!(a.required[0].state, SkillState::Claimed);
    }

    #[test]
    fn blank_evidence_is_not_evidence() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Python", &[claim("Python", true, Some("   "))]);
        assert_eq!(a.required[0].state, SkillState::Claimed);
    }

    #[test]
    fn a_skill_the_reader_has_not_claimed_is_missing() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Python and Docker", &[claim("Python", true, None)]);
        let docker = a.required.iter().find(|g| g.skill == "Docker").unwrap();
        assert_eq!(docker.state, SkillState::Missing);
    }

    #[test]
    fn all_three_states_are_reachable_in_one_analysis() {
        let t = Taxonomy::embedded();
        let a = analyze(
            &t,
            "Python, Docker and Kubernetes",
            &[
                claim("Python", true, Some("https://repo")),
                claim("Docker", true, None),
            ],
        );
        assert_eq!(a.demonstrated, 1);
        assert_eq!(a.claimed, 1);
        assert_eq!(a.missing, 1);
    }

    #[test]
    fn coverage_counts_demonstrated_and_claimed() {
        let t = Taxonomy::embedded();
        let a = analyze(
            &t,
            "Python, Docker, Kubernetes, Redis",
            &[
                claim("Python", true, Some("https://repo")),
                claim("Docker", true, None),
            ],
        );
        assert_eq!(a.coverage_numerator, 2);
        assert_eq!(a.coverage_denominator, 4);
        assert_eq!(a.coverage_percent, 50.0);
    }

    #[test]
    fn evidence_coverage_is_a_different_and_smaller_number() {
        let t = Taxonomy::embedded();
        let a = analyze(
            &t,
            "Python, Docker",
            &[
                claim("Python", true, Some("https://repo")),
                claim("Docker", true, None),
            ],
        );
        assert_eq!(a.coverage_percent, 100.0, "both are claimed or better");
        assert_eq!(a.evidence_percent, 50.0, "only one has anything behind it");
    }

    #[test]
    fn an_empty_job_description_is_zero_not_a_hundred_percent() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "", &[]);
        assert_eq!(a.coverage_denominator, 0);
        assert_eq!(a.coverage_percent, 0.0);
        assert_eq!(a.evidence_percent, 0.0);
    }

    #[test]
    fn the_formula_is_reported_so_the_number_is_checkable() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Python", &[]);
        assert!(a.coverage_formula.contains("demonstrated"));
        assert!(a.coverage_formula.contains("required"));
        assert!(a.evidence_formula.contains("demonstrated"));
    }

    #[test]
    fn frequencies_are_counted_not_guessed() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, JD, &[]);
        let python = a.required.iter().find(|g| g.skill == "Python").unwrap();
        assert_eq!(python.mentions, 2, "Python appears twice in the fixture");
        let docker = a.required.iter().find(|g| g.skill == "Docker").unwrap();
        assert_eq!(docker.mentions, 1);
    }

    #[test]
    fn next_actions_prefer_what_the_job_asks_for_most() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, JD, &[]);
        let acts = next_actions(&a, &[]);
        assert_eq!(acts.len(), 3, "the brief asks for three");
        assert_eq!(acts[0], "Python", "Python is mentioned twice; {acts:?}");
    }

    #[test]
    fn next_actions_skip_anything_already_demonstrated() {
        let t = Taxonomy::embedded();
        let a = analyze(
            &t,
            "Python and Docker",
            &[claim("Python", true, Some("https://repo"))],
        );
        let acts = next_actions(&a, &[]);
        assert!(!acts.contains(&"Python".to_string()), "{acts:?}");
    }

    #[test]
    fn unrecognized_terms_are_reported_rather_than_dropped_silently() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Experience with Kubernetes and UnderwaterBasket", &[]);
        let terms: Vec<&str> = a.unrecognized.iter().map(|u| u.term.as_str()).collect();
        assert!(terms.contains(&"UnderwaterBasket"), "{terms:?}");
        assert!(
            !terms.contains(&"Kubernetes"),
            "known skills are not unrecognized"
        );
    }

    #[test]
    fn a_sentence_initial_capital_is_not_a_term() {
        let t = Taxonomy::embedded();
        let a = analyze(&t, "Backend Engineer wanted", &[]);
        let terms: Vec<&str> = a.unrecognized.iter().map(|u| u.term.as_str()).collect();
        assert!(!terms.contains(&"Backend"), "{terms:?}");
        assert!(!terms.contains(&"Engineer"), "{terms:?}");
    }
}

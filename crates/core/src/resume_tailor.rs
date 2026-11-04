//! Deterministic resume tailoring.
//!
//! This module ranks the entries the reader already has against the words a job
//! description actually uses. It does not write resume text: the entry title,
//! section and detail are copied unchanged, and every reported keyword is a
//! token that appeared in both the posting and the entry. A term with no match
//! is reported as missing rather than being quietly added to the document.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::resume_doc::ResumeDoc;

pub const MAX_JD_CHARS: usize = 20_000;
pub const MAX_KEYWORDS: usize = 40;
const MAX_SUGGESTIONS: usize = 25;

/// Words that appear in most postings and say nothing about the role. They are
/// removed before coverage is calculated, so a posting cannot look matched
/// merely because it says "the team".
const STOPWORDS: &[&str] = &[
    "a",
    "about",
    "above",
    "after",
    "all",
    "also",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "between",
    "both",
    "but",
    "by",
    "can",
    "could",
    "did",
    "do",
    "does",
    "doing",
    "during",
    "each",
    "for",
    "from",
    "further",
    "had",
    "has",
    "have",
    "having",
    "he",
    "her",
    "here",
    "hers",
    "him",
    "his",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "just",
    "me",
    "more",
    "most",
    "my",
    "no",
    "nor",
    "not",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "our",
    "ours",
    "out",
    "over",
    "own",
    "same",
    "she",
    "should",
    "so",
    "some",
    "such",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "through",
    "to",
    "too",
    "under",
    "until",
    "up",
    "very",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "will",
    "with",
    "would",
    "you",
    "your",
    "yours",
    "role",
    "team",
    "work",
    "working",
    "job",
    "will",
    "years",
    "year",
    "strong",
    "good",
    "great",
    "ability",
    "able",
    "including",
    "etc",
    "plus",
    "must",
    "may",
    "well",
    "using",
    "use",
    "used",
    "help",
    "across",
    "within",
    "company",
    "candidate",
    "candidates",
    "applicants",
    "apply",
    "position",
    "looking",
    "experience",
    "skills",
    "knowledge",
    "preferred",
    "required",
    "requirements",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailorSuggestion {
    pub section: String,
    pub title: String,
    pub score: usize,
    pub matched: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TailorResult {
    pub keywords: Vec<String>,
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    /// `matched / keywords` as a whole percentage. `None` when the posting had
    /// no usable keyword at all, rather than a fabricated zero.
    pub coverage_percent: Option<i64>,
    pub suggestions: Vec<TailorSuggestion>,
}

fn tokens(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut current = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() || matches!(ch, '+' | '#' | '.') {
            current.push(ch);
        } else if !current.is_empty() {
            let token = current.trim_end_matches('.').to_string();
            if token.len() >= 2 && !STOPWORDS.contains(&token.as_str()) {
                out.insert(token);
            }
            current.clear();
        }
    }
    if !current.is_empty() {
        let token = current.trim_end_matches('.').to_string();
        if token.len() >= 2 && !STOPWORDS.contains(&token.as_str()) {
            out.insert(token);
        }
    }
    out
}

/// Rank entries against `job_description`. Entry text is never modified.
pub fn tailor(resume: &ResumeDoc, job_description: &str) -> Result<TailorResult> {
    let description = job_description.trim();
    if description.is_empty() {
        return Err(Error::validation(
            "resume",
            "jobDescription",
            "paste a job description first",
        ));
    }
    if description.chars().count() > MAX_JD_CHARS {
        return Err(Error::validation(
            "resume",
            "jobDescription",
            format!("a job description is limited to {MAX_JD_CHARS} characters"),
        ));
    }
    let keywords: Vec<String> = tokens(description).into_iter().take(MAX_KEYWORDS).collect();
    if keywords.is_empty() {
        return Err(Error::validation(
            "resume",
            "jobDescription",
            "the posting contains no usable keyword after common words are removed",
        ));
    }

    let mut matched_terms: Vec<String> = Vec::new();
    let mut suggestions: Vec<TailorSuggestion> = Vec::new();
    for section in &resume.sections {
        for entry in &section.entries {
            let haystack = tokens(&format!(
                "{} {} {} {}",
                section.title, entry.title, entry.subtitle, entry.detail
            ));
            let matched: Vec<String> = keywords
                .iter()
                .filter(|keyword| haystack.contains(*keyword))
                .cloned()
                .collect();
            if matched.is_empty() {
                continue;
            }
            for term in &matched {
                if !matched_terms.contains(term) {
                    matched_terms.push(term.clone());
                }
            }
            suggestions.push(TailorSuggestion {
                section: section.title.clone(),
                title: entry.title.clone(),
                score: matched.len(),
                matched,
            });
        }
    }
    suggestions.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.section.cmp(&b.section))
            .then_with(|| a.title.cmp(&b.title))
    });
    suggestions.truncate(MAX_SUGGESTIONS);
    matched_terms.sort();
    let missing: Vec<String> = keywords
        .iter()
        .filter(|keyword| !matched_terms.contains(*keyword))
        .cloned()
        .collect();
    let matched_count = matched_terms.len() as i64;
    let coverage_percent = Some((matched_count * 100) / keywords.len() as i64);
    Ok(TailorResult {
        keywords,
        matched: matched_terms,
        missing,
        coverage_percent,
        suggestions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resume_doc::{ResumeContact, ResumeEntry, ResumeSection};

    fn resume() -> ResumeDoc {
        ResumeDoc {
            schema_version: 1,
            generated_at: "2026-10-22".into(),
            contact: ResumeContact {
                name: "Ari".into(),
                email: String::new(),
                phone: None,
                links: Vec::new(),
                photo_upload_id: None,
            },
            about: String::new(),
            sections: vec![
                ResumeSection {
                    title: "Projects".into(),
                    entries: vec![
                        ResumeEntry {
                            title: "Search API".into(),
                            subtitle: String::new(),
                            detail: "Rust service with PostgreSQL and caching".into(),
                            dates: None,
                            marks: String::new(),
                        },
                        ResumeEntry {
                            title: "Course notes app".into(),
                            subtitle: String::new(),
                            detail: "React and TypeScript".into(),
                            dates: None,
                            marks: String::new(),
                        },
                    ],
                },
                ResumeSection {
                    title: "Skills".into(),
                    entries: vec![ResumeEntry {
                        title: "Rust, SQL".into(),
                        subtitle: String::new(),
                        detail: String::new(),
                        dates: None,
                        marks: String::new(),
                    }],
                },
            ],
        }
    }

    #[test]
    fn matching_is_exact_and_ranked_by_the_posting() {
        let jd = "Backend intern. Build Rust services with PostgreSQL. React is a plus.";
        let out = tailor(&resume(), jd).unwrap();
        assert_eq!(out.keywords.len(), 7);
        assert!(out.matched.contains(&"rust".to_string()));
        assert!(out.matched.contains(&"postgresql".to_string()));
        assert!(out.missing.contains(&"intern".to_string()));
        assert_eq!(out.coverage_percent, Some(42));
        assert_eq!(out.suggestions[0].title, "Search API");
        assert_eq!(out.suggestions[0].score, 2);
    }

    #[test]
    fn text_is_never_rewritten() {
        let out = tailor(&resume(), "Rust and SQL").unwrap();
        assert_eq!(out.suggestions.len(), 2);
        assert!(out
            .suggestions
            .iter()
            .any(|entry| entry.title == "Rust, SQL"));
        assert!(out
            .suggestions
            .iter()
            .all(|entry| entry.title != "Rewritten"));
    }

    #[test]
    fn an_empty_or_stopword_only_posting_is_refused() {
        assert_eq!(
            tailor(&resume(), "   ").unwrap_err().to_string(),
            "validation failed for resume.jobDescription: paste a job description first"
        );
        assert!(tailor(&resume(), "the team and the work").is_err());
    }

    #[test]
    fn a_long_posting_is_refused() {
        assert!(tailor(&resume(), &"rust ".repeat(MAX_JD_CHARS)).is_err());
    }
}

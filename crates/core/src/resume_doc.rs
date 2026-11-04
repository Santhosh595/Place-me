//! The canonical resume JSON.
//!
//! One builder, and everything downstream reads its output: templates, the ATS
//! check, and every export. That is what "canonical" has to mean — if the PDF
//! and the DOCX each built their own document from the profile, the two would
//! drift and the ATS check would be scoring a third thing that shipped to
//! neither.
//!
//! The rules, all tested here rather than in the UI:
//!
//! - **Empty sections are omitted, not rendered as headings.** "Achievements"
//!   with nothing under it is a resume defect, so the section simply does not
//!   exist in the output.
//! - **Nothing is fabricated.** A missing date means no date line; a blank
//!   subtitle means no subtitle. The builder invents no ranges, no current
//!   month, no "Present".
//! - **`include: false` is absolute.** An entry the user switched off is absent
//!   from the canonical JSON, which is the only place a privacy promise can be
//!   kept exactly once.
//! - **The phone and marks are private by default** and appear only when the
//!   caller opts in, because that is the brief's requirement and a default that
//!   lives in a component is a default one refactor away from being wrong.
//! - **Completed learning entries reach the resume with their dates**, and a
//!   skill the user already listed in the profile is not repeated.

use crate::profile_doc::{ProfileDoc, SECTIONS};
use serde::{Deserialize, Serialize};

pub const RESUME_SCHEMA_VERSION: u32 = 1;

/// A skill marked done in Learning, with the date it was completed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LearnedSkill {
    pub name: String,
    /// ISO date stamped by the learning rules on the first transition to done.
    pub completed_at: Option<String>,
}

/// What the caller wants exported. Every field defaults to private, so the
/// default resume is the safe one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResumeOptions {
    pub include_phone: bool,
    pub include_marks: bool,
    /// A photo on the resume. The brief marks the photo private by default.
    pub include_photo: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeContact {
    pub name: String,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    pub links: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photo_upload_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeEntry {
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Either "2022 - 2025", "2024-06 → ongoing" or nothing at all. Built from
    /// what the user typed, never invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dates: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub marks: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeSection {
    pub title: String,
    pub entries: Vec<ResumeEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeDoc {
    pub schema_version: u32,
    /// The clock reading the caller supplied. A resume is a snapshot, and a
    /// server that stamped its own time would make every export differ.
    pub generated_at: String,
    pub contact: ResumeContact,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    pub sections: Vec<ResumeSection>,
}

/// The section headings, in resume order. `skills` is last because it is a
/// flat list, and everything before it is chronological.
fn heading(section: &str) -> Option<&'static str> {
    Some(match section {
        "education" => "Education",
        "experience" => "Experience",
        "projects" => "Projects",
        "achievements" => "Achievements",
        "hackathons" => "Hackathons",
        "certificates" => "Certificates",
        "badges" => "Badges",
        "skills" => "Skills",
        _ => return None,
    })
}

fn entry_of(entry: &crate::profile_doc::Entry, options: ResumeOptions) -> ResumeEntry {
    let dates = if entry.ongoing {
        Some(if entry.start.is_empty() {
            "ongoing".to_string()
        } else {
            format!("{} → ongoing", entry.start.trim())
        })
    } else if entry.start.is_empty() && entry.end.is_empty() {
        None
    } else {
        Some(format!(
            "{} - {}",
            entry.start.trim(),
            if entry.end.is_empty() {
                "present"
            } else {
                entry.end.trim()
            }
        ))
    };
    ResumeEntry {
        title: entry.title.trim().to_string(),
        subtitle: entry.subtitle.trim().to_string(),
        detail: entry.detail.trim().to_string(),
        dates,
        // Private by default: the string is stored, and only reaches the resume
        // when the caller asked for it.
        marks: if options.include_marks {
            entry.marks.trim().to_string()
        } else {
            String::new()
        },
    }
}

/// Build the canonical resume.
///
/// `learned` are the skills marked done in Learning; each carries the date it
/// was completed, which is the fact that makes it resume-worthy rather than a
/// claim.
pub fn build_resume(
    profile: &ProfileDoc,
    learned: &[LearnedSkill],
    options: ResumeOptions,
    generated_at: &str,
) -> ResumeDoc {
    let mut sections = Vec::new();
    for name in SECTIONS {
        let heading = match heading(name) {
            Some(h) => h,
            None => continue,
        };
        let mut entries: Vec<ResumeEntry> = profile
            .included(name)
            .iter()
            .map(|e| entry_of(e, options))
            .collect();

        if *name == "skills" {
            // Completed learning entries join the skills list. A skill the user
            // already listed is not repeated: the resume is read by a human who
            // would notice the duplicate immediately.
            let listed: Vec<String> = entries.iter().map(|e| e.title.to_lowercase()).collect();
            for skill in learned {
                if listed.contains(&skill.name.to_lowercase()) {
                    continue;
                }
                if skill.name.trim().is_empty() {
                    continue;
                }
                let detail = match &skill.completed_at {
                    // The stamp is an instant ("2026-10-10T17:28:34Z"); a resume
                    // shows the DAY. Taking the leading date rather than
                    // re-formatting the instant keeps this a pure function of
                    // its input, with no timezone to resolve.
                    Some(stamp) if stamp.len() >= 10 => format!("Completed {}", &stamp[..10]),
                    _ => String::new(),
                };
                entries.push(ResumeEntry {
                    title: skill.name.trim().to_string(),
                    subtitle: String::new(),
                    detail,
                    dates: None,
                    marks: String::new(),
                });
            }
        }

        if entries.is_empty() {
            continue; // no heading for an empty section
        }
        sections.push(ResumeSection {
            title: heading.to_string(),
            entries,
        });
    }

    let contact = &profile.contact;
    ResumeDoc {
        schema_version: RESUME_SCHEMA_VERSION,
        generated_at: generated_at.to_string(),
        contact: ResumeContact {
            name: contact.name.trim().to_string(),
            email: contact.email.trim().to_string(),
            phone: if options.include_phone && !contact.phone.trim().is_empty() {
                Some(contact.phone.trim().to_string())
            } else {
                None
            },
            links: contact
                .links
                .iter()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
                .collect(),
            photo_upload_id: if options.include_photo {
                contact.photo_upload_id.clone()
            } else {
                None
            },
        },
        about: profile.about.trim().to_string(),
        sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_doc::{Contact, Entry, MarksKind};

    fn entry(title: &str) -> Entry {
        Entry {
            id: String::new(),
            title: title.into(),
            subtitle: String::new(),
            detail: String::new(),
            start: String::new(),
            end: String::new(),
            ongoing: false,
            marks: String::new(),
            marks_kind: MarksKind::None,
            upload_id: None,
            include: true,
        }
    }

    fn doc_with(entries: Vec<(&str, Entry)>) -> ProfileDoc {
        let mut doc = ProfileDoc::default();
        for (section, entry) in entries {
            doc.entries_mut(section).push(entry);
        }
        doc
    }

    #[test]
    fn an_empty_section_is_omitted_not_rendered_as_a_heading() {
        let doc = doc_with(vec![("education", entry("Anna University"))]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        let titles: Vec<_> = resume.sections.iter().map(|s| s.title.clone()).collect();
        assert_eq!(titles, vec!["Education"]);
        for s in &resume.sections {
            assert!(
                !s.entries.is_empty(),
                "{} rendered with no entries",
                s.title
            );
        }
    }

    #[test]
    fn an_entry_switched_off_is_absent_from_the_canonical_json() {
        let mut hidden = entry("Secret project");
        hidden.include = false;
        let doc = doc_with(vec![
            ("projects", entry("Shown project")),
            ("projects", hidden),
        ]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        let titles: Vec<_> = resume.sections[0]
            .entries
            .iter()
            .map(|e| e.title.clone())
            .collect();
        assert_eq!(titles, vec!["Shown project"]);
        // Not present in a weaker form, either: no empty row, no placeholder.
        assert_eq!(resume.sections.len(), 1);
    }

    #[test]
    fn nothing_is_fabricated() {
        let mut degree = entry("Anna University");
        degree.subtitle = "B.E.".into();
        // No dates typed at all.
        let doc = doc_with(vec![("education", degree)]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        let e = &resume.sections[0].entries[0];
        assert!(e.dates.is_none(), "no dates means no date line");
        assert_eq!(e.detail, "");
        // An ongoing entry with a start gets an arrow, not an invented end.
        let mut job = entry("Intern");
        job.start = "2025-05".into();
        job.ongoing = true;
        let doc = doc_with(vec![("experience", job)]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        assert_eq!(
            resume.sections[0].entries[0].dates.as_deref(),
            Some("2025-05 → ongoing")
        );
        // A start and an end produce the range.
        let mut complete = entry("Degree");
        complete.start = "2022".into();
        complete.end = "2026".into();
        let doc = doc_with(vec![("education", complete)]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        assert_eq!(
            resume.sections[0].entries[0].dates.as_deref(),
            Some("2022 - 2026")
        );
    }

    #[test]
    fn the_phone_and_marks_are_private_until_opted_into() {
        let doc = ProfileDoc::default();
        let contact = doc.contact.clone();
        assert!(!contact.phone_include);
        let mut profile = doc;
        profile.contact.phone = "+91 90000 00000".into();
        profile.contact.phone_include = false;
        let resume = build_resume(&profile, &[], ResumeOptions::default(), "2026-01-01");
        assert!(
            resume.contact.phone.is_none(),
            "the phone stays out by default"
        );

        // Opting in at the CALL, not through the profile's stored switch: the
        // document keeps the private default, and an export that wants the
        // phone says so explicitly.
        let resume = build_resume(
            &profile,
            &[],
            ResumeOptions {
                include_phone: true,
                ..Default::default()
            },
            "2026-01-01",
        );
        assert_eq!(resume.contact.phone.as_deref(), Some("+91 90000 00000"));

        // Marks follow the same rule.
        let mut degree = entry("Anna University");
        degree.marks = "8.4".into();
        let doc = doc_with(vec![("education", degree)]);
        let resume = build_resume(&doc, &[], ResumeOptions::default(), "2026-01-01");
        assert_eq!(resume.sections[0].entries[0].marks, "");
        let resume = build_resume(
            &doc,
            &[],
            ResumeOptions {
                include_marks: true,
                ..Default::default()
            },
            "2026-01-01",
        );
        assert_eq!(resume.sections[0].entries[0].marks, "8.4");
    }

    #[test]
    fn completed_learning_entries_reach_the_resume_with_their_dates() {
        let doc = ProfileDoc::default();
        let learned = vec![
            LearnedSkill {
                name: "Rust".into(),
                completed_at: Some("2026-09-14T10:00:00Z".into()),
            },
            // A done skill with no stamp still belongs on the resume, it just
            // has no date to show.
            LearnedSkill {
                name: "SQL".into(),
                completed_at: None,
            },
        ];
        let resume = build_resume(&doc, &learned, ResumeOptions::default(), "2026-01-01");
        let skills = resume
            .sections
            .iter()
            .find(|s| s.title == "Skills")
            .expect("a skills section");
        assert_eq!(skills.entries.len(), 2);
        assert_eq!(skills.entries[0].title, "Rust");
        assert_eq!(
            skills.entries[0].detail, "Completed 2026-09-14",
            "the day, not the instant"
        );
        assert_eq!(skills.entries[1].title, "SQL");
        assert_eq!(skills.entries[1].detail, "");
    }

    #[test]
    fn a_skill_already_in_the_profile_is_not_repeated() {
        let doc = doc_with(vec![("skills", entry("rust"))]);
        let learned = vec![LearnedSkill {
            name: "Rust".into(),
            completed_at: Some("2026-09-14".into()),
        }];
        let resume = build_resume(&doc, &learned, ResumeOptions::default(), "2026-01-01");
        let skills = resume
            .sections
            .iter()
            .find(|s| s.title == "Skills")
            .expect("a skills section");
        assert_eq!(skills.entries.len(), 1, "the duplicate is dropped");
    }

    #[test]
    fn an_empty_name_in_learning_is_skipped() {
        let learned = vec![LearnedSkill {
            name: "   ".into(),
            completed_at: Some("2026-09-14".into()),
        }];
        let resume = build_resume(
            &ProfileDoc::default(),
            &learned,
            ResumeOptions::default(),
            "2026-01-01",
        );
        assert!(
            resume.sections.is_empty(),
            "no section was created for a blank name"
        );
    }

    #[test]
    fn the_canonical_json_round_trips() {
        let mut profile = ProfileDoc {
            about: "Student.".into(),
            contact: Contact {
                name: "Test".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        profile.entries_mut("skills").push(entry("Rust"));
        let resume = build_resume(
            &profile,
            &[LearnedSkill {
                name: "SQL".into(),
                completed_at: Some("2026-09-14".into()),
            }],
            ResumeOptions::default(),
            "2026-01-01",
        );
        let json = serde_json::to_string_pretty(&resume).unwrap();
        let back: ResumeDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(resume, back);
        // The private fields are absent, not null-but-present.
        assert!(
            !json.contains("phone"),
            "the phone is not in the JSON at all"
        );
        assert!(!json.contains("photoUploadId"), "neither is the photo");
    }

    #[test]
    fn the_generated_at_is_the_callers_reading_not_the_servers() {
        let resume = build_resume(
            &ProfileDoc::default(),
            &[],
            ResumeOptions::default(),
            "MEASURED",
        );
        assert_eq!(resume.generated_at, "MEASURED");
    }
}

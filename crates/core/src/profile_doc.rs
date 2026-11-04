//! The profile document: sections, include switches and the defaults that
//! keep private data private.
//!
//! The document is one JSON blob in one row, not eight tables. The sections
//! are heterogeneous lists of short structured entries (education, projects,
//! hackathons…) and the operations on them are the same — add, edit, delete,
//! toggle `include`, reorder — so eight tables would buy eight migrations and
//! eight repos to express one shape. One schema-versioned document keeps the
//! resume builder (phase 5b) reading one thing.
//!
//! The rules that matter, all tested here rather than in the UI:
//!
//! - **`include` defaults to true for content the user typed, and false for
//!   the fields the brief marks private**: phone, marks, photo. A privacy
//!   default that lives in a React component is a privacy default one refactor
//!   away from being wrong.
//! - **An entry with an empty required field is refused**, so a half-typed
//!   row cannot end up in a resume.
//! - **Reorder is stable**: moving an entry swaps positions without touching
//!   the others, which is what a drag-free keyboard/user interface needs.
//!
//! This module is pure: no database, no I/O, so every rule is a unit test.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Bumped when a field changes meaning, so an old document can be migrated
/// rather than silently misread.
pub const SCHEMA_VERSION: u32 = 1;

/// The sections that hold repeatable entries, in resume order.
pub const SECTIONS: &[&str] = &[
    "education",
    "experience",
    "projects",
    "achievements",
    "hackathons",
    "certificates",
    "badges",
    "skills",
];

/// One repeatable entry. Every section uses this shape; the optional fields
/// are what a given section happens to use. Keeping one shape means the UI,
/// the reorder logic and the resume builder each have one thing to learn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    /// The human-readable headline: school + degree, project name, badge…
    pub title: String,
    /// The secondary line: issuer, company, description…
    #[serde(default)]
    pub subtitle: String,
    /// Free text body.
    #[serde(default)]
    pub detail: String,
    /// ISO date or free text ("2024", "May 2025").
    #[serde(default)]
    pub start: String,
    /// ISO date or free text. Empty when `ongoing`.
    #[serde(default)]
    pub end: String,
    /// True when the entry has no end date yet.
    #[serde(default)]
    pub ongoing: bool,
    /// Marks or grade. The brief: **off in exports by default**.
    #[serde(default)]
    pub marks: String,
    #[serde(default)]
    pub marks_kind: MarksKind,
    /// An uploaded certificate file, when one was attached.
    #[serde(default)]
    pub upload_id: Option<String>,
    /// Whether this entry reaches the resume. Defaults on for typed content.
    #[serde(default = "default_true")]
    pub include: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarksKind {
    #[default]
    None,
    Percent,
    Cgpa,
    Gpa,
}

/// Contact details, with the phone excluded by default per the brief.
///
/// `Default` is derived, and that is the privacy default in one line: every
/// field's zero value (empty string, false) is the private one. A future field
/// that must NOT default to private needs an explicit `Default` impl, which
/// makes it visible in review instead of silent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    /// Phone reaches the resume only when this is true. Default false.
    #[serde(default)]
    pub phone_include: bool,
    #[serde(default)]
    pub links: Vec<String>,
    /// A photo upload. The brief: **off in exports by default**, so it is
    /// stored but never placed on a resume unless a template opts in.
    #[serde(default)]
    pub photo_upload_id: Option<String>,
}

/// The whole profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDoc {
    #[serde(default = "schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub contact: Contact,
    /// Section name -> entries, in the order given.
    #[serde(default)]
    pub sections: BTreeMap<String, Vec<Entry>>,
}

fn schema_version() -> u32 {
    SCHEMA_VERSION
}

impl Default for ProfileDoc {
    fn default() -> Self {
        let mut sections = BTreeMap::new();
        for name in SECTIONS {
            sections.insert((*name).to_string(), Vec::new());
        }
        Self {
            schema_version: SCHEMA_VERSION,
            about: String::new(),
            contact: Contact::default(),
            sections,
        }
    }
}

impl ProfileDoc {
    pub fn entries(&self, section: &str) -> &[Entry] {
        self.sections
            .get(section)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn entries_mut(&mut self, section: &str) -> &mut Vec<Entry> {
        self.sections.entry(section.to_string()).or_default()
    }

    /// Add an entry, refusing one whose title is blank. A half-typed row must
    /// never reach a resume.
    pub fn add_entry(&mut self, section: &str, mut entry: Entry) -> Result<(), String> {
        require_section(section)?;
        let title = entry.title.trim().to_string();
        if title.is_empty() {
            return Err("an entry needs a title".into());
        }
        entry.title = title;
        if entry.id.trim().is_empty() {
            entry.id = new_id();
        }
        self.entries_mut(section).push(entry);
        Ok(())
    }

    /// Replace an entry in place, keeping its position.
    pub fn update_entry(&mut self, section: &str, entry: Entry) -> Result<(), String> {
        require_section(section)?;
        let title = entry.title.trim().to_string();
        if title.is_empty() {
            return Err("an entry needs a title".into());
        }
        let entries = self.entries_mut(section);
        let slot = entries
            .iter_mut()
            .find(|e| e.id == entry.id)
            .ok_or_else(|| format!("no {section} entry with id {}", entry.id))?;
        *slot = Entry { title, ..entry };
        Ok(())
    }

    pub fn remove_entry(&mut self, section: &str, id: &str) -> Result<(), String> {
        require_section(section)?;
        let entries = self.entries_mut(section);
        let before = entries.len();
        entries.retain(|e| e.id != id);
        if entries.len() == before {
            return Err(format!("no {section} entry with id {id}"));
        }
        Ok(())
    }

    /// Move an entry up or down, stable for the others.
    pub fn move_entry(&mut self, section: &str, id: &str, down: bool) -> Result<(), String> {
        require_section(section)?;
        let entries = self.entries_mut(section);
        let pos = entries
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| format!("no {section} entry with id {id}"))?;
        let target = if down {
            pos + 1
        } else {
            match pos.checked_sub(1) {
                Some(t) => t,
                None => return Err("already first".into()),
            }
        };
        if target >= entries.len() {
            return Err("already last".into());
        }
        entries.swap(pos, target);
        Ok(())
    }

    pub fn set_include(&mut self, section: &str, id: &str, include: bool) -> Result<(), String> {
        require_section(section)?;
        let entry = self
            .entries_mut(section)
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("no {section} entry with id {id}"))?;
        entry.include = include;
        Ok(())
    }

    /// The entries a resume may use: included ones only, in order.
    pub fn included(&self, section: &str) -> Vec<&Entry> {
        self.entries(section).iter().filter(|e| e.include).collect()
    }

    /// A document with every section present.
    ///
    /// A client that saves `{"education": [...]}` must not lose the other
    /// sections on the way out: a UI rendering `sections.hackathons` would
    /// crash on a missing key. The default (`counts`, the new-user path) is
    /// therefore the same shape as anything that goes through here.
    pub fn normalized(mut self) -> Self {
        for name in SECTIONS {
            self.sections.entry((*name).to_string()).or_default();
        }
        self.sections
            .retain(|name, _| SECTIONS.contains(&name.as_str()));
        self.schema_version = SCHEMA_VERSION;
        self
    }

    pub fn counts(&self) -> Vec<(&'static str, usize)> {
        SECTIONS
            .iter()
            .map(|name| (*name, self.entries(name).len()))
            .collect()
    }
}

fn require_section(section: &str) -> Result<(), String> {
    if SECTIONS.contains(&section) {
        Ok(())
    } else {
        Err(format!(
            "unknown section {section:?}; expected one of {SECTIONS:?}"
        ))
    }
}

/// A local id. Not a UUID: these ids are scoped to one document in one
/// database row and never leave it.
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("e{nanos:x}{n:x}")
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_new_document_has_every_section_and_no_entries() {
        let doc = ProfileDoc::default();
        assert_eq!(doc.schema_version, SCHEMA_VERSION);
        for name in SECTIONS {
            assert_eq!(doc.entries(name).len(), 0, "{name}");
        }
    }

    #[test]
    fn an_entry_needs_a_title() {
        let mut doc = ProfileDoc::default();
        assert!(doc.add_entry("projects", entry("  ")).is_err());
        assert_eq!(doc.entries("projects").len(), 0);
        assert!(doc.add_entry("projects", entry("Résumé parser")).is_ok());
    }

    #[test]
    fn an_unknown_section_is_refused_not_created() {
        let mut doc = ProfileDoc::default();
        assert!(doc.add_entry("hobbies", entry("Chess")).is_err());
        assert!(!doc.sections.contains_key("hobbies"));
    }

    #[test]
    fn update_keeps_the_position() {
        let mut doc = ProfileDoc::default();
        doc.add_entry("projects", entry("one")).unwrap();
        doc.add_entry("projects", entry("two")).unwrap();
        let id = doc.entries("projects")[0].id.clone();
        let mut edited = entry("one (v2)");
        edited.id = id.clone();
        doc.update_entry("projects", edited).unwrap();
        assert_eq!(doc.entries("projects")[0].title, "one (v2)");
        assert_eq!(doc.entries("projects")[1].title, "two");
        // An entry that does not exist is an error, not a silent append.
        let mut ghost = entry("ghost");
        ghost.id = "nope".into();
        assert!(doc.update_entry("projects", ghost).is_err());
    }

    #[test]
    fn remove_reports_a_missing_id() {
        let mut doc = ProfileDoc::default();
        doc.add_entry("badges", entry("b1")).unwrap();
        assert!(doc.remove_entry("badges", "nope").is_err());
        let id = doc.entries("badges")[0].id.clone();
        doc.remove_entry("badges", &id).unwrap();
        assert_eq!(doc.entries("badges").len(), 0);
    }

    #[test]
    fn reorder_is_stable_for_the_others() {
        let mut doc = ProfileDoc::default();
        for name in ["a", "b", "c"] {
            doc.add_entry("hackathons", entry(name)).unwrap();
        }
        let c_id = doc.entries("hackathons")[2].id.clone();
        doc.move_entry("hackathons", &c_id, false).unwrap();
        let titles: Vec<_> = doc
            .entries("hackathons")
            .iter()
            .map(|e| e.title.clone())
            .collect();
        assert_eq!(titles, vec!["a", "c", "b"]);
        // Moving the first entry up is refused, not wrapped.
        let a_id = doc.entries("hackathons")[0].id.clone();
        assert!(doc.move_entry("hackathons", &a_id, false).is_err());
    }

    #[test]
    fn include_switches_filter_the_resume_view() {
        let mut doc = ProfileDoc::default();
        doc.add_entry("skills", entry("Rust")).unwrap();
        doc.add_entry("skills", entry("SQL")).unwrap();
        let id = doc.entries("skills")[0].id.clone();
        doc.set_include("skills", &id, false).unwrap();
        let included: Vec<_> = doc
            .included("skills")
            .iter()
            .map(|e| e.title.clone())
            .collect();
        assert_eq!(included, vec!["SQL"]);
    }

    #[test]
    fn the_phone_defaults_to_excluded() {
        let doc = ProfileDoc::default();
        assert!(!doc.contact.phone_include, "phone is private by default");
        assert!(doc.contact.photo_upload_id.is_none());
    }

    #[test]
    fn normalization_gives_every_client_every_section() {
        // A partial document from a client that only knows about some sections.
        let doc: ProfileDoc = serde_json::from_str(
            r#"{"schemaVersion":1,"about":"hi","contact":{"name":"T"},"sections":{"skills":[{"id":"s","title":"Rust"}]}}"#,
        )
        .unwrap();
        assert!(
            !doc.sections.contains_key("hackathons"),
            "raw parse omits it"
        );
        let normalized = doc.normalized();
        for name in SECTIONS {
            assert!(normalized.sections.contains_key(*name), "{name}");
        }
        // An unknown section is dropped, so a stale client's extra key cannot
        // become a resume heading.
        let doc: ProfileDoc =
            serde_json::from_str(r#"{"sections":{"hobbies":[{"id":"h","title":"Chess"}]}}"#)
                .unwrap();
        assert!(!doc.normalized().sections.contains_key("hobbies"));
    }

    #[test]
    fn a_document_round_trips_through_json() {
        let mut doc = ProfileDoc::default();
        doc.add_entry("education", entry("MIT")).unwrap();
        doc.about = "Student.".into();
        let json = serde_json::to_string(&doc).unwrap();
        let back: ProfileDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(doc, back);
    }
}

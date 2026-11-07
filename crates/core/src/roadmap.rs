//! The roadmap: milestones the reader owns, and the templates they can copy.
//!
//! Two rules run through this module.
//!
//! # 1. Nothing is auto-assigned.
//!
//! The starter templates are data the reader copies, never rows the app
//! creates for them. A student opening the app for the first time and finding
//! a Cybersecurity plan they never asked for would be handed a curriculum by a
//! tool that does not know their goals. So `TEMPLATES` is inert: it is a list
//! of values, and only an explicit `POST /roadmap/templates/{id}/copy` turns
//! one into rows. There is no code path that seeds a roadmap.
//!
//! # 2. Every milestone says what "done" means.
//!
//! `definition_of_done` is required by the schema as well as here, so a
//! milestone nobody can finish-check cannot exist. This is the field that makes
//! the roadmap a plan rather than a wish list, and it is the reason the
//! template copy fills it in rather than leaving a placeholder.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::ids::{MilestoneId, SkillId};

/// The four tags the brief names. A closed set, so the page can group and
/// colour by it without a lookup table drifting out of date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MilestoneTag {
    Foundation,
    Practice,
    Portfolio,
    JobSearch,
}

impl MilestoneTag {
    pub const ALL: [MilestoneTag; 4] = [
        MilestoneTag::Foundation,
        MilestoneTag::Practice,
        MilestoneTag::Portfolio,
        MilestoneTag::JobSearch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MilestoneTag::Foundation => "foundation",
            MilestoneTag::Practice => "practice",
            MilestoneTag::Portfolio => "portfolio",
            MilestoneTag::JobSearch => "job-search",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '_'], "-")
            .as_str()
        {
            "foundation" => Some(MilestoneTag::Foundation),
            "practice" => Some(MilestoneTag::Practice),
            "portfolio" => Some(MilestoneTag::Portfolio),
            "job-search" | "jobsearch" => Some(MilestoneTag::JobSearch),
            _ => None,
        }
    }

    /// The label the page shows. Sentence case, not the wire value.
    pub fn label(self) -> &'static str {
        match self {
            MilestoneTag::Foundation => "Foundation",
            MilestoneTag::Practice => "Practice",
            MilestoneTag::Portfolio => "Portfolio",
            MilestoneTag::JobSearch => "Job search",
        }
    }
}

/// Where a milestone stands.
///
/// `done` is the only terminal state, and it needs a date: "when did you finish
/// this" is the fact the Progress page reads. Without one, a done milestone
/// has no place in a timeline and the reader cannot tell a month-old win from
/// a fresh one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MilestoneStatus {
    Todo,
    InProgress,
    Done,
}

impl MilestoneStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MilestoneStatus::Todo => "todo",
            MilestoneStatus::InProgress => "in-progress",
            MilestoneStatus::Done => "done",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "todo" => Some(MilestoneStatus::Todo),
            "in-progress" | "inprogress" => Some(MilestoneStatus::InProgress),
            "done" => Some(MilestoneStatus::Done),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MilestoneStatus::Todo => "Todo",
            MilestoneStatus::InProgress => "In progress",
            MilestoneStatus::Done => "Done",
        }
    }
}

/// One milestone, as stored.
///
/// `camelCase` on the wire because every other response in this API is
/// camelCase, and a struct that serialises one field as `definition_of_done`
/// beside another's `weekLabel` is a client that has to know which is which.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub id: MilestoneId,
    /// Display order. Renumbered on delete so it stays dense.
    pub position: i64,
    pub title: String,
    pub description: String,
    pub tag: MilestoneTag,
    pub week_start: Option<i64>,
    pub week_end: Option<i64>,
    pub status: MilestoneStatus,
    pub definition_of_done: String,
    pub evidence_url: Option<String>,
    /// The Learning skill this milestone tracks, when one is linked. Marking
    /// that skill done is what moves the milestone.
    pub skill_id: Option<SkillId>,
    pub completed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// The week label the page shows, or an honest "not scheduled".
///
/// A milestone with no week does not get "Week 1". It gets a dash and the
/// copy says it has not been scheduled, because the alternative is a number
/// nobody chose.
pub fn week_label(m: &Milestone) -> String {
    match (m.week_start, m.week_end) {
        (Some(a), Some(b)) if a == b => format!("Week {}", a),
        (Some(a), Some(b)) => format!("Weeks {}-{}", a, b),
        (Some(a), None) => format!("Week {}+", a),
        (None, Some(b)) => format!("Until week {}", b),
        (None, None) => "Not scheduled".to_string(),
    }
}

/// Whether the milestone's linked skill says it is finished.
///
/// This is the link the brief asks for: finishing a skill updates progress.
/// It takes the skill's status as an argument rather than reaching for a
/// repository, so the rule is testable without a database and so the caller
/// decides what "done" means for its own skill rows.
pub fn progress_from_skill(m: &Milestone, skill_done: Option<bool>) -> MilestoneStatus {
    match skill_done {
        Some(true) => MilestoneStatus::Done,
        Some(false) => MilestoneStatus::InProgress,
        None => m.status,
    }
}

/// How far through the roadmap the reader is, as a count of finished steps
/// over the total.
///
/// A fraction, not a percentage, because the page formats it from the two
/// numbers it was given -- there is no single "progress" number to disagree
/// with anything else.
pub fn completed_fraction(milestones: &[Milestone]) -> (i64, i64) {
    let done = milestones
        .iter()
        .filter(|m| m.status == MilestoneStatus::Done)
        .count() as i64;
    (done, milestones.len() as i64)
}

/// Where the reader actually is: the milestone being worked on, the next one,
/// and the three status counts.
///
/// "Current" prefers an explicitly started milestone over the first todo. A
/// roadmap with nothing in progress should still show the next thing to start,
/// not a blank panel with a progress bar above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoadmapStage {
    pub current: Option<usize>,
    pub next: Option<usize>,
    pub done: i64,
    pub in_progress: i64,
    pub todo: i64,
}

pub fn stage(milestones: &[Milestone]) -> RoadmapStage {
    let done = milestones
        .iter()
        .filter(|m| m.status == MilestoneStatus::Done)
        .count() as i64;
    let in_progress = milestones
        .iter()
        .filter(|m| m.status == MilestoneStatus::InProgress)
        .count() as i64;
    let todo = milestones
        .iter()
        .filter(|m| m.status == MilestoneStatus::Todo)
        .count() as i64;
    let current = milestones
        .iter()
        .position(|m| m.status == MilestoneStatus::InProgress)
        .or_else(|| {
            milestones
                .iter()
                .position(|m| m.status == MilestoneStatus::Todo)
        });
    let next = current.and_then(|index| {
        milestones
            .iter()
            .enumerate()
            .skip(index + 1)
            .find(|(_, m)| m.status != MilestoneStatus::Done)
            .map(|(next, _)| next)
    });
    RoadmapStage {
        current,
        next,
        done,
        in_progress,
        todo,
    }
}

/* ---------------------------------------------------------------- templates */

/// One milestone inside a starter template.
///
/// `Serialize` only, and never `Deserialize`: the client cannot send a
/// template back, and a borrowed `&'static [T]` cannot be deserialised anyway.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateMilestone {
    pub title: &'static str,
    pub description: &'static str,
    pub tag: MilestoneTag,
    pub week_start: Option<i64>,
    pub week_end: Option<i64>,
    pub definition_of_done: &'static str,
}

/// A starter template. Inert data -- see the module note.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapTemplate {
    pub id: &'static str,
    pub name: &'static str,
    /// One line on what this path is for, shown before the reader copies it.
    pub summary: &'static str,
    pub milestones: &'static [TemplateMilestone],
}

/// Builds one template milestone. A macro rather than a closure because the
/// templates are `static` data and a closure cannot be evaluated in that
/// position -- which is what the first version of this did, and it did not
/// compile.
macro_rules! m {
    ($title:literal, $description:literal, $tag:expr, $start:expr, $end:expr, $dod:literal $(,)?) => {
        TemplateMilestone {
            title: $title,
            description: $description,
            tag: $tag,
            week_start: $start,
            week_end: $end,
            definition_of_done: $dod,
        }
    };
}

/// The three starter templates the brief asks for.
///
/// Every `definition_of_done` is checkable by the reader alone. None of them
/// names a certificate, a course or a deadline, because a milestone you
/// finish by paying for is not a milestone.
pub static TEMPLATES: &[RoadmapTemplate] = &[
    RoadmapTemplate {
        id: "cybersecurity",
        name: "Cybersecurity",
        summary: "Foundations first, then things you can actually point at.",
        milestones: &[
            m!(
                "Networking basics",
                "How packets, subnets and DNS actually work, from the ground up.",
                MilestoneTag::Foundation,
                Some(1),
                Some(3),
                "Explain what happens between typing a URL and getting a page, without notes.",
            ),
            m!(
                "Linux and command line",
                "The shell, permissions, processes and logs.",
                MilestoneTag::Foundation,
                Some(3),
                Some(5),
                "Find and kill a process, read its logs, and explain what each line meant.",
            ),
            m!(
                "Set up a home lab",
                "Two virtual machines and a deliberately vulnerable target.",
                MilestoneTag::Practice,
                Some(5),
                Some(9),
                "Boot the lab from a clean start with written instructions someone else could follow.",
            ),
            m!(
                "Build a port scanner",
                "Your own, in a language you know, against a target you own.",
                MilestoneTag::Practice,
                Some(9),
                Some(13),
                "Scan a machine you own, list open ports, and write up what each one is.",
            ),
            m!(
                "Capture the flag",
                "A public CTF, entered on your own.",
                MilestoneTag::Portfolio,
                Some(13),
                None,
                "A write-up of one challenge you solved, published somewhere with a link.",
            ),
            m!(
                "Apply to security roles",
                "Tailored applications, tracked so follow-ups do not get lost.",
                MilestoneTag::JobSearch,
                Some(15),
                None,
                "Twenty applications sent, each with the role's own words in the first line.",
            )
        ],
    },
    RoadmapTemplate {
        id: "backend-developer",
        name: "Backend developer",
        summary: "One language deeply, then the parts that break in production.",
        milestones: &[
            m!(
                "One language, properly",
                "Types, error handling, modules and the standard library.",
                MilestoneTag::Foundation,
                Some(1),
                Some(5),
                "Build a CLI that reads a file, transforms it and writes it back, with tests.",
            ),
            m!(
                "Data modelling and SQL",
                "Tables, joins, indexes, and reading a query plan.",
                MilestoneTag::Foundation,
                Some(5),
                Some(8),
                "Model a real dataset, and explain what an index did to a slow query.",
            ),
            m!(
                "Build an HTTP API",
                "Routes, validation, persistence, and errors that say something useful.",
                MilestoneTag::Practice,
                Some(8),
                Some(12),
                "A deployed API with tests, documented, and reachable by someone else.",
            ),
            m!(
                "Ship something with a database",
                "Migrations, backups, and a way back when it goes wrong.",
                MilestoneTag::Practice,
                Some(12),
                Some(16),
                "A running service you have migrated and restored from a backup at least once.",
            ),
            m!(
                "Open-source contribution",
                "One merged change to a project you did not write.",
                MilestoneTag::Portfolio,
                Some(16),
                None,
                "A merged pull request, with the link.",
            ),
            m!(
                "Apply to backend roles",
                "Tracked, with the next step and its date recorded.",
                MilestoneTag::JobSearch,
                Some(18),
                None,
                "Twenty applications sent and each follow-up date in the tracker.",
            )
        ],
    },
    RoadmapTemplate {
        id: "ai-ml",
        name: "AI / ML",
        summary: "The maths you need, a model you trained, and an honest write-up.",
        milestones: &[
            m!(
                "Maths for machine learning",
                "Linear algebra and probability, at the depth you actually use.",
                MilestoneTag::Foundation,
                Some(1),
                Some(6),
                "Derive the gradient of a linear model and explain why the learning rate matters.",
            ),
            m!(
                "Python for data",
                "NumPy, pandas and plotting, without hiding behind a notebook.",
                MilestoneTag::Foundation,
                Some(6),
                Some(9),
                "Load a dataset, clean it, and plot one finding that answers a question.",
            ),
            m!(
                "Train a model yourself",
                "From scratch, no framework, on a dataset you choose.",
                MilestoneTag::Practice,
                Some(9),
                Some(14),
                "A model trained in code you wrote, with a measured accuracy and a stated baseline.",
            ),
            m!(
                "Build an ML service",
                "The model behind an endpoint someone else can call.",
                MilestoneTag::Practice,
                Some(14),
                Some(18),
                "A deployed endpoint that returns a prediction, with its inputs documented.",
            ),
            m!(
                "Write it up",
                "What you built, what it does, and where it fails.",
                MilestoneTag::Portfolio,
                Some(18),
                None,
                "A post or repository explaining the method and one limitation honestly.",
            ),
            m!(
                "Apply to ML roles",
                "Tracked, with the next step and its date recorded.",
                MilestoneTag::JobSearch,
                Some(20),
                None,
                "Twenty applications sent and each follow-up date in the tracker.",
            )
        ],
    },
];

/// Look a template up by id.
pub fn template(id: &str) -> Option<&'static RoadmapTemplate> {
    TEMPLATES
        .iter()
        .find(|t| t.id == id.trim().to_ascii_lowercase())
}

/// Validate a week range. `start > end` is a mistake a reader can make by
/// typing, so it is caught rather than rendered as "Weeks 8-3".
pub fn week_range_ok(start: Option<i64>, end: Option<i64>) -> bool {
    match (start, end) {
        (Some(a), Some(b)) => a >= 1 && b >= a,
        (Some(a), None) => a >= 1,
        (None, Some(b)) => b >= 1,
        (None, None) => true,
    }
}

/// A whole-week range for the page's date column, when both weeks are known.
pub fn week_span(start: Option<i64>, end: Option<i64>) -> Option<(NaiveDate, NaiveDate)> {
    let a = start?;
    let b = end.unwrap_or(a);
    if a < 1 {
        return None;
    }
    // Week 1 begins on the Monday of an arbitrary but fixed epoch. This is a
    // display convenience for the label, not a schedule the reader set, so it
    // is not configurable and nothing depends on it beyond the label.
    let epoch = NaiveDate::from_ymd_opt(2026, 1, 5)?;
    let start_date = epoch + chrono::Duration::weeks(a - 1);
    Some((start_date, start_date + chrono::Duration::weeks(b - a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(
        tag: MilestoneTag,
        status: MilestoneStatus,
        start: Option<i64>,
        end: Option<i64>,
    ) -> Milestone {
        Milestone {
            id: MilestoneId::new(),
            position: 0,
            title: "t".into(),
            description: "d".into(),
            tag,
            week_start: start,
            week_end: end,
            status,
            definition_of_done: "done".into(),
            evidence_url: None,
            skill_id: None,
            completed_at: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn every_template_milestone_says_what_done_means() {
        for t in TEMPLATES {
            assert!(!t.milestones.is_empty(), "{} has no milestones", t.id);
            for ms_ in t.milestones {
                assert!(
                    ms_.definition_of_done.trim().len() > 10,
                    "{} / {} has a definition of done too short to check",
                    t.id,
                    ms_.title
                );
            }
        }
    }

    #[test]
    fn the_three_named_templates_all_exist() {
        for id in ["cybersecurity", "backend-developer", "ai-ml"] {
            assert!(template(id).is_some(), "{} missing", id);
        }
    }

    #[test]
    fn template_ids_are_unique() {
        let mut ids: Vec<&str> = TEMPLATES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "two templates share an id");
    }

    #[test]
    fn tags_round_trip_through_the_wire() {
        for tag in MilestoneTag::ALL {
            assert_eq!(MilestoneTag::parse(tag.as_str()), Some(tag));
        }
    }

    #[test]
    fn statuses_round_trip_through_the_wire() {
        for s in [
            MilestoneStatus::Todo,
            MilestoneStatus::InProgress,
            MilestoneStatus::Done,
        ] {
            assert_eq!(MilestoneStatus::parse(s.as_str()), Some(s));
        }
    }

    #[test]
    fn an_unknown_tag_is_rejected_not_guessed() {
        assert_eq!(MilestoneTag::parse("Side-Quest"), None);
        assert_eq!(MilestoneStatus::parse("finished"), None);
    }

    #[test]
    fn week_label_does_not_invent_a_week() {
        assert_eq!(
            week_label(&ms(
                MilestoneTag::Foundation,
                MilestoneStatus::Todo,
                None,
                None
            )),
            "Not scheduled"
        );
        assert_eq!(
            week_label(&ms(
                MilestoneTag::Foundation,
                MilestoneStatus::Todo,
                Some(3),
                Some(5)
            )),
            "Weeks 3-5"
        );
        assert_eq!(
            week_label(&ms(
                MilestoneTag::Foundation,
                MilestoneStatus::Todo,
                Some(4),
                Some(4)
            )),
            "Week 4"
        );
        assert_eq!(
            week_label(&ms(
                MilestoneTag::Foundation,
                MilestoneStatus::Todo,
                Some(9),
                None
            )),
            "Week 9+"
        );
    }

    #[test]
    fn a_backwards_week_range_is_rejected() {
        assert!(!week_range_ok(Some(8), Some(3)));
        assert!(week_range_ok(Some(3), Some(8)));
        assert!(week_range_ok(None, None));
        assert!(!week_range_ok(Some(0), Some(3)));
    }

    #[test]
    fn a_linked_skill_that_is_done_moves_the_milestone() {
        let m = ms(MilestoneTag::Practice, MilestoneStatus::Todo, None, None);
        assert_eq!(progress_from_skill(&m, Some(true)), MilestoneStatus::Done);
        assert_eq!(
            progress_from_skill(&m, Some(false)),
            MilestoneStatus::InProgress
        );
    }

    #[test]
    fn an_unlinked_milestone_keeps_its_own_status() {
        let m = ms(
            MilestoneTag::Practice,
            MilestoneStatus::InProgress,
            None,
            None,
        );
        assert_eq!(progress_from_skill(&m, None), MilestoneStatus::InProgress);
    }

    #[test]
    fn progress_is_a_fraction_not_a_percentage() {
        let ms_ = vec![
            ms(MilestoneTag::Foundation, MilestoneStatus::Done, None, None),
            ms(
                MilestoneTag::Practice,
                MilestoneStatus::InProgress,
                None,
                None,
            ),
            ms(MilestoneTag::Portfolio, MilestoneStatus::Todo, None, None),
            ms(MilestoneTag::JobSearch, MilestoneStatus::Todo, None, None),
        ];
        assert_eq!(completed_fraction(&ms_), (1, 4));
    }

    #[test]
    fn an_empty_roadmap_is_zero_of_zero_not_a_percentage() {
        assert_eq!(completed_fraction(&[]), (0, 0));
    }

    #[test]
    fn the_stage_prefers_started_work_then_the_next_todo() {
        let mut rows = vec![
            ms(MilestoneTag::Foundation, MilestoneStatus::Done, None, None),
            ms(MilestoneTag::Practice, MilestoneStatus::Todo, None, None),
            ms(
                MilestoneTag::Portfolio,
                MilestoneStatus::InProgress,
                None,
                None,
            ),
            ms(MilestoneTag::JobSearch, MilestoneStatus::Todo, None, None),
        ];
        for (index, row) in rows.iter_mut().enumerate() {
            row.position = index as i64;
        }
        let report = stage(&rows);
        assert_eq!(report.current, Some(2));
        assert_eq!(report.next, Some(3));
        assert_eq!((report.done, report.in_progress, report.todo), (1, 1, 2));

        rows[2].status = MilestoneStatus::Done;
        let report = stage(&rows);
        assert_eq!(report.current, Some(1));
        assert_eq!(report.next, Some(3));
    }
}

//! Today's Mission: pick what is actually worth doing today, from real data.
//!
//! The brief asks for "up to 3 tasks for today", each with an estimated time
//! from a fixed table by task type, fitted to minutes the reader has available.
//! What follows is the selection rule and nothing else — no database, no HTTP,
//! no clock read that a test cannot control.
//!
//! # Why this is a pure function
//!
//! The first version of a "what should I do today" feature reaches for
//! `Utc::now()` and a pool handle, and then a test that seeds "closes in 2
//! days" fails at midnight, or in a month whose length differs from the
//! fixture's. Those failures are the calendar moving, not the logic being
//! wrong, and they are the reason this module takes everything it needs as an
//! argument: the day it is planning for, the candidates, and the minutes.
//!
//! The caller supplies [`NaiveDate::today`] from the same [`ReferenceClock`]
//! every other date in the backend already uses, so the mission's "closes in 2
//! days" cannot disagree with the dashboard's closing-soon count.
//!
//! # The priority rule, and why it is a rule and not a sort
//!
//! Candidates arrive in four families, and the order below is the order the
//! brief lists them. It is not arbitrary:
//!
//! 1. **Overdue before urgent.** A task whose date has passed is worse than a
//!    task due today, however important the second one is. Nothing here is
//!    late-able without a consequence.
//! 2. **Closing soonest.** Among live deadlines, the nearest date wins. A role
//!    closing tomorrow outranks one closing next week.
//! 3. **The next unfinished skill.** Roadmap order, not creation order.
//! 4. **A follow-up that is due.** An application with a next-action date
//!    falls due on that date, so it sits with the deadlines rather than after
//!    them.
//!
//! Within a family, ties break on the due date and then on the id, so the
//! output is stable: the same data always produces the same mission. A mission
//! that reshuffles on every request is one the reader cannot learn.
//!
//! # Actionable listings lead a tie
//!
//! One refinement to step 2, and it is the only one. When two deadlines are
//! within a day of each other, the internship or job in India or Remote comes
//! first — `Candidate::applicability`.
//!
//! The reason it is scoped to ties is that the unscoped version was measured and
//! rejected: it led with three events, on a feed of 102 internships, because
//! the feed's events close soonest and a deadline sort says that is the most
//! urgent thing there is. That is a true fact about dates and a bad
//! recommendation about a person's afternoon. Scoping the promotion to near-ties
//! keeps the true part — an event closing tomorrow still beats an internship
//! closing next month — and fixes the part that was arbitrary.
//!
//! # Postponing
//!
//! A postponed task is not dropped and not silently forgotten — it comes back,
//! but below anything not postponed. That is the whole semantic: "later" means
//! later in the list, not "never". A task postponed three times is still
//! eligible, which matters because a task you keep postponing is a signal, not a
//! task to delete.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::enums::OpportunityType;
use crate::ids::{ApplicationId, OpportunityId, SkillId};

/// How many tasks a mission may hold.
///
/// The brief says "up to 3". Three is also what a person will actually finish
/// in a sitting; a list of nine is a guilt document.
pub const MAX_TASKS: usize = 3;

/// The minute options the reader may choose from, ascending.
pub const MINUTE_OPTIONS: [i32; 4] = [30, 60, 90, 120];

/// A fixed estimate per task type, in minutes.
///
/// Fixed, per the brief. Not a per-row number, because nothing in the data
/// knows how long a thing takes — a skill marked "in progress" does not carry
/// an estimate, and inventing one per row would be fake data wearing a column
/// header. A table the reader can read is also a table the reader can argue
/// with, which is the only honest way to ship an estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskKind {
    /// An opportunity with a deadline. The work is deciding, not applying.
    OpportunityDeadline,
    /// The next skill in the roadmap that is not done.
    SkillNext,
    /// An application whose follow-up or next-action date is due.
    ApplicationFollowUp,
    /// A field on the profile that is empty and the app needs.
    ProfileGap,
    /// New internships with no closing date, which therefore never appear as a
    /// deadline. One task, however many rows it covers.
    ///
    /// This exists because an undated internship is not "not due" -- it is
    /// open until the source stops listing it, so a deadline-only planner can
    /// leave a reader with nothing to do while ninety-five roles sit in the
    /// review queue. The task is a REVIEW: look at what is new, not apply to
    /// all of it.
    ReviewNew,
}

impl TaskKind {
    /// The wire/storage key. Kept here so the mission route, the completion
    /// event and the page cannot disagree about a task family.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpportunityDeadline => "opportunity-deadline",
            Self::SkillNext => "skill-next",
            Self::ApplicationFollowUp => "application-follow-up",
            Self::ProfileGap => "profile-gap",
            Self::ReviewNew => "review-new",
        }
    }

    /// Parse the wire key. `None` is an unknown family, which the API rejects.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "opportunity-deadline" => Some(Self::OpportunityDeadline),
            "skill-next" => Some(Self::SkillNext),
            "application-follow-up" => Some(Self::ApplicationFollowUp),
            "profile-gap" => Some(Self::ProfileGap),
            "review-new" => Some(Self::ReviewNew),
            _ => None,
        }
    }

    /// Minutes this task is estimated to take.
    pub fn estimate_minutes(self) -> i32 {
        match self {
            // Reading a posting and deciding is the task. Applying is not.
            TaskKind::OpportunityDeadline => 15,
            // A focused block on one skill, not a whole day of it.
            TaskKind::SkillNext => 45,
            // An email or a note, with the decision attached.
            TaskKind::ApplicationFollowUp => 20,
            // Filling one field, from something the reader already has.
            TaskKind::ProfileGap => 10,
            // Reading a handful of listings and picking one. Fixed like every
            // other estimate; the count is in the title, not multiplied in.
            TaskKind::ReviewNew => 10,
        }
    }

    /// The family, for the tests and for the reason text on the page.
    pub fn label(self) -> &'static str {
        match self {
            TaskKind::OpportunityDeadline => "Opportunity decision",
            TaskKind::SkillNext => "Next skill",
            TaskKind::ApplicationFollowUp => "Application follow-up",
            TaskKind::ProfileGap => "Profile gap",
            TaskKind::ReviewNew => "Review new internships",
        }
    }
}

/// What a candidate task is about, so the page can link to it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", content = "id", rename_all = "kebab-case")]
pub enum TaskTarget {
    Opportunity(OpportunityId),
    Skill(SkillId),
    Application(ApplicationId),
    /// A named profile field, e.g. `"phone"` or `"summary"`.
    ProfileField(String),
    /// A filtered Opportunities view, as a query string (without `?`).
    /// A string rather than a typed filter because the page owns the filter
    /// vocabulary; the planner only knows which view it is sending the reader to.
    Opportunities(String),
}

impl TaskTarget {
    /// A stable, human-readable key for one task target.
    ///
    /// Completion is recorded per target, not per family: two deadlines on the
    /// same day are two tasks, and ticking one must not tick the other. The key
    /// is stored inside the event ref, so it must stay deterministic across
    /// restarts and must not depend on JSON field order.
    pub fn stable_key(&self) -> String {
        match self {
            Self::Opportunity(id) => format!("opportunity:{id}"),
            Self::Skill(id) => format!("skill:{id}"),
            Self::Application(id) => format!("application:{id}"),
            Self::ProfileField(field) => format!("profile:{field}"),
            Self::Opportunities(query) => format!("opportunities:{query}"),
        }
    }
}

/// One candidate, before selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub kind: TaskKind,
    pub target: TaskTarget,
    /// The line the page shows. Supplied by the caller because only it knows
    /// the row's display name.
    pub title: String,
    /// When it is due. `None` means "no date", which sorts after every dated
    /// task but is still eligible — an undated skill is still a skill.
    pub due: Option<NaiveDate>,
    /// How many times the reader has postponed it.
    pub postponed_count: u32,
    /// Roadmap position, for skills only. Lower is sooner.
    pub order: u32,
    /// Whether this is something the reader can APPLY to, and it is about the
    /// listing, not the reader's day.
    ///
    /// Measured on this install before this field existed: the three planned
    /// tasks were "Fastest Line Following Robot", "EurekaDev 2026" and "INDUX
    /// 5.0-2026" — three events — on a feed with 102 internships. The planner
    /// was working exactly as specified and still pointing the reader at three
    /// CTFs, because a deadline sort ranks whatever closes soonest, and the
    /// feed's events close soonest.
    ///
    /// Two conditions, both required, because either alone promotes the wrong
    /// row: an internship or a job (`is_actionable_type`) IN India or Remote
    /// (`is_open_to_you`). A London internship is a deadline the reader cannot
    /// act on, and promoting it on type alone puts back the same defect.
    ///
    /// `None` means "not an opportunity" — a skill, a follow-up, a profile
    /// field. Those are not competing with the listings, so they are neither
    /// promoted nor demoted; they are ordered by their own families as before.
    pub applicability: Option<Applicability>,
    /// Whether this opportunity is something you attend rather than apply to.
    ///
    /// A separate flag because `applicability` cannot carry it: an event and an
    /// internship abroad are both `Other`, and the mission may show at most one
    /// event. Without the distinction, capping "Other" would also cap every
    /// internship this reader cannot reach — which is the opposite of the rule.
    pub is_event: bool,
}

/// Why a candidate was or was not promoted. Ordinal: `Actionable` sorts first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Applicability {
    /// An internship or job in India or Remote.
    Actionable,
    /// Everything else: an event, a hackathon, or a listing abroad.
    Other,
}

/// Whether an opportunity TYPE is one a reader applies to rather than attends.
///
/// A hackathon, CTF, event, summit, contest or perk is something you turn up
/// to. An internship or a job is something you put your name forward for.
pub fn is_actionable_type(t: &OpportunityType) -> bool {
    matches!(t, OpportunityType::Internship | OpportunityType::Job)
}

/// A task the reader was shown and has not finished.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionTask {
    pub kind: TaskKind,
    pub target: TaskTarget,
    pub title: String,
    pub due: Option<NaiveDate>,
    pub estimate_minutes: i32,
    pub postponed_count: u32,
    /// Negative when the date has passed.
    pub days_until_due: Option<i64>,
    /// True when the task is an event/hackathon rather than an application.
    pub is_event: bool,
}

/// A day's plan, or the honest reason there isn't one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mission {
    pub date: NaiveDate,
    pub available_minutes: i32,
    pub tasks: Vec<MissionTask>,
    /// Minutes the chosen tasks add up to.
    pub planned_minutes: i32,
    /// Candidates that existed but did not fit the minutes.
    pub deferred: usize,
    /// True when there was nothing to do at all. The page says so in words
    /// rather than rendering an empty card.
    pub nothing_to_do: bool,
}

/// Rank candidates by the priority rule. Exposed so the ordering can be tested
/// on its own, which is where a regression would actually hurt.
pub fn rank(candidates: &[Candidate], today: NaiveDate) -> Vec<Candidate> {
    let mut out = candidates.to_vec();
    out.sort_by(|a, b| {
        priority_key(a, today)
            .cmp(&priority_key(b, today))
            .then_with(|| a.target.cmp(&b.target))
    });
    promote_actionable_within_a_day(&mut out, today);
    out
}

/// Move actionable listings ahead of events whose deadlines are within a day.
///
/// ## Why this is a pass and not a comparator
///
/// The obvious implementation is a `.then_with(...)` on the sort comparator:
/// "if we are within a day, the actionable one goes first". That is WRONG, and
/// not in a subtle way — the relation it defines is not a total order, so
/// `sort_by` is allowed to return an arrangement that violates it.
///
/// The counterexample, measured rather than reasoned about: given
///
/// ```text
/// A = internship, due 11th      (actionable)
/// B = event,      due 11th
/// C = internship, due 12th      (actionable)
/// D = event,      due 12th
/// ```
///
/// the pairwise rule says A<B, C<D, A<D and C<B (A and C are both within a day
/// of B and D). Both `sort_by` and `sort_unstable_by` returned
/// `B, A, D, C` — A first, fine, but D ahead of C, which the rule forbids.
/// Rust's docs are explicit that the sort may reorder equal elements freely, and
/// with a non-transitive comparator "equal" is not even well defined.
///
/// ## The pass instead
///
/// Sort by the key, which IS a total order, then walk the result once and
/// repeatedly swap an adjacent pair that is within a day of each other where an
/// actionable listing trails a non-actionable one. Adjacent swaps cannot reorder
/// anything more than a day away from anything else, so the result is a
/// function of the input — and it cannot loop, because each swap moves an
/// actionable listing strictly earlier and there is a fixed number of them.
///
/// The `while` re-runs the sweep: one pass cannot always finish, because
/// promoting one listing can bring it next to another pair that qualifies.
fn promote_actionable_within_a_day(out: &mut [Candidate], today: NaiveDate) {
    if out.len() < 2 {
        return;
    }
    loop {
        let mut swapped = false;
        for i in 1..out.len() {
            let (Some(da), Some(db)) = (days_until(&out[i - 1], today), days_until(&out[i], today))
            else {
                continue;
            };
            if (da - db).abs() > 1 {
                continue;
            }
            let trails_actionable = matches!(out[i].applicability, Some(Applicability::Actionable))
                && matches!(out[i - 1].applicability, Some(Applicability::Other));
            if trails_actionable {
                out.swap(i - 1, i);
                swapped = true;
            }
        }
        if !swapped {
            break;
        }
    }
}

/// Days from `today` until `c.due`, or `None` when undated.
fn days_until(c: &Candidate, today: NaiveDate) -> Option<i64> {
    c.due.map(|d| (d - today).num_days())
}

/// The sort key. Smaller sorts first, so "more urgent" is "smaller".
///
/// A tuple, not a packed integer. The first version multiplied the urgency
/// band by 1_000_000 and added the day offset, which overflows the moment the
/// offset is `i64::MAX` -- the sentinel for "no date" -- and a debug build
/// panicked on an undated skill rather than sorting it. Comparing components
/// is also just readable.
fn priority_key(c: &Candidate, today: NaiveDate) -> (u8, u8, i64, u32, u32) {
    // 1. Postponed tasks sink below everything not postponed. This is the
    //    only thing that outranks a deadline, because "later" has to mean
    //    later rather than never.
    let family = if c.postponed_count > 0 { 1 } else { 0 };
    // 2. Overdue first, then by nearest date. Undated last.
    let days = c.due.map(|d| (d - today).num_days());
    // The review task is undated but IS today's work: it is proposed precisely
    // when there is no dated role to do, and putting it behind every undated
    // skill and profile field meant a 120-minute plan filled its three slots
    // with those and never showed it. It sorts as if due today (urgency 1, day
    // 0), below anything overdue and above the undated queue.
    let (urgency, date_key) = if c.kind == TaskKind::ReviewNew {
        (1u8, 0i64)
    } else {
        let urgency = match days {
            Some(d) if d < 0 => 0,
            Some(_) => 1,
            None => 2,
        };
        // 3. For a real date, the nearer one sorts first; the id breaks the tie.
        (urgency, days.unwrap_or(i64::MAX))
    };
    (family, urgency, date_key, c.order, c.postponed_count)
}

/// Build the mission for `today` given `available_minutes`.
///
/// Fits whole tasks until the next one would not fit. This never splits a task
/// and never silently drops one that fits — a mission claiming 60 minutes that
/// quietly holds 75 is worse than one that says "that does not fit today".
pub fn plan(candidates: &[Candidate], today: NaiveDate, available_minutes: i32) -> Mission {
    let ranked = rank(candidates, today);
    let mut tasks: Vec<MissionTask> = Vec::new();
    let mut planned = 0;
    let mut deferred = 0;
    // How many of each family are already in. See the note on the cap below.
    let mut of_kind: std::collections::BTreeMap<TaskKind, usize> = Default::default();
    let mut events_in = 0usize;

    for c in ranked {
        if tasks.len() == MAX_TASKS {
            deferred += 1;
            continue;
        }
        // At most ONE profile gap per mission.
        //
        // Every other family yields at most one candidate by construction: a
        // task is a dated deadline, a roadmap position, or a due follow-up.
        // Profile gaps are the exception -- there are three of them, all worth
        // ten minutes, and with an empty profile they are all the same
        // priority. Filling all three slots with "add a field to your profile"
        // is not a mission, it is one task printed three times. One is enough
        // to get the reader started; the rest stay visible in the page's own
        // count of what is missing.
        if c.kind == TaskKind::ProfileGap && *of_kind.get(&c.kind).unwrap_or(&0) >= 1 {
            deferred += 1;
            continue;
        }
        // At most ONE event per mission.
        //
        // A reader with 120 minutes could otherwise get three hackathons and
        // no room for the internship the rule above just promoted. Events are
        // worth showing -- they are the one family with a hard date that is not
        // an application -- but a mission of three of them is a browsing list,
        // not a plan. The rest are counted in `deferred`, so nothing is silently
        // dropped.
        if c.is_event && events_in >= 1 {
            deferred += 1;
            continue;
        }
        *of_kind.entry(c.kind).or_insert(0) += 1;
        if c.is_event {
            events_in += 1;
        }
        let est = c.kind.estimate_minutes();
        if est > available_minutes - planned {
            // Does not fit in what is left. Count it as deferred and keep
            // looking: a later 10-minute task may still fit, and dropping the
            // whole remainder because the biggest one did not fit would be
            // the wrong answer for a reader with 30 minutes.
            deferred += 1;
            continue;
        }
        planned += est;
        tasks.push(MissionTask {
            kind: c.kind,
            target: c.target.clone(),
            title: c.title,
            due: c.due,
            estimate_minutes: est,
            postponed_count: c.postponed_count,
            days_until_due: c.due.map(|d| (d - today).num_days()),
            is_event: c.is_event,
        });
    }

    Mission {
        date: today,
        available_minutes,
        nothing_to_do: tasks.is_empty(),
        tasks,
        planned_minutes: planned,
        deferred,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("valid fixture date")
    }

    fn today() -> NaiveDate {
        d(2026, 3, 10)
    }

    fn opp(name: &str, due: Option<NaiveDate>) -> Candidate {
        Candidate {
            kind: TaskKind::OpportunityDeadline,
            target: TaskTarget::Opportunity(OpportunityId::new()),
            title: name.to_string(),
            due,
            postponed_count: 0,
            order: 0,
            applicability: Some(Applicability::Other),
            is_event: false,
        }
    }

    /// An event: a dated opportunity you attend rather than apply to.
    fn event(name: &str, due: Option<NaiveDate>) -> Candidate {
        Candidate {
            is_event: true,
            ..opp(name, due)
        }
    }

    /// An opportunity the reader can actually apply to.
    fn actionable(name: &str, due: Option<NaiveDate>) -> Candidate {
        Candidate {
            applicability: Some(Applicability::Actionable),
            ..opp(name, due)
        }
    }

    fn skill(name: &str, due: Option<NaiveDate>, order: u32) -> Candidate {
        Candidate {
            applicability: None,
            kind: TaskKind::SkillNext,
            target: TaskTarget::Skill(SkillId::new()),
            title: name.to_string(),
            due,
            postponed_count: 0,
            order,
            is_event: false,
        }
    }

    /// The reason this field exists, as a test.
    ///
    /// Before it, these three ranked first and the planner was working exactly
    /// as specified. The spec ranked by deadline; the feed's events close
    /// soonest; so the mission was three CTFs on a feed of 102 internships.
    #[test]
    fn an_actionable_listing_leads_an_event_within_a_day() {
        let ranked = rank(
            &[
                opp("CTF closes tomorrow", Some(d(2026, 3, 11))),
                opp("Hackathon closes in two days", Some(d(2026, 3, 12))),
                actionable("Backend Intern", Some(d(2026, 3, 12))),
                actionable("ML Intern", Some(d(2026, 3, 11))),
            ],
            today(),
        );
        let titles: Vec<&str> = ranked.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles[0], "ML Intern",
            "the internship closing the SAME day should lead; got {titles:?}"
        );
        assert_eq!(
            titles[1], "Backend Intern",
            "the internship within a day of the hackathon should lead it; got {titles:?}"
        );
    }

    /// The scoping is the point. An event that closes SOONER than every
    /// internship is more urgent, and reordering it would be reordering a fact.
    #[test]
    fn task_keys_are_stable_and_target_specific() {
        let a = TaskTarget::Opportunity(OpportunityId::new());
        let b = TaskTarget::Opportunity(OpportunityId::new());
        assert_eq!(a.stable_key(), a.stable_key());
        assert_ne!(a.stable_key(), b.stable_key());
        assert_eq!(
            TaskTarget::ProfileField("phone".into()).stable_key(),
            "profile:phone"
        );
        assert_eq!(TaskKind::parse("review-new"), Some(TaskKind::ReviewNew));
        assert_eq!(TaskKind::ReviewNew.as_str(), "review-new");
    }

    #[test]
    fn urgency_still_beats_applicability() {
        let ranked = rank(
            &[
                actionable("Intern, closes next month", Some(d(2026, 3, 30))),
                opp("CTF closes tomorrow", Some(d(2026, 3, 11))),
            ],
            today(),
        );
        assert_eq!(
            ranked[0].title, "CTF closes tomorrow",
            "an internship 20 days out was promoted over an event due tomorrow"
        );
    }

    /// Exactly at the boundary, and built so the KEY would give the same
    /// answer in both halves: the event closes FIRST in both, so without the
    /// promotion the event leads in both. Only the window width decides.
    #[test]
    fn the_tie_window_is_one_day_and_no_wider() {
        let at_one = rank(
            &[
                opp("Event", Some(d(2026, 3, 11))),
                actionable("Intern", Some(d(2026, 3, 12))),
            ],
            today(),
        );
        assert_eq!(
            at_one[0].title, "Intern",
            "a 1-day gap should promote the internship"
        );

        let at_two = rank(
            &[
                opp("Event", Some(d(2026, 3, 11))),
                actionable("Intern", Some(d(2026, 3, 13))),
            ],
            today(),
        );
        assert_eq!(
            at_two[0].title, "Event",
            "a 2-day gap promoted the internship — the window is wider than one day"
        );
    }

    /// The arrangement that made the pairwise comparator unusable, pinned.
    ///
    /// A/B and C/D each close on the same day; A/C are internships, B/D are
    /// events. A pairwise "within a day, actionable first" comparator says
    /// A<B, C<D, A<D and C<B. Both `sort_by` and `sort_unstable_by` returned
    /// `B, A, D, C` — D ahead of C, which the rule forbids — because the
    /// relation is not transitive and Rust is free to reorder anything it
    /// considers tied.
    ///
    /// The expected order here is the TOTAL one: every internship before every
    /// event, since the two groups are each internally date-ordered and the
    /// whole span is one day. This test fails if anyone reintroduces the
    /// comparator form, which is the whole reason it exists.
    #[test]
    fn every_actionable_listing_precedes_every_event_within_a_day() {
        let ranked = rank(
            &[
                opp("Event 11", Some(d(2026, 3, 11))),
                actionable("Intern A", Some(d(2026, 3, 11))),
                opp("Event 12", Some(d(2026, 3, 12))),
                actionable("Intern C", Some(d(2026, 3, 12))),
            ],
            today(),
        );
        let titles: Vec<&str> = ranked.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["Intern A", "Intern C", "Event 11", "Event 12"],
            "the order is not transitive — the comparator form is back"
        );
    }

    /// One sweep is not always enough: promoting a listing can bring it next to
    /// another pair that qualifies.
    #[test]
    fn promotion_cascades_past_one_pass() {
        // Ordered so that a single left-to-right sweep leaves A, then swaps to
        // B, and B is then within a day of C — which also needs moving.
        let ranked = rank(
            &[
                actionable("A", Some(d(2026, 3, 11))),
                opp("B", Some(d(2026, 3, 11))),
                opp("C", Some(d(2026, 3, 12))),
                actionable("D", Some(d(2026, 3, 12))),
            ],
            today(),
        );
        let titles: Vec<&str> = ranked.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["A", "D", "B", "C"],
            "promotion stopped after one sweep where more was needed"
        );
    }

    /// Two listings closing the SAME day is the tightest tie, and the case the
    /// whole rule exists for. Pinned separately because the window test's two
    /// halves both have a non-zero gap and would not catch an off-by-one that
    /// skipped zero.
    #[test]
    fn the_same_day_is_a_tie() {
        let ranked = rank(
            &[
                opp("Event", Some(d(2026, 3, 12))),
                actionable("Intern", Some(d(2026, 3, 12))),
            ],
            today(),
        );
        assert_eq!(
            ranked[0].title, "Intern",
            "same-day listings are not being tied"
        );
    }

    /// A skill is not a listing, so `None` must be NEUTRAL: changing the other
    /// candidate between actionable and not must not move the skill.
    ///
    /// Asserted as "the outcome is the same either way" rather than as a fixed
    /// position. The skill and the listing are in different families and the key
    /// leaves them tied, so which one leads is decided by id — asserting a
    /// particular order here would be pinning a UUID comparison, not a rule.
    /// What matters, and what this checks, is that applicability does not
    /// participate.
    #[test]
    fn a_skill_is_neither_promoted_nor_demoved() {
        let position = |listing: Candidate| -> usize {
            let cands = vec![skill("Rust", Some(d(2026, 3, 12)), 0), listing];
            rank(&cands, today())
                .iter()
                .position(|c| c.title == "Rust")
                .expect("the skill is in the list")
        };
        assert_eq!(
            position(opp("Event", Some(d(2026, 3, 12)))),
            position(actionable("Intern", Some(d(2026, 3, 12)))),
            "the skill moved when the listing's applicability changed — `None` is not neutral"
        );
    }

    /// `applicability` is not a filter: everything still gets planned, and the
    /// events are still in the mission when there is room.
    #[test]
    fn promotion_hides_nothing() {
        let m = plan(
            &[
                opp("CTF", Some(d(2026, 3, 11))),
                actionable("Intern", Some(d(2026, 3, 11))),
            ],
            today(),
            120,
        );
        let titles: Vec<&str> = m.tasks.iter().map(|t| t.title.as_str()).collect();
        assert!(titles.contains(&"CTF"), "the event was hidden: {titles:?}");
        assert!(
            titles.contains(&"Intern"),
            "the internship is missing: {titles:?}"
        );
    }

    #[test]
    fn only_internships_and_jobs_are_actionable() {
        assert!(is_actionable_type(&OpportunityType::Internship));
        assert!(is_actionable_type(&OpportunityType::Job));
        for t in [
            OpportunityType::Hackathon,
            OpportunityType::Ctf,
            OpportunityType::Event,
            OpportunityType::Summit,
            OpportunityType::Contest,
            OpportunityType::Perk,
        ] {
            assert!(
                !is_actionable_type(&t),
                "{t:?} is not something you apply to"
            );
        }
    }

    #[test]
    fn estimates_are_the_fixed_table() {
        assert_eq!(TaskKind::OpportunityDeadline.estimate_minutes(), 15);
        assert_eq!(TaskKind::SkillNext.estimate_minutes(), 45);
        assert_eq!(TaskKind::ApplicationFollowUp.estimate_minutes(), 20);
        assert_eq!(TaskKind::ProfileGap.estimate_minutes(), 10);
        assert_eq!(TaskKind::ReviewNew.estimate_minutes(), 10);
    }

    #[test]
    fn overdue_outranks_due_today_which_outranks_due_next_week() {
        let cs = vec![
            opp("next week", Some(d(2026, 3, 17))),
            opp("today", Some(today())),
            opp("overdue", Some(d(2026, 3, 8))),
        ];
        let r = rank(&cs, today());
        assert_eq!(r[0].title, "overdue");
        assert_eq!(r[1].title, "today");
        assert_eq!(r[2].title, "next week");
    }

    #[test]
    fn nearest_date_wins_within_urgency() {
        let cs = vec![
            opp("in 5 days", Some(d(2026, 3, 15))),
            opp("in 1 day", Some(d(2026, 3, 11))),
        ];
        let r = rank(&cs, today());
        assert_eq!(r[0].title, "in 1 day");
    }

    #[test]
    fn at_most_one_event_is_planned() {
        let m = plan(
            &[
                event("a", Some(today())),
                event("b", Some(today())),
                event("c", Some(today())),
            ],
            today(),
            120,
        );
        assert_eq!(m.tasks.len(), 1, "events are capped at one: {:?}", m.tasks);
        assert_eq!(m.deferred, 2);
    }

    #[test]
    fn the_review_task_sorts_ahead_of_the_undated_queue() {
        // It is undated, but it is the reason the reader opened the page when
        // nothing applicable is closing. Undated skills must not bury it.
        let review = Candidate {
            kind: TaskKind::ReviewNew,
            target: TaskTarget::Opportunities("review=undated".into()),
            title: "Review 3 new internships open to you".into(),
            due: None,
            postponed_count: 0,
            order: 0,
            applicability: None,
            is_event: false,
        };
        let r = rank(&[skill("Rust", None, 0), review], today());
        assert_eq!(r[0].kind, TaskKind::ReviewNew, "{r:?}");
    }

    #[test]
    fn undated_sorts_after_every_dated_task() {
        let cs = vec![opp("no date", None), opp("far away", Some(d(2026, 12, 1)))];
        let r = rank(&cs, today());
        assert_eq!(r[0].title, "far away");
        assert_eq!(r[1].title, "no date");
    }

    #[test]
    fn postponed_comes_back_lower_not_never() {
        let mut late = opp("urgent but postponed", Some(d(2026, 3, 8)));
        late.postponed_count = 2;
        let cs = vec![late, opp("merely soon", Some(d(2026, 3, 20)))];
        let r = rank(&cs, today());
        assert_eq!(
            r[1].title, "urgent but postponed",
            "a postponed task must still be eligible, just lower"
        );
        assert_eq!(r[0].title, "merely soon");
    }

    #[test]
    fn skills_take_roadmap_order() {
        let cs = vec![
            skill("third", None, 3),
            skill("first", None, 1),
            skill("second", None, 2),
        ];
        let r = rank(&cs, today());
        assert_eq!(r[0].title, "first");
        assert_eq!(r[2].title, "third");
    }

    #[test]
    fn the_same_data_always_gives_the_same_mission() {
        let cs: Vec<Candidate> = (0..6)
            .map(|i| opp(&format!("job {i}"), Some(today())))
            .collect();
        let a = plan(&cs, today(), 120);
        let b = plan(&cs, today(), 120);
        assert_eq!(a, b, "a mission that reshuffles cannot be learned");
    }

    #[test]
    fn fits_whole_tasks_into_the_minutes_given() {
        let cs = vec![
            opp("a", Some(today())),
            opp("b", Some(today())),
            opp("c", Some(today())),
            opp("d", Some(today())),
        ];
        let m = plan(&cs, today(), 60);
        assert!(
            m.planned_minutes <= 60,
            "planned {} > 60",
            m.planned_minutes
        );
        assert!(m.tasks.len() <= MAX_TASKS);
    }

    #[test]
    fn a_task_that_does_not_fit_is_deferred_not_hidden() {
        // One 45-minute skill against 30 minutes.
        let m = plan(&[skill("big", None, 1)], today(), 30);
        assert!(m.tasks.is_empty());
        assert_eq!(m.deferred, 1, "it must be counted, not silently dropped");
        assert!(m.nothing_to_do);
    }

    #[test]
    fn a_smaller_task_still_fits_after_a_big_one_did_not() {
        let m = plan(
            &[skill("big", None, 1), opp("small", Some(today()))],
            today(),
            30,
        );
        assert_eq!(m.tasks.len(), 1);
        assert_eq!(m.tasks[0].title, "small");
        assert_eq!(m.deferred, 1);
    }

    #[test]
    fn never_more_than_three_tasks() {
        let cs: Vec<Candidate> = (0..9).map(|_| opp("j", Some(today()))).collect();
        let m = plan(&cs, today(), 120);
        assert_eq!(m.tasks.len(), MAX_TASKS);
    }

    #[test]
    fn nothing_to_do_is_reported_honestly() {
        let m = plan(&[], today(), 90);
        assert!(m.nothing_to_do);
        assert_eq!(m.planned_minutes, 0);
    }

    #[test]
    fn three_profile_gaps_do_not_become_three_identical_tasks() {
        let gap = |f: &str| Candidate {
            applicability: None,
            kind: TaskKind::ProfileGap,
            target: TaskTarget::ProfileField(f.to_string()),
            title: format!("fill {f}"),
            due: None,
            postponed_count: 0,
            order: 0,
            is_event: false,
        };
        let m = plan(&[gap("name"), gap("college"), gap("goals")], today(), 120);
        assert_eq!(
            m.tasks.len(),
            1,
            "one profile gap is the task; the other two are deferred"
        );
        assert_eq!(m.deferred, 2);
    }

    #[test]
    fn a_dated_deadline_still_outranks_the_profile_gap() {
        let gap = Candidate {
            applicability: None,
            kind: TaskKind::ProfileGap,
            target: TaskTarget::ProfileField("name".into()),
            title: "fill name".into(),
            due: None,
            postponed_count: 0,
            order: 0,
            is_event: false,
        };
        let m = plan(&[gap, opp("closes today", Some(today()))], today(), 120);
        assert_eq!(m.tasks[0].title, "closes today");
    }

    #[test]
    fn days_until_due_is_negative_when_overdue() {
        let m = plan(&[opp("late", Some(d(2026, 3, 7)))], today(), 60);
        assert_eq!(m.tasks[0].days_until_due, Some(-3));
    }
}

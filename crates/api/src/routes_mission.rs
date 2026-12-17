//! Turning real rows into Today's Mission candidates, and the endpoints the
//! page calls.
//!
//! Everything here reads from the database. Nothing is generated, defaulted or
//! filled in: a family with no rows contributes no candidate, which is why the
//! mission can be empty and say so.
//!
//! The ordering itself lives in [`place_me_core::mission`], which is a pure
//! function over candidates and a date. This module is the adapter: rows in,
//! candidates out. Keeping them apart is what lets the selection rule be
//! tested with a fixed date and no database at all.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use place_me_core::enums::{ApplicationStatus, SkillStatus};
use place_me_core::mission::{
    is_actionable_type, plan, Applicability, Candidate, Mission, TaskKind, TaskTarget,
    MINUTE_OPTIONS,
};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// How far ahead a deadline counts as "today's work".
///
/// Three days is the PRD's own closing-soon window, so a mission and the
/// dashboard's closing-soon count are looking at the same horizon. A task due
/// in nine days is not today's problem and saying so is the point.
const HORIZON_DAYS: i64 = 3;

/// Parse a stored date string as a plain date, tolerating an instant.
fn as_date(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(d);
    }
    // An ISO instant: take the date part. The backend stores UTC and the
    // reader's zone may differ, but these rows are date-only in practice and
    // an off-by-one on a *suggestion* is not worth a timezone conversion that
    // would make the output disagree with the row the user can see.
    trimmed
        .split(['T', ' '])
        .next()
        .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
}

/// Every candidate the database can justify for `today`.
async fn collect_candidates(state: &AppState, today: NaiveDate) -> ApiResult<Vec<Candidate>> {
    let mut out: Vec<Candidate> = Vec::new();
    let horizon = today + chrono::Duration::days(HORIZON_DAYS);

    // --- 1. Opportunities with a deadline inside the horizon ---------------
    //
    // `live()` is the same query the dashboard's closing-soon feed uses, so the
    // mission and that panel cannot disagree about what is closing. Asking it
    // for a generous limit and filtering to the horizon here keeps ONE
    // definition of "live" instead of a second one written here.
    // The reader's home region, resolved once: "open to you" below must
    // mean the same set as the Opportunities Home tab, which resolves the
    // region from the same profile row.
    let home_region = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
        .get()
        .await
        .map_err(ApiError::from)?
        .home_country
        .as_deref()
        .and_then(place_me_core::regions::Region::by_code)
        .unwrap_or_else(place_me_core::regions::Region::legacy);

    let opps = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    for o in opps.live(state.now(), 200).await.map_err(ApiError::from)? {
        let Some(deadline) = o
            .deadline_at
            .as_deref()
            .or(o.ends_at.as_deref())
            .and_then(as_date)
        else {
            continue;
        };
        if deadline > horizon {
            continue;
        }
        // Actionable means BOTH conditions, and the planner requires both.
        //
        // Type alone would promote a London internship on a feed this reader
        // cannot act on, which puts back the defect the field exists to fix.
        // Bucket alone would promote an event at home, which is worse: an
        // event is not something you apply to wherever it is held.
        //
        // `location::bucket` is the SAME rule the tab counts and the feed
        // filter use — the one place it is defined — so "Open to you" here and
        // the Open-to-you tab cannot describe different sets of rows.
        let bucket = place_me_core::location::bucket_for(
            home_region,
            o.country.as_deref(),
            o.remote,
            o.location.as_deref(),
        );
        let open_to_you = matches!(
            bucket,
            place_me_core::location::LocationBucket::Home
                | place_me_core::location::LocationBucket::Remote
        );
        let actionable = is_actionable_type(&o.r#type) && open_to_you;
        out.push(Candidate {
            kind: TaskKind::OpportunityDeadline,
            target: TaskTarget::Opportunity(o.id),
            title: o.title.clone(),
            due: Some(deadline),
            postponed_count: 0,
            order: 0,
            applicability: Some(if actionable {
                Applicability::Actionable
            } else {
                Applicability::Other
            }),
            is_event: !is_actionable_type(&o.r#type),
        });
    }

    // --- 1b. One review task when no dated role is actionable ---------------
    //
    // Undated internships never appear in `live()` and never "close", so a
    // deadline-only plan can say "nothing needs doing" while ninety-five roles
    // sit in the review queue. This is the honest fallback: not a fake
    // deadline, a REVIEW task with the real count, pointing at the filtered
    // Opportunities page.
    //
    // The trigger is "no dated internship or job the reader can act on" -- the
    // same `Actionable` test the ordering uses, so the two cannot disagree about
    // whether a role is worth the afternoon. Events do not suppress it; they are
    // capped at one and are not applications.
    let has_actionable_dated = out
        .iter()
        .any(|c| matches!(c.applicability, Some(Applicability::Actionable)));
    if !has_actionable_dated {
        let undated = opps.undated_internships().await.map_err(ApiError::from)?;
        // Same bucket rule as the feed and the tab counts. Counting in SQL would
        // mean a second copy of the location predicate; filtering the rows here
        // keeps `core::location::bucket` the only definition.
        let new = undated
            .iter()
            .filter(|o| {
                matches!(
                    place_me_core::location::bucket_for(
                        home_region,
                        o.country.as_deref(),
                        o.remote,
                        o.location.as_deref()
                    ),
                    place_me_core::location::LocationBucket::Home
                        | place_me_core::location::LocationBucket::Remote
                )
            })
            .count();
        if new > 0 {
            out.push(Candidate {
                kind: TaskKind::ReviewNew,
                target: TaskTarget::Opportunities("review=undated&type=internship".to_string()),
                title: if new == 1 {
                    "Review 1 new internship open to you".to_string()
                } else {
                    format!("Review {new} new internships open to you")
                },
                due: None,
                postponed_count: 0,
                order: 0,
                applicability: None,
                is_event: false,
            });
        }
    }

    // --- 2. The next unfinished skill, in roadmap order --------------------
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    let mut unfinished: Vec<(NaiveDate, String, Candidate)> = Vec::new();
    for s in skills.list().await.map_err(ApiError::from)? {
        if s.status == SkillStatus::Done {
            continue;
        }
        let target_date = s.target_date.as_deref().and_then(as_date);
        // Only offer a skill that is due inside the horizon or has no date at
        // all. A skill with a target three weeks out is roadmap, not today.
        if let Some(t) = target_date {
            if t > horizon {
                continue;
            }
        }
        // Roadmap order: by `created_at`, then name. The backend has no
        // explicit roadmap column yet, so this is the honest proxy, and it is
        // stable across requests -- which a hash map would not be.
        let created = as_date(&s.created_at).unwrap_or(today);
        unfinished.push((
            created,
            s.name.clone(),
            Candidate {
                kind: TaskKind::SkillNext,
                target: TaskTarget::Skill(s.id),
                title: s.name.clone(),
                due: target_date,
                postponed_count: 0,
                order: 0,
                applicability: None,
                is_event: false,
            },
        ));
    }
    unfinished.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (i, (_, _, c)) in unfinished.into_iter().enumerate() {
        out.push(Candidate {
            order: i as u32,
            ..c
        });
    }

    // --- 3. Applications whose next step is due ----------------------------
    let apps = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    for a in apps.list().await.map_err(ApiError::from)? {
        let Some(at) = a.next_step_at.as_deref().and_then(as_date) else {
            continue;
        };
        if at > horizon {
            continue;
        }
        // A closed application has no follow-up left to do.
        if matches!(
            a.status,
            ApplicationStatus::Rejected | ApplicationStatus::Withdrawn
        ) {
            continue;
        }
        let title = match a.next_step.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(step) => format!("{} — {}", a.company, step),
            None => format!("{} — follow up", a.company),
        };
        out.push(Candidate {
            kind: TaskKind::ApplicationFollowUp,
            target: TaskTarget::Application(a.id),
            title,
            due: Some(at),
            postponed_count: 0,
            order: 0,
            applicability: None,
            is_event: false,
        });
    }

    // --- 4. A profile field the app needs and the reader has not filled ----
    let profile_repo = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone());
    let profile = profile_repo.get().await.map_err(ApiError::from)?;
    // Only fields the model actually has. A gap the profile cannot be filled
    // on is not a gap -- it is a task the reader can never finish.
    let blank = |s: &str| s.trim().is_empty();
    for (field, present, title) in [
        (
            "name",
            !blank(&profile.name),
            "Add your name to your profile",
        ),
        (
            "college",
            !blank(&profile.college),
            "Add your college to your profile",
        ),
        (
            "goals",
            profile
                .goals_text
                .as_deref()
                .map(|s| !blank(s))
                .unwrap_or(false),
            "Write what you are aiming at on your profile",
        ),
    ] {
        if !present {
            out.push(Candidate {
                kind: TaskKind::ProfileGap,
                target: TaskTarget::ProfileField(field.to_string()),
                title: title.to_string(),
                due: None,
                postponed_count: 0,
                order: 0,
                applicability: None,
                is_event: false,
            });
        }
    }

    Ok(out)
}

/// The wire shape of one task.
///
/// A struct rather than the core type itself: the core type is a domain
/// decision, and a rename there should not silently become an API change.
/// `camelCase` because that is what every other response in this API uses.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionTaskWire {
    pub kind: TaskKind,
    /// Stable per-target key, also the value the completion endpoint takes.
    pub key: String,
    pub target: TaskTarget,
    pub title: String,
    pub due: Option<NaiveDate>,
    pub estimate_minutes: i32,
    pub postponed_count: u32,
    pub days_until_due: Option<i64>,
    /// Why the planner chose this, in the reader's terms.
    pub why: String,
    /// The next physical action, not a restatement of the title.
    pub action: String,
    /// The record this task is about, so the task is clickable.
    pub href: String,
    /// Whether this task is an event/hackathon rather than an application.
    pub is_event: bool,
    /// Whether this target has already been completed today.
    pub done: bool,
}

fn guidance(target: &TaskTarget) -> (String, String, String) {
    match target {
        TaskTarget::Opportunity(id) => (
            "A deadline is inside the next three days and this role is open to you by location."
                .to_string(),
            "Open the role, decide whether it is worth applying to, then record the decision."
                .to_string(),
            format!("/opportunities/{}", id.0),
        ),
        TaskTarget::Skill(_) => (
            "This is the next unfinished skill in roadmap order.".to_string(),
            "Open Learning and log the next step you actually completed.".to_string(),
            "/learning".to_string(),
        ),
        TaskTarget::Application(_) => (
            "A follow-up date is inside the next three days.".to_string(),
            "Open Applications and update the next step after you contact them.".to_string(),
            "/applications".to_string(),
        ),
        TaskTarget::ProfileField(_) => (
            "Autofill needs this profile field and it is blank.".to_string(),
            "Fill it in on Targets, then come back to the mission.".to_string(),
            "/targets".to_string(),
        ),
        TaskTarget::Opportunities(query) => (
            "No dated role you can act on is closing, but undated internships are waiting."
                .to_string(),
            "Review the new internships and save the ones worth a deadline.".to_string(),
            if query.is_empty() {
                "/opportunities".to_string()
            } else {
                format!("/opportunities?{query}")
            },
        ),
    }
}

impl MissionTaskWire {
    fn new(t: &place_me_core::mission::MissionTask, done: bool) -> Self {
        let (why, action, href) = guidance(&t.target);
        Self {
            kind: t.kind,
            key: t.target.stable_key(),
            target: t.target.clone(),
            title: t.title.clone(),
            due: t.due,
            estimate_minutes: t.estimate_minutes,
            postponed_count: t.postponed_count,
            days_until_due: t.days_until_due,
            why,
            action,
            href,
            is_event: t.is_event,
            done,
        }
    }
}

/// The event kind written when a mission task is completed. One mapping for
/// both the read path (which refs are done) and the write path.
fn event_kind(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::OpportunityDeadline => "mission_opportunity_decided",
        TaskKind::SkillNext => "mission_skill_done",
        TaskKind::ApplicationFollowUp => "mission_follow_up_done",
        TaskKind::ProfileGap => "mission_profile_gap_filled",
        TaskKind::ReviewNew => "mission_review_new",
    }
}

/// Completion is per target and per day. The target key is part of the ref so
/// two deadlines cannot share one checkmark.
fn completion_ref(kind: TaskKind, target: &TaskTarget, date: NaiveDate) -> String {
    format!(
        "{}:{}:{}",
        kind.as_str(),
        target.stable_key(),
        date.format("%Y-%m-%d")
    )
}

/// `GET /mission` — today's plan for the minutes the reader has.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionBody {
    pub date: NaiveDate,
    pub available_minutes: i32,
    pub tasks: Vec<MissionTaskWire>,
    pub planned_minutes: i32,
    pub deferred: usize,
    pub nothing_to_do: bool,
    /// The options the picker offers. The page does not hard-code them, so the
    /// fixed table has exactly one definition.
    pub minute_options: Vec<i32>,
}

/// Query: `?minutes=60`.
#[derive(Debug, Deserialize)]
pub struct MissionQuery {
    pub minutes: Option<i32>,
}

pub async fn mission(
    State(state): State<AppState>,
    Query(q): Query<MissionQuery>,
) -> ApiResult<Json<MissionBody>> {
    let today = state.today();
    let candidates = collect_candidates(&state, today).await?;

    // Clamp to a real option. An arbitrary number would silently become a plan
    // the reader cannot explain, so anything unrecognised falls back to the
    // smallest choice.
    let requested = q.minutes.unwrap_or(MINUTE_OPTIONS[0]);
    let available = MINUTE_OPTIONS
        .iter()
        .copied()
        .min_by_key(|m| (m - requested).abs())
        .unwrap_or(MINUTE_OPTIONS[0]);

    let m: Mission = plan(&candidates, today, available);

    // The event log is the completion record. Read it once and build a set of
    // refs rather than asking per task, because the mission has at most a
    // handful of rows and the log is append-only.
    let done_refs: std::collections::HashSet<String> =
        place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone())
            .list()
            .await
            .map_err(ApiError::from)?
            .into_iter()
            .filter_map(|e| e.ref_id)
            .collect();
    let tasks = m
        .tasks
        .iter()
        .map(|t| {
            let done = done_refs.contains(&completion_ref(t.kind, &t.target, today));
            MissionTaskWire::new(t, done)
        })
        .collect();

    Ok(Json(MissionBody {
        date: m.date,
        available_minutes: m.available_minutes,
        tasks,
        planned_minutes: m.planned_minutes,
        deferred: m.deferred,
        nothing_to_do: m.nothing_to_do,
        minute_options: MINUTE_OPTIONS.to_vec(),
    }))
}

/// `POST /mission/tasks/{kind}/done` — mark one target done.
///
/// Completion writes an event and increments the manual activity row in one
/// transaction. The event makes the checkmark durable and inspectable; the
/// activity row is what the streak and heatmap read. `record_once` semantics
/// mean a double click is one completion, not two.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoneBody {
    pub recorded: bool,
    pub ref_id: String,
}

#[derive(Debug, Deserialize)]
pub struct DoneRequest {
    pub target: TaskTarget,
}

pub async fn mission_task_done(
    State(state): State<AppState>,
    Path(kind): Path<String>,
    Json(body): Json<DoneRequest>,
) -> ApiResult<Json<DoneBody>> {
    let task_kind = TaskKind::parse(&kind).ok_or_else(|| {
        ApiError::from(place_me_core::error::Error::validation(
            "mission",
            "kind",
            "unknown mission task kind",
        ))
    })?;
    let target_matches_kind = matches!(
        (task_kind, &body.target),
        (TaskKind::OpportunityDeadline, TaskTarget::Opportunity(_))
            | (TaskKind::SkillNext, TaskTarget::Skill(_))
            | (TaskKind::ApplicationFollowUp, TaskTarget::Application(_))
            | (TaskKind::ProfileGap, TaskTarget::ProfileField(_))
            | (TaskKind::ReviewNew, TaskTarget::Opportunities(_))
    );
    if !target_matches_kind {
        return Err(ApiError::from(place_me_core::error::Error::validation(
            "mission",
            "target",
            "target does not match the task kind",
        )));
    }

    let today = state.today();
    let ref_id = completion_ref(task_kind, &body.target, today);
    let events = place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone());
    let recorded = events
        .record_once_and_increment_activity(
            event_kind(task_kind),
            &ref_id,
            "Mission task completed",
            today,
        )
        .await
        .map_err(ApiError::from)?;
    Ok(Json(DoneBody { recorded, ref_id }))
}

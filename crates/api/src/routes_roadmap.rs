//! The roadmap endpoints.
//!
//! The one rule this module exists to enforce: **nothing is created unless the
//! reader asked.** `GET /roadmap` on a fresh install returns an empty list and
//! a list of templates to copy. It never seeds one. The only write paths are
//! `POST /roadmap` (the reader typed a milestone) and
//! `POST /roadmap/templates/{id}/copy` (the reader picked a template).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use place_me_core::ids::{MilestoneId, SkillId};
use place_me_core::roadmap::{
    completed_fraction, stage, template, week_label, week_range_ok, Milestone, MilestoneStatus,
    MilestoneTag, RoadmapTemplate, TEMPLATES,
};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type Repo = place_me_db::repo_roadmap::SqliteMilestoneRepo;

fn repo(state: &AppState) -> Repo {
    Repo::new(state.pool.clone())
}

/* -------------------------------------------------------------------- wire */

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneView {
    #[serde(flatten)]
    pub milestone: Milestone,
    /// Server-rendered so the page cannot disagree about formatting.
    pub week_label: String,
}

impl From<Milestone> for MilestoneView {
    fn from(m: Milestone) -> Self {
        let week_label = week_label(&m);
        Self {
            milestone: m,
            week_label,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapCounts {
    pub done: i64,
    pub in_progress: i64,
    pub todo: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoadmapView {
    pub milestones: Vec<MilestoneView>,
    /// The started milestone, or the first todo when nothing is started. The
    /// page shows this as "now" instead of leaving the progress bar to imply it.
    pub current: Option<MilestoneView>,
    /// The first unfinished step after `current`.
    pub next: Option<MilestoneView>,
    pub counts: RoadmapCounts,
    /// Two numbers, not a percentage: the page formats it, so there is no
    /// single "progress" value anywhere that could disagree with the list.
    pub completed: i64,
    pub total: i64,
    /// True when the reader has nothing yet. The page says so in words rather
    /// than rendering an empty stepper.
    pub empty: bool,
}

fn validate(
    state: &AppState,
    title: &str,
    description: &str,
    definition_of_done: &str,
    week_start: Option<i64>,
    week_end: Option<i64>,
) -> ApiResult<()> {
    if title.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "title",
            "a milestone needs a title",
            state.environment,
        ));
    }
    if description.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "description",
            "the brief asks for a one-line description on every milestone",
            state.environment,
        ));
    }
    if definition_of_done.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "definitionOfDone",
            "a milestone you cannot check you have finished is a wish, not a milestone",
            state.environment,
        ));
    }
    if !week_range_ok(week_start, week_end) {
        return Err(ApiError::unprocessable(
            "weekRange",
            "the end week cannot come before the start week",
            state.environment,
        ));
    }
    Ok(())
}

/* ------------------------------------------------------------------ routes */

/// `GET /roadmap` — the reader's milestones, in order.
pub async fn list(State(state): State<AppState>) -> ApiResult<Json<RoadmapView>> {
    let list = repo(&state).list().await.map_err(ApiError::from)?;
    let (completed, total) = completed_fraction(&list);
    let stage = stage(&list);
    let current = stage
        .current
        .map(|index| MilestoneView::from(list[index].clone()));
    let next = stage
        .next
        .map(|index| MilestoneView::from(list[index].clone()));
    Ok(Json(RoadmapView {
        empty: list.is_empty(),
        milestones: list.into_iter().map(MilestoneView::from).collect(),
        current,
        next,
        counts: RoadmapCounts {
            done: stage.done,
            in_progress: stage.in_progress,
            todo: stage.todo,
        },
        completed,
        total,
    }))
}

/// `GET /roadmap/templates` — the starter templates. Data, not rows.
pub async fn templates(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<&'static RoadmapTemplate>>> {
    let _ = state;
    Ok(Json(TEMPLATES.iter().collect()))
}

/// `POST /roadmap/templates/{id}/copy` — append a template to the roadmap.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedBody {
    pub created: Vec<MilestoneView>,
    pub template_name: String,
}

pub async fn copy_template(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<CopiedBody>)> {
    if template(&id).is_none() {
        return Err(ApiError::not_found(
            "roadmap template",
            &id,
            state.environment,
        ));
    }
    let Some((created, t)) = repo(&state)
        .copy_template(state.now(), &id)
        .await
        .map_err(ApiError::from)?
    else {
        return Err(ApiError::not_found(
            "roadmap template",
            &id,
            state.environment,
        ));
    };
    Ok((
        StatusCode::CREATED,
        Json(CopiedBody {
            created: created.into_iter().map(MilestoneView::from).collect(),
            template_name: t.name.to_string(),
        }),
    ))
}

/// `POST /roadmap` — create one milestone.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MilestoneBody {
    pub title: String,
    pub description: String,
    /// Accepts the label or the wire value, because the page sends the label
    /// a reader chose and a hand-written request should not have to know the
    /// kebab-case spelling.
    pub tag: String,
    pub week_start: Option<i64>,
    pub week_end: Option<i64>,
    pub definition_of_done: String,
    pub evidence_url: Option<String>,
    pub skill_id: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedBody {
    pub milestone: MilestoneView,
}

pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<MilestoneBody>,
) -> ApiResult<(StatusCode, Json<CreatedBody>)> {
    let Some(tag) = MilestoneTag::parse(&body.tag) else {
        return Err(ApiError::unprocessable(
            "tag",
            "tag must be one of foundation, practice, portfolio, job-search",
            state.environment,
        ));
    };
    validate(
        &state,
        &body.title,
        &body.description,
        &body.definition_of_done,
        body.week_start,
        body.week_end,
    )?;
    let skill_id = match body.skill_id.as_deref() {
        Some(raw) => Some(SkillId::parse(raw).map_err(|_| {
            ApiError::unprocessable("skillId", "that is not a valid skill id", state.environment)
        })?),
        None => None,
    };
    let created = repo(&state)
        .create(
            state.now(),
            place_me_db::repo_roadmap::MilestoneInput {
                title: body.title.trim().to_string(),
                description: body.description.trim().to_string(),
                tag,
                week_start: body.week_start,
                week_end: body.week_end,
                definition_of_done: body.definition_of_done.trim().to_string(),
                evidence_url: body
                    .evidence_url
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty()),
                skill_id,
            },
        )
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedBody {
            milestone: created.into(),
        }),
    ))
}

/// `PATCH /roadmap/{id}` — edit one milestone.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchBody {
    pub title: Option<String>,
    pub description: Option<String>,
    pub tag: Option<String>,
    pub week_start: Option<Option<i64>>,
    pub week_end: Option<Option<i64>>,
    pub status: Option<String>,
    pub definition_of_done: Option<String>,
    pub evidence_url: Option<Option<String>>,
    pub skill_id: Option<Option<String>>,
}

pub async fn patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<PatchBody>,
) -> ApiResult<Json<CreatedBody>> {
    let id = MilestoneId::parse(&id).map_err(|_| {
        ApiError::unprocessable("id", "that is not a valid milestone id", state.environment)
    })?;

    // Only the fields the patch actually touches are validated. A patch that
    // changes only the status must not fail because some OTHER field is
    // short, or editing would become impossible on old rows.
    if let Some(t) = body.title.as_deref() {
        if t.trim().is_empty() {
            return Err(ApiError::unprocessable(
                "title",
                "a title is required",
                state.environment,
            ));
        }
    }
    if let Some(dod) = body.definition_of_done.as_deref() {
        if dod.trim().is_empty() {
            return Err(ApiError::unprocessable(
                "definitionOfDone",
                "a milestone you cannot check you have finished is a wish, not a milestone",
                state.environment,
            ));
        }
    }

    let tag = match body.tag.as_deref() {
        Some(raw) => Some(MilestoneTag::parse(raw).ok_or_else(|| {
            ApiError::unprocessable(
                "tag",
                "tag must be one of foundation, practice, portfolio, job-search",
                state.environment,
            )
        })?),
        None => None,
    };
    let status = match body.status.as_deref() {
        Some(raw) => Some(MilestoneStatus::parse(raw).ok_or_else(|| {
            ApiError::unprocessable(
                "status",
                "status must be one of todo, in-progress, done",
                state.environment,
            )
        })?),
        None => None,
    };
    let skill_id = match body.skill_id.as_ref() {
        Some(Some(raw)) => Some(Some(SkillId::parse(raw).map_err(|_| {
            ApiError::unprocessable("skillId", "that is not a valid skill id", state.environment)
        })?)),
        Some(None) => Some(None),
        None => None,
    };

    let previous = repo(&state).get(id).await.map_err(ApiError::from)?;
    let Some(updated) = repo(&state)
        .patch(
            state.now(),
            id,
            &place_me_db::repo_roadmap::MilestonePatch {
                title: body.title.map(|t| t.trim().to_string()),
                description: body.description.map(|d| d.trim().to_string()),
                tag,
                week_start: body.week_start,
                week_end: body.week_end,
                status,
                definition_of_done: body.definition_of_done.map(|d| d.trim().to_string()),
                // `Option<Option<String>>`: an absent field leaves the link
                // alone, an explicit null clears it, and an empty string is
                // treated as a clear rather than stored as a URL that resolves
                // to nothing.
                evidence_url: body.evidence_url.map(|inner| {
                    inner.and_then(|raw| {
                        let t = raw.trim().to_string();
                        if t.is_empty() {
                            None
                        } else {
                            Some(t)
                        }
                    })
                }),
                skill_id,
            },
        )
        .await
        .map_err(ApiError::from)?
    else {
        return Err(ApiError::not_found("milestone", id, state.environment));
    };
    if previous.is_some_and(|before| before.status != MilestoneStatus::Done)
        && updated.status == MilestoneStatus::Done
    {
        crate::routes::record_activity(
            &state,
            "roadmap_done",
            &id.0.to_string(),
            format!("Completed roadmap milestone {}.", updated.title),
        )
        .await;
    }
    Ok(Json(CreatedBody {
        milestone: updated.into(),
    }))
}

/// `DELETE /roadmap/{id}`.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = MilestoneId::parse(&id).map_err(|_| {
        ApiError::unprocessable("id", "that is not a valid milestone id", state.environment)
    })?;
    if repo(&state).delete(id).await.map_err(ApiError::from)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("milestone", id, state.environment))
    }
}

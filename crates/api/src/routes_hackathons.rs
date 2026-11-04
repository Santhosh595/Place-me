//! Hackathon endpoints.
//!
//! These are the reader's participation records, not the opportunity feed. The
//! page can save a hackathon they are still in, one they finished years ago, or
//! one they only plan to enter; the status field is what makes those three
//! different without three endpoints.
//!
//! `POST /hackathons/{id}/resume` is an explicit copy, never an automatic one.
//! A hackathon does not appear on a resume until the reader asks for it, and
//! asking twice updates the same entry instead of creating duplicates.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Serialize;

use career_os_core::hackathons::{
    date_label, resume_entry, validate, Hackathon, HackathonInput, HackathonMode, HackathonStatus,
};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type Repo = career_os_db::repo_hackathons::SqliteHackathonRepo;

fn repo(state: &AppState) -> Repo {
    Repo::new(state.pool.clone())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HackathonView {
    #[serde(flatten)]
    pub hackathon: Hackathon,
    pub status_label: String,
    pub mode_label: String,
    pub date_label: String,
    pub resume_added: bool,
}

impl From<Hackathon> for HackathonView {
    fn from(h: Hackathon) -> Self {
        let status_label = HackathonStatus::parse(&h.status)
            .map(HackathonStatus::label)
            .unwrap_or("Unknown")
            .to_string();
        let mode_label = HackathonMode::parse(&h.mode)
            .map(HackathonMode::label)
            .unwrap_or("Unknown")
            .to_string();
        let date_label = date_label(h.start_date.as_deref(), h.end_date.as_deref());
        let resume_added = h.resume_entry_id.is_some();
        Self {
            hackathon: h,
            status_label,
            mode_label,
            date_label,
            resume_added,
        }
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HackathonCounts {
    pub total: usize,
    pub planned: usize,
    pub participating: usize,
    pub completed: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HackathonList {
    pub items: Vec<HackathonView>,
    pub counts: HackathonCounts,
}

/// `GET /hackathons` — newest event first, then undated records.
pub async fn list(State(state): State<AppState>) -> ApiResult<Json<HackathonList>> {
    let rows = repo(&state).list().await.map_err(ApiError::from)?;
    let mut counts = HackathonCounts {
        total: rows.len(),
        ..Default::default()
    };
    for row in &rows {
        match HackathonStatus::parse(&row.status) {
            Some(HackathonStatus::Planned) => counts.planned += 1,
            Some(HackathonStatus::Participating) => counts.participating += 1,
            Some(HackathonStatus::Completed) => counts.completed += 1,
            None => {}
        }
    }
    Ok(Json(HackathonList {
        items: rows.into_iter().map(HackathonView::from).collect(),
        counts,
    }))
}

/// `GET /hackathons/{id}` — one record.
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<HackathonView>> {
    let row = repo(&state)
        .get(&id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found("hackathon", &id, state.environment))?;
    Ok(Json(row.into()))
}

fn checked(state: &AppState, body: &HackathonInput) -> ApiResult<()> {
    validate(body)
        .map_err(|(field, reason)| ApiError::unprocessable(field, reason, state.environment))
}

/// `POST /hackathons` — save a participation record.
pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<HackathonInput>,
) -> ApiResult<(StatusCode, Json<HackathonView>)> {
    checked(&state, &body)?;
    let created = repo(&state)
        .create(state.now(), &body)
        .await
        .map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(created.into())))
}

/// `PUT /hackathons/{id}` — replace the reader-editable fields.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<HackathonInput>,
) -> ApiResult<Json<HackathonView>> {
    checked(&state, &body)?;
    let updated = repo(&state)
        .update(state.now(), &id, &body)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found("hackathon", &id, state.environment))?;
    Ok(Json(updated.into()))
}

/// `DELETE /hackathons/{id}` — forget the record, not the resume copy.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if repo(&state).delete(&id).await.map_err(ApiError::from)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("hackathon", &id, state.environment))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeCopy {
    pub entry: career_os_core::profile_doc::Entry,
    pub resume_entry_id: String,
}

/// `POST /hackathons/{id}/resume` — copy this record into the resume's
/// Hackathons section, updating the previous copy if one exists.
pub async fn add_to_resume(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<ResumeCopy>> {
    let hackathon = repo(&state)
        .get(&id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found("hackathon", &id, state.environment))?;
    let entry_id = hackathon
        .resume_entry_id
        .clone()
        .unwrap_or_else(|| format!("hackathon-{}", hackathon.id));
    let entry = resume_entry(&hackathon, &entry_id);

    let profiles = crate::routes_profile::profile_repo(&state)?;
    let mut doc = profiles.get().await.map_err(ApiError::from)?;
    if doc.entries("hackathons").iter().any(|e| e.id == entry_id) {
        doc.update_entry("hackathons", entry.clone())
            .map_err(|reason| ApiError::unprocessable("resume", reason, state.environment))?;
    } else {
        doc.add_entry("hackathons", entry.clone())
            .map_err(|reason| ApiError::unprocessable("resume", reason, state.environment))?;
    }
    profiles.save(&doc).await.map_err(ApiError::from)?;
    repo(&state)
        .set_resume_entry(state.now(), &id, &entry_id)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ResumeCopy {
        entry,
        resume_entry_id: entry_id,
    }))
}

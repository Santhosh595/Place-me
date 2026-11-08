//! Career-growth endpoints.
//!
//! One store holds the seventeen kinds of growth record the reader keeps around
//! the application itself. The overview is computed from those rows and from the
//! real application pipeline, so the funnel and the digest cannot disagree with
//! the lists they summarize.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::json;

use place_me_core::enums::ApplicationStatus;
use place_me_core::growth::{share_card, validate, GrowthInput, GrowthItem, GrowthKind};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type Repo = place_me_db::repo_growth::SqliteGrowthRepo;

fn repo(state: &AppState) -> Repo {
    Repo::new(state.pool.clone())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    pub kind: Option<String>,
    pub status: Option<String>,
}

/// `GET /growth/items` — the reader's records, soonest due first.
pub async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<Vec<GrowthItem>>> {
    let kind = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    if let Some(kind) = kind {
        if GrowthKind::parse(kind).is_none() {
            return Err(ApiError::unprocessable(
                "kind",
                format!("unknown growth kind `{kind}`"),
                state.environment,
            ));
        }
    }
    let status = query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty());
    let rows = repo(&state)
        .list(kind, status)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(rows))
}

/// `GET /growth/items/{id}` — one record.
pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<GrowthItem>> {
    let row = repo(&state)
        .get(&id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found("growth record", &id, state.environment))?;
    Ok(Json(row))
}

fn checked(state: &AppState, body: &GrowthInput) -> ApiResult<()> {
    validate(body)
        .map_err(|(field, reason)| ApiError::unprocessable(field, reason, state.environment))
}

/// `POST /growth/items` — save a record.
pub async fn create(
    State(state): State<AppState>,
    Json(body): Json<GrowthInput>,
) -> ApiResult<(StatusCode, Json<GrowthItem>)> {
    checked(&state, &body)?;
    let created = repo(&state)
        .create(state.now(), &body)
        .await
        .map_err(ApiError::from)?;
    crate::routes::record_activity(
        &state,
        "growth_created",
        &created.id,
        format!("Saved {}: {}.", created.kind, created.title),
    )
    .await;
    Ok((StatusCode::CREATED, Json(created)))
}

/// `PUT /growth/items/{id}` — replace the reader-editable fields.
pub async fn update(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<GrowthInput>,
) -> ApiResult<Json<GrowthItem>> {
    checked(&state, &body)?;
    let previous = repo(&state).get(&id).await.map_err(ApiError::from)?;
    let updated = repo(&state)
        .update(state.now(), &id, &body)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::not_found("growth record", &id, state.environment))?;
    if previous.is_some_and(|before| before.status != "done") && updated.status == "done" {
        crate::routes::record_activity(
            &state,
            "growth_done",
            &updated.id,
            format!("Completed {}: {}.", updated.kind, updated.title),
        )
        .await;
    }
    Ok(Json(updated))
}

/// `DELETE /growth/items/{id}` — forget the record.
pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if repo(&state).delete(&id).await.map_err(ApiError::from)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("growth record", &id, state.environment))
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Funnel {
    pub total: i64,
    pub wishlist: i64,
    pub applied: i64,
    pub oa: i64,
    pub interview: i64,
    pub offer: i64,
    pub rejected: i64,
    pub withdrawn: i64,
    /// Applied-or-beyond as a share of every tracked row. `None` when there is
    /// nothing to divide by, never a fabricated zero.
    pub response_rate: Option<f64>,
    pub interview_rate: Option<f64>,
    pub offer_rate: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaleApplication {
    pub id: String,
    pub company: String,
    pub role: String,
    pub status: String,
    pub age_days: i64,
    pub next_step_at: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantPerformance {
    pub variant_id: String,
    pub title: String,
    pub applications: i64,
    pub responses: i64,
    pub interviews: i64,
    pub offers: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePerformance {
    pub source: String,
    pub applications: i64,
    pub responses: i64,
    pub interviews: i64,
    pub offers: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub today: String,
    pub total_items: i64,
    pub counts_by_kind: Vec<KindCount>,
    pub by_status: ByStatus,
    pub overdue: Vec<GrowthItem>,
    pub upcoming: Vec<GrowthItem>,
    pub funnel: Funnel,
    pub variant_performance: Vec<VariantPerformance>,
    pub unassigned_applications: i64,
    pub source_performance: Vec<SourcePerformance>,
    pub unattributed_applications: i64,
    pub stale_applications: Vec<StaleApplication>,
    pub brag_this_week: i64,
    pub open_learning_tasks: i64,
    pub offers: Vec<GrowthItem>,
    pub digest: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindCount {
    pub kind: String,
    pub label: String,
    pub count: i64,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ByStatus {
    pub open: i64,
    pub active: i64,
    pub done: i64,
    pub archived: i64,
}

fn is_open_status(status: &str) -> bool {
    !matches!(status, "done" | "archived")
}

/// `GET /growth/overview` — the page header and the weekly digest.
pub async fn overview(State(state): State<AppState>) -> ApiResult<Json<Overview>> {
    let today = state.today();
    let items = repo(&state)
        .list(None, None)
        .await
        .map_err(ApiError::from)?;

    let mut counts_by_kind = Vec::new();
    for kind in place_me_core::growth::KINDS {
        let count = items.iter().filter(|item| item.kind == *kind).count() as i64;
        counts_by_kind.push(KindCount {
            kind: (*kind).to_string(),
            label: GrowthKind::parse(kind)
                .map(GrowthKind::label)
                .unwrap_or(kind)
                .to_string(),
            count,
        });
    }
    let total_items = items.len() as i64;

    let mut by_status = ByStatus::default();
    for item in &items {
        match item.status.as_str() {
            "active" => by_status.active += 1,
            "done" => by_status.done += 1,
            "archived" => by_status.archived += 1,
            _ => by_status.open += 1,
        }
    }

    let horizon = today + Duration::days(14);
    let mut overdue = Vec::new();
    let mut upcoming = Vec::new();
    for item in &items {
        let Some(raw) = item.due_date.as_deref() else {
            continue;
        };
        let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") else {
            continue;
        };
        if is_open_status(&item.status) && date < today {
            overdue.push(item.clone());
        } else if date >= today && date <= horizon {
            upcoming.push(item.clone());
        }
    }

    let applications = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    let mut funnel = Funnel {
        total: applications.len() as i64,
        ..Default::default()
    };
    for application in &applications {
        match application.status {
            ApplicationStatus::Wishlist => funnel.wishlist += 1,
            ApplicationStatus::Applied => funnel.applied += 1,
            ApplicationStatus::OnlineAssessment => funnel.oa += 1,
            ApplicationStatus::Interview => funnel.interview += 1,
            ApplicationStatus::Offer => funnel.offer += 1,
            ApplicationStatus::Rejected => funnel.rejected += 1,
            ApplicationStatus::Withdrawn => funnel.withdrawn += 1,
        }
    }
    let applied_or_beyond =
        funnel.applied + funnel.oa + funnel.interview + funnel.offer + funnel.rejected;
    let beyond_applied = funnel.oa + funnel.interview + funnel.offer;
    if applied_or_beyond > 0 {
        let denom = applied_or_beyond as f64;
        funnel.response_rate = Some(beyond_applied as f64 / denom);
        funnel.interview_rate = Some((funnel.interview + funnel.offer) as f64 / denom);
        funnel.offer_rate = Some(funnel.offer as f64 / denom);
    }

    let variant_titles: std::collections::HashMap<&str, &str> = items
        .iter()
        .filter(|item| item.kind == "resume_variant")
        .map(|item| (item.id.as_str(), item.title.as_str()))
        .collect();
    let mut variant_groups: std::collections::BTreeMap<&str, VariantPerformance> =
        std::collections::BTreeMap::new();
    let mut unassigned_applications = 0;
    for application in &applications {
        let Some(variant_id) = application.resume_variant_id.as_deref() else {
            unassigned_applications += 1;
            continue;
        };
        let entry = variant_groups
            .entry(variant_id)
            .or_insert_with(|| VariantPerformance {
                variant_id: variant_id.to_string(),
                title: variant_titles
                    .get(variant_id)
                    .map(|title| (*title).to_string())
                    .unwrap_or_else(|| "Missing variant record".to_string()),
                applications: 0,
                responses: 0,
                interviews: 0,
                offers: 0,
            });
        entry.applications += 1;
        match application.status {
            ApplicationStatus::OnlineAssessment
            | ApplicationStatus::Interview
            | ApplicationStatus::Offer => entry.responses += 1,
            _ => {}
        }
        if matches!(
            application.status,
            ApplicationStatus::Interview | ApplicationStatus::Offer
        ) {
            entry.interviews += 1;
        }
        if application.status == ApplicationStatus::Offer {
            entry.offers += 1;
        }
    }
    let variant_performance: Vec<VariantPerformance> = variant_groups.into_values().collect();

    let mut source_groups: std::collections::BTreeMap<&str, SourcePerformance> =
        std::collections::BTreeMap::new();
    let mut unattributed_applications = 0;
    for application in &applications {
        let Some(source) = application.source.as_deref() else {
            unattributed_applications += 1;
            continue;
        };
        let entry = source_groups
            .entry(source)
            .or_insert_with(|| SourcePerformance {
                source: source.to_string(),
                applications: 0,
                responses: 0,
                interviews: 0,
                offers: 0,
            });
        entry.applications += 1;
        if matches!(
            application.status,
            ApplicationStatus::OnlineAssessment
                | ApplicationStatus::Interview
                | ApplicationStatus::Offer
        ) {
            entry.responses += 1;
        }
        if matches!(
            application.status,
            ApplicationStatus::Interview | ApplicationStatus::Offer
        ) {
            entry.interviews += 1;
        }
        if application.status == ApplicationStatus::Offer {
            entry.offers += 1;
        }
    }
    let source_performance: Vec<SourcePerformance> = source_groups.into_values().collect();

    let mut stale_applications = Vec::new();
    for application in &applications {
        if !application.status.is_open() {
            continue;
        }
        let anchor = application
            .applied_at
            .clone()
            .or_else(|| Some(application.created_at.clone()));
        let age_days = anchor
            .as_deref()
            .and_then(|raw| {
                NaiveDate::parse_from_str(raw.get(..10).unwrap_or(raw), "%Y-%m-%d").ok()
            })
            .map(|date| (today - date).num_days())
            .unwrap_or(0);
        let overdue_step = application
            .next_step_at
            .as_deref()
            .and_then(|raw| NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok())
            .is_some_and(|date| date <= today);
        if age_days >= 14 || overdue_step {
            stale_applications.push(StaleApplication {
                id: application.id.to_string(),
                company: application.company.clone(),
                role: application.role.clone(),
                status: application.status.as_str().to_string(),
                age_days,
                next_step_at: application.next_step_at.clone(),
            });
        }
    }
    stale_applications.sort_by_key(|application| -application.age_days);

    let brag_this_week = items
        .iter()
        .filter(|item| item.kind == "brag")
        .filter(|item| {
            item.created_at
                .get(..10)
                .and_then(|raw| NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok())
                .is_some_and(|date| date >= today - Duration::days(7))
        })
        .count() as i64;
    let open_learning_tasks = items
        .iter()
        .filter(|item| item.kind == "learning_task" && is_open_status(&item.status))
        .count() as i64;
    let mut offers: Vec<GrowthItem> = items
        .iter()
        .filter(|item| item.kind == "offer")
        .cloned()
        .collect();
    offers.sort_by(|a, b| {
        offer_amount(b)
            .partial_cmp(&offer_amount(a))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut digest = Vec::new();
    if total_items == 0 {
        digest.push("Nothing recorded in the growth workspace yet.".into());
    } else {
        digest.push(format!(
            "{} records: {} open, {} active, {} done.",
            total_items, by_status.open, by_status.active, by_status.done
        ));
    }
    if !overdue.is_empty() {
        digest.push(format!("{} items are overdue.", overdue.len()));
    }
    if !upcoming.is_empty() {
        digest.push(format!(
            "{} items are due in the next 14 days.",
            upcoming.len()
        ));
    }
    if applied_or_beyond > 0 {
        digest.push(format!(
            "{} applications reached applied or beyond, and {} reached an interview or offer.",
            applied_or_beyond, beyond_applied
        ));
    }
    if !stale_applications.is_empty() {
        digest.push(format!(
            "{} open applications have not moved for two weeks or have a due next step.",
            stale_applications.len()
        ));
    }
    if brag_this_week > 0 {
        digest.push(format!(
            "{} wins were recorded this week. Turn one into a resume bullet.",
            brag_this_week
        ));
    }
    if open_learning_tasks > 0 {
        digest.push(format!("{open_learning_tasks} learning tasks are open."));
    }

    Ok(Json(Overview {
        today: today.to_string(),
        total_items,
        counts_by_kind,
        by_status,
        overdue,
        upcoming,
        funnel,
        variant_performance,
        unassigned_applications,
        source_performance,
        unattributed_applications,
        stale_applications,
        brag_this_week,
        open_learning_tasks,
        offers,
        digest,
    }))
}

fn offer_amount(item: &GrowthItem) -> f64 {
    item.data
        .get("compensation")
        .and_then(|value| {
            value
                .as_f64()
                .or_else(|| value.as_str().and_then(|raw| raw.parse::<f64>().ok()))
        })
        .unwrap_or(0.0)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareView {
    pub text: String,
    pub profile_id: String,
    pub updated_at: String,
}

/// `GET /growth/share` — the text share card for the reader's public-profile
/// record. It pulls in nothing the record does not carry.
pub async fn share(State(state): State<AppState>) -> ApiResult<Json<ShareView>> {
    let items = repo(&state)
        .list(Some("public_profile"), None)
        .await
        .map_err(ApiError::from)?;
    let Some(profile) = items.into_iter().next() else {
        return Err(ApiError::not_found(
            "public profile",
            "share",
            state.environment,
        ));
    };
    Ok(Json(ShareView {
        text: share_card(&profile),
        profile_id: profile.id.clone(),
        updated_at: profile.updated_at.clone(),
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindCatalog {
    pub kinds: Vec<KindMeta>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KindMeta {
    pub kind: String,
    pub label: String,
    pub description: &'static str,
}

/// `GET /growth/kinds` — the catalogue the UI renders from, so a new kind
/// appears in the client without a second list to keep in sync.
pub async fn kinds() -> Json<KindCatalog> {
    let descriptions = [
        (
            "brag",
            "A win worth remembering, with the impact and the evidence.",
        ),
        (
            "resume_variant",
            "A resume draft aimed at one role, with the changes and ATS score.",
        ),
        (
            "star_story",
            "Situation, task, action, result for behavioural interviews.",
        ),
        (
            "interview_drill",
            "A scheduled practice round with questions and a self-score.",
        ),
        (
            "follow_up",
            "A message owed to a person or a company, with a date.",
        ),
        (
            "contact",
            "A person in your network, how you met them and the last touch.",
        ),
        (
            "referral",
            "A referral request and where it currently stands.",
        ),
        (
            "company_dossier",
            "What you know about a company before you interview.",
        ),
        (
            "skill_evidence",
            "Proof behind a claimed skill: repo, certificate or shipped work.",
        ),
        (
            "learning_task",
            "One concrete thing to learn, with a due date and a resource.",
        ),
        (
            "case_study",
            "Problem, approach, result and metrics for one project.",
        ),
        (
            "github_audit",
            "A checklist of what a reviewer will look for in a repository.",
        ),
        (
            "public_profile",
            "The headline, about and skills you are happy to share.",
        ),
        (
            "offer",
            "An offer, its compensation and the decision deadline.",
        ),
        (
            "career_path",
            "A target role, the gap to it and the ordered next steps.",
        ),
        (
            "weekly_review",
            "The week's wins, blockers and next actions in one place.",
        ),
        (
            "commitment",
            "A promise for the week and who is holding you to it.",
        ),
    ];
    let kinds = descriptions
        .into_iter()
        .map(|(kind, description)| KindMeta {
            kind: kind.to_string(),
            label: GrowthKind::parse(kind)
                .map(GrowthKind::label)
                .unwrap_or(kind)
                .to_string(),
            description,
        })
        .collect();
    Json(KindCatalog { kinds })
}

/// Keep the JSON shape used in errors stable even though the handlers return
/// typed structs; this also lets the compiler see `json!` is used.
#[allow(dead_code)]
fn error_shape() -> serde_json::Value {
    json!({})
}

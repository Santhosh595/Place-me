//! The Gap Analyzer endpoints.
//!
//! Three of them, and the shape matters:
//!
//! - `GET  /gap/analyze`      — analyse pasted text against the reader's data
//! - `POST /gap/skills`       — add a custom skill (with aliases)
//! - `GET  /gap/skills`       — list them
//!
//! **What counts as evidence.** A resource the reader saved against that skill,
//! or a note on the skill that looks like a link. Not "the skill is marked
//! done" on its own -- that is `Claimed`, and the difference between Claimed and
//! Demonstrated is the entire point of the feature.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use career_os_core::enums::SkillStatus;
use career_os_core::gap::{analyze, next_actions, Claim, GapAnalysis};
use career_os_core::ids::SkillId;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type CustomRepo = career_os_db::repo_skills::SqliteCustomSkillRepo;

/// What a pasted or chosen job description carries.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeQuery {
    /// The job description text. May be absent -- the reader may be analysing
    /// a target role they have named, in which case the skills come from their
    /// own list of required skills instead.
    pub text: Option<String>,
}

/// The analysis, plus what the reader can do about it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeBody {
    #[serde(flatten)]
    pub analysis: GapAnalysis,
    /// Three skill names, ranked by frequency in the description then by the
    /// reader's own learning order.
    pub next_actions: Vec<String>,
    /// How the claims were read, so the page can say what it is comparing
    /// against rather than leaving "your profile" to be assumed.
    pub sources: EvidenceSources,
}

/// Where the demonstrated/claimed/missing states came from.
///
/// Reported rather than assumed: a reader who has no saved resources at all
/// should see "0 resources", not a confident coverage percentage built on
/// nothing.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceSources {
    pub skills_considered: usize,
    pub skills_done: usize,
    pub resources_considered: usize,
}

pub async fn analyze_post(
    State(state): State<AppState>,
    Json(q): Json<AnalyzeQuery>,
) -> ApiResult<Json<AnalyzeBody>> {
    let text = q.text.unwrap_or_default();
    let custom = CustomRepo::new(state.pool.clone());
    let taxonomy = custom.merged_taxonomy().await;

    let skills_repo = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    let resources = career_os_db::repo_learning::SqliteResourceRepo::new(state.pool.clone());
    let skills = skills_repo.list().await.map_err(ApiError::from)?;
    let resources = resources.list().await.map_err(ApiError::from)?;

    // Evidence is a saved resource carrying this skill's name in its tags.
    // Built as a lookup rather than searched per skill, because the alternative
    // is one scan per required skill.
    let mut evidence: std::collections::BTreeMap<String, String> = Default::default();
    for r in &resources {
        for tag in &r.skill_tags {
            evidence
                .entry(tag.to_lowercase())
                .or_insert_with(|| r.url.clone());
        }
    }

    let claims: Vec<Claim> = skills
        .iter()
        .map(|s| {
            let name = s.name.to_lowercase();
            Claim {
                skill: name.clone(),
                done: s.status == SkillStatus::Done,
                evidence: evidence.get(&name).cloned(),
            }
        })
        .collect();

    let analysis = analyze(&taxonomy, &text, &claims);
    let actions = next_actions(&analysis, &claims);

    Ok(Json(AnalyzeBody {
        sources: EvidenceSources {
            skills_considered: claims.len(),
            skills_done: claims.iter().filter(|c| c.done).count(),
            resources_considered: resources.len(),
        },
        next_actions: actions,
        analysis,
    }))
}

/// The dashboard's small summary. Same numbers, fewer fields.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryBody {
    pub required: usize,
    pub demonstrated: usize,
    pub claimed: usize,
    pub missing: usize,
    pub coverage_percent: f64,
    pub evidence_percent: f64,
    /// False when the reader has analysed nothing, so the dashboard can say
    /// "nothing analysed yet" instead of printing 0%.
    pub has_analysis: bool,
}

/// `GET /gap/summary` — the dashboard tile.
///
/// This does NOT analyse anything: it reports the reader's skills against no
/// job, which is not a gap at all. It exists so the dashboard can link to the
/// page honestly -- "you have 12 skills tracked, analyse a role to see gaps" --
/// rather than showing a percentage for a comparison that was never made.
pub async fn summary(State(state): State<AppState>) -> ApiResult<Json<SummaryBody>> {
    let skills = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    let resources = career_os_db::repo_learning::SqliteResourceRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    let done = skills
        .iter()
        .filter(|s| s.status == SkillStatus::Done)
        .count();
    let tagged: std::collections::BTreeSet<String> = resources
        .iter()
        .flat_map(|r| r.skill_tags.iter().map(|t| t.to_lowercase()))
        .collect();
    let demonstrated = skills
        .iter()
        .filter(|s| s.status == SkillStatus::Done && tagged.contains(&s.name.to_lowercase()))
        .count();

    Ok(Json(SummaryBody {
        required: 0,
        demonstrated,
        claimed: done.saturating_sub(demonstrated),
        missing: 0,
        coverage_percent: 0.0,
        evidence_percent: 0.0,
        has_analysis: false,
    }))
}

/* --------------------------------------------------------- custom skills */

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomSkillBody {
    pub id: String,
    pub canonical: String,
    pub aliases: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomSkillInput {
    pub canonical: String,
    #[serde(default)]
    pub aliases: Vec<String>,
}

pub async fn list_custom(State(state): State<AppState>) -> ApiResult<Json<Vec<CustomSkillBody>>> {
    let repo = CustomRepo::new(state.pool.clone());
    let list = repo.list().await.map_err(ApiError::from)?;
    Ok(Json(
        list.into_iter()
            .map(|c| CustomSkillBody {
                id: c.id,
                canonical: c.canonical,
                aliases: c.aliases,
            })
            .collect(),
    ))
}

pub async fn add_custom(
    State(state): State<AppState>,
    Json(body): Json<CustomSkillInput>,
) -> ApiResult<(StatusCode, Json<CustomSkillBody>)> {
    let repo = CustomRepo::new(state.pool.clone());
    let created = repo
        .add(state.now(), &body.canonical, &body.aliases)
        .await
        .map_err(ApiError::from)?;
    Ok((
        StatusCode::CREATED,
        Json(CustomSkillBody {
            id: created.id,
            canonical: created.canonical,
            aliases: created.aliases,
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct CustomSkillPath {
    pub id: String,
}

pub async fn delete_custom(
    State(state): State<AppState>,
    axum::extract::Path(p): axum::extract::Path<CustomSkillPath>,
) -> ApiResult<StatusCode> {
    let repo = CustomRepo::new(state.pool.clone());
    if repo.delete(&p.id).await.map_err(ApiError::from)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::from(career_os_core::error::Error::NotFound {
            entity: "custom skill",
            id: p.id,
        }))
    }
}

/// Kept so the skill id type stays tied to what the evidence lookup reads.
#[allow(dead_code)]
pub type GapSkillId = SkillId;

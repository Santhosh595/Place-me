//! Route handlers.
//!
//! Handlers are deliberately thin: validate input, call a repository or the
//! pipeline, return a model. No business rule lives here, because a rule in a
//! handler can only be tested by standing up a server.
//!
//! Route names and response shapes are fixed by the existing TypeScript contract in
//! `lib/api.ts` — a change here is a change to the frontend.

use crate::view::PerkRowView;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};

use place_me_core as core;
use place_me_core::enums::*;
use place_me_core::error::Error;
use place_me_core::ids::*;
use place_me_core::models::*;
use place_me_core::preferences::{Preferences, PreferencesPatch};

use crate::view::OpportunityView;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Record a user action in both the event log and the manual activity day.
///
/// Insights reads `activity`, while the Progress timeline reads `events`. Writing
/// only one of them was the bug: a done mission darkened the heatmap, but creating
/// an application, finishing a milestone or analysing a message did not. Activity
/// is a count of meaningful actions, not connector measurements, so these writes
/// use the `manual` source.
///
/// The ref is scoped to the day, so refreshing a page or repeating the same
/// transition cannot inflate the calendar. Errors are logged rather than returned:
/// the user's write already succeeded, and losing a heatmap square is preferable
/// to reporting a failed application because telemetry could not be written.
pub(crate) async fn record_activity(
    state: &AppState,
    action: &str,
    ref_id: &str,
    summary: impl Into<String>,
) {
    let date = state.today();
    let scoped = format!("{ref_id}:{}", date.format("%Y-%m-%d"));
    let events = place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone());
    if let Err(error) = events
        .record_once_and_increment_activity(
            &format!("activity_{action}"),
            &scoped,
            &summary.into(),
            date,
        )
        .await
    {
        tracing::warn!(%error, action, "could not record user activity");
    }
}

// ------------------------------------------------------------------ health

/// `GET /health`
pub async fn health(State(state): State<AppState>) -> ApiResult<Json<HealthBody>> {
    crate::state::health(State(state)).await
}

/// The health payload, re-exported so the router can name it in the OpenAPI doc.
pub type HealthBody = crate::state::Health;

// ------------------------------------------------------------ opportunities

/// Query parameters for `GET /opportunities`.
///
/// Serde names are snake_case because these arrive as query strings; the response
/// models are camelCase. The mismatch is intentional and matches the existing
/// frontend, which sends `?type=` and `?closingWithinDays=` style keys — so these
/// use `alias` to accept both spellings.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct OpportunityQuery {
    /// Opaque keyset cursor from a previous page.
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub r#type: Option<String>,
    pub status: Option<String>,
    pub source_id: Option<String>,
    pub remote_only: Option<bool>,
    pub search: Option<String>,
    pub include_needs_date: Option<bool>,
    pub closing_within_days: Option<i64>,
    pub verified: Option<String>,
    /// Comma-separated skill names: `?skill=Python,Docker`.
    ///
    /// Comma-separated rather than repeated `?skill=` parameters because plain
    /// serde cannot collect repeated query keys into a `Vec<String>` -- that
    /// needs an extra crate (`serde_html_form`) and a URL-encoded comma is a
    /// smaller cost than a new dependency for one query parameter. It reads fine
    /// in a URL bar, which is the only place a human sees it.
    ///
    /// OR-ed: a row matches if it carries ANY of them. "Python or Docker" is
    /// what a multi-select filter means; AND across skills returns almost nothing
    /// and is what a filter bar gets complained about.
    pub skill: Option<String>,
    /// Company / organiser substring.
    pub organizer: Option<String>,
    /// Where it is: `india`, `remote` or `international`. Absent = `All`.
    ///
    /// Rejected as a 422 on an unknown value, like every other enum on this
    /// query -- a typo should be told, not left wondering why nothing matched.
    pub bucket: Option<String>,
}

impl OpportunityQuery {
    /// Converts to the repository filter, rejecting unknown enum values.
    ///
    /// An unknown `?type=` is a 422 with the field named, not a silently empty feed:
    /// a client that sends a typo should be told, not left wondering why nothing
    /// matched.
    pub fn to_filter(&self) -> ApiResult<OpportunityFilter> {
        Ok(OpportunityFilter {
            r#type: parse_enum("type", self.r#type.as_deref())?,
            status: parse_enum("status", self.status.as_deref())?,
            source_id: parse_id("sourceId", self.source_id.as_deref())?,
            remote_only: self.remote_only,
            search: self
                .search
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            include_needs_date: self.include_needs_date,
            closing_within_days: self.closing_within_days,
            verified: parse_enum("verified", self.verified.as_deref())?,
            // Blanks dropped, and case preserved: the stored values are
            // canonical spellings from the dictionary, and lowercasing here would
            // stop them matching.
            skills: self
                .skill
                .as_deref()
                .map(|raw| {
                    raw.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            // Parsed here rather than in the repository so the rejection is a
            // 422 with the field named, alongside every other bad enum here.
            bucket: parse_enum("bucket", self.bucket.as_deref())?,
            organizer: self
                .organizer
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        })
    }

    /// Page size, clamped to the configured maximum.
    ///
    /// A `?limit=100000` must not be able to ask the database for everything; the
    /// clamp is applied here rather than trusted from the query string.
    pub fn page_size(&self, default: u32, max: u32) -> u32 {
        core::validate::page_limit(self.limit, default, max)
    }
}

/// Parses an optional enum value from a query parameter.
fn parse_enum<T>(field: &'static str, raw: Option<&str>) -> ApiResult<Option<T>>
where
    T: core::enums::Parse,
{
    let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    T::parse(v).map(Some).ok_or_else(|| {
        ApiError::from(Error::validation(
            "query",
            field,
            format!("`{v}` is not a recognised value"),
        ))
    })
}

/// Parses an optional id.
fn parse_id<T>(field: &'static str, raw: Option<&str>) -> ApiResult<Option<T>>
where
    T: core::ids::Id,
{
    let Some(v) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    T::parse(v).map(Some).map_err(|_| {
        ApiError::from(Error::validation(
            "query",
            field,
            format!("`{v}` is not a valid identifier"),
        ))
    })
}

/// `GET /opportunities` — the main feed.
/// A page of perks, newest first.
///
/// No cursor: unlike the opportunity feed this is a short catalogue from one
/// publisher, not a firehose, and a resume cursor for 26 rows would be
/// machinery with nothing to resume.
/// Perks take a page size and nothing else.
///
/// The filter surface is empty on purpose. A perk has no deadline, status, or
/// skills to narrow by, and inventing a filter over a one-publisher catalogue
/// would be a control that does something other than it appears to.
#[derive(Debug, Default, serde::Deserialize)]
pub struct PerkQuery {
    pub limit: Option<u32>,
}

impl PerkQuery {
    fn page_size(&self, default: u32, max: u32) -> u32 {
        self.limit.unwrap_or(default).clamp(1, max)
    }
}

pub async fn list_perks(
    State(state): State<AppState>,
    Query(q): Query<PerkQuery>,
) -> ApiResult<Json<serde_json::Value>> {
    let repo = place_me_db::repo_ops::SqlitePerkRepo::new(state.pool.clone());
    let limit = q.page_size(state.config.page_size, 200);
    let perks = repo
        .list(limit)
        .await
        .map_err(|e| ApiError::from(Error::validation("perk", "list", e.to_string())))?;

    // Every row carries whether the publisher marks it student-specific, and the
    // count is returned because a "student perks" page that quietly holds
    // general discounts needs to say so in the only place a reader will
    // believe: the first line they read.
    let student_count = perks.iter().filter(|p| p.is_student).count();
    Ok(Json(serde_json::json!({
        "items": perks.iter().map(PerkRowView::from_row).collect::<Vec<_>>(),
        "total": perks.len(),
        "studentCount": student_count,
    })))
}

/// The counts the /opportunities tabs are labelled with, plus the freshness
/// line at the foot of the page.
///
/// One endpoint rather than three because they are one read: they must be
/// consistent with each other and with the list, and separate calls are three
/// chances to disagree. The freshness data rides along because "last synced
/// from N sources" is the same question as "how much of this came from where".
pub async fn opportunity_counts(
    State(state): State<AppState>,
) -> ApiResult<Json<place_me_db::repo_opportunity::FeedCounts>> {
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    repo.feed_counts(state.now())
        .await
        .map(Json)
        .map_err(ApiError::from)
}

pub async fn list_opportunities(
    State(state): State<AppState>,
    Query(q): Query<OpportunityQuery>,
) -> ApiResult<Json<Page<OpportunityView>>> {
    let filter = q.to_filter()?;
    let limit = q.page_size(state.config.page_size, 200);
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());

    // A search is served from the FTS index and is not paginated by cursor: bm25
    // ordering has no stable key to resume from, so a cursor into it would skip or
    // repeat rows. It is capped at the page size instead.
    let page = match filter.search.clone() {
        Some(query) => Page {
            items: repo.search(&query, limit).await.map_err(ApiError::from)?,
            next_cursor: None,
            has_more: false,
        },
        None => repo
            .live_page(filter, limit, q.cursor.as_deref(), state.now())
            .await
            .map_err(ApiError::from)?,
    };

    // A1/A4: `days_left` and `company_name` are derived, not stored, so the row
    // model cannot carry them. Project once, with a single `today` for the whole
    // page so no two rows disagree about what day it is.
    let mut projected = crate::view::page(
        page,
        &crate::view::load_lookups(&state).await,
        state.today(),
    );
    attach_trust_summaries(&state, &mut projected).await?;
    Ok(Json(projected))
}

/// Attach compact trust fields with one query for the whole page.
async fn attach_trust_summaries(
    state: &AppState,
    page: &mut Page<OpportunityView>,
) -> Result<(), ApiError> {
    if page.items.is_empty() {
        return Ok(());
    }
    let marks = (1..=page.items.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!("SELECT id, trust_verdict, trust_score FROM opportunities WHERE id IN ({marks}) AND trust_verdict IS NOT NULL");
    let mut query = sqlx::query(&sql);
    for item in &page.items {
        query = query.bind(&item.id);
    }
    let rows = query
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::from(place_me_db::DbError::Query(e.to_string())))?;
    for row in rows {
        use sqlx::Row;
        let id: String = row.get("id");
        let verdict: String = row.get("trust_verdict");
        let score: i64 = row.get("trust_score");
        if let Some(item) = page.items.iter_mut().find(|item| item.id == id) {
            item.trust = Some(crate::view::TrustSummary {
                verdict,
                score: score.clamp(0, u16::MAX as i64) as u16,
            });
        }
    }
    Ok(())
}

/// `GET /opportunities/:id`
pub async fn get_opportunity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<OpportunityView>> {
    let id = OpportunityId::parse(&id)
        .map_err(|_| ApiError::not_found("opportunity", &id, state.environment))?;
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let row = repo.get_one(id).await.map_err(|e| match e {
        place_me_db::error::DbError::NotFound { .. } => {
            ApiError::not_found("opportunity", id, state.environment)
        }
        other => ApiError::from(other),
    })?;

    // Same projection as the list, so a detail view and a row in the feed can
    // never disagree about `days_left`.
    Ok(Json(OpportunityView::from_row(
        &row,
        &crate::view::load_lookups(&state).await,
        state.today(),
    )))
}

/// `PATCH /opportunities/:id` — status and relevance feedback, plus the
/// deadline for an item that arrived undated.
///
/// PRD 5.2 holds undated items in a review queue rather than showing them
/// undated or dropping them. That queue is only actionable if a human can
/// supply the date, so `deadlineAt` is settable here. Without it the review
/// panel could only ever be read, never cleared, and the one screen meant to
/// fix a data gap became a permanent to-do.
///
/// A `null` deadline is refused rather than accepted: an item with no date is
/// precisely what the queue exists to resolve, so accepting `null` would let a
/// caller put a row back where it started while appearing to have acted.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpportunityPatch {
    pub status: Option<String>,
    /// The user's relevance rating, `0.0`..=`1.0`, fed back into scoring.
    pub relevance_score: Option<f64>,
    /// ISO-8601. Accepts a bare date, which is interpreted as end-of-day UTC
    /// rather than midnight, so "the deadline is the 12th" does not silently
    /// become "the deadline was the 11th".
    pub deadline_at: Option<String>,
}

pub async fn patch_opportunity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<OpportunityPatch>,
) -> ApiResult<Json<OpportunityView>> {
    let id = OpportunityId::parse(&id)
        .map_err(|_| ApiError::not_found("opportunity", &id, state.environment))?;

    let status = parse_enum::<OpportunityStatus>("status", patch.status.as_deref())?;
    let score = match patch.relevance_score {
        Some(v) => Some(core::validate::score("opportunity", v).map_err(ApiError::from)?),
        None => None,
    };

    let deadline = match patch.deadline_at.as_deref() {
        None => None,
        Some(raw) if raw.trim().is_empty() => {
            return Err(ApiError::unprocessable(
                "deadlineAt",
                "send a date to resolve this item, or omit the field to leave it alone",
                state.environment,
            ))
        }
        Some(raw) => Some(parse_deadline(raw).map_err(ApiError::from)?),
    };

    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let previous_status = if status.is_some() {
        Some(repo.get_one(id).await.map_err(ApiError::from)?.status)
    } else {
        None
    };
    let updated = repo
        .patch(id, status, score, deadline)
        .await
        .map_err(ApiError::from)?;
    if previous_status.is_some_and(|before| before != updated.status) {
        record_activity(
            &state,
            "opportunity_status",
            &id.0.to_string(),
            format!("Opportunity moved to {}.", updated.status.as_str()),
        )
        .await;
    }

    // Projected like every other opportunity response. A client that just set a
    // deadline gets back the recomputed `days_left` instead of a row whose
    // number is missing until it refetches.
    Ok(Json(OpportunityView::from_row(
        &updated,
        &crate::view::load_lookups(&state).await,
        state.today(),
    )))
}

/// Normalises a user-supplied deadline to the wire's UTC form.
///
/// Accepts `2026-12-01`, `2026-12-01T09:00`, and full ISO-8601 with an offset.
/// A bare date becomes `23:59:59Z`: a deadline is the moment something stops
/// being possible, and midnight of the named day would exclude the whole day
/// the reader named.
fn parse_deadline(raw: &str) -> core::error::Result<String> {
    let trimmed = raw.trim();

    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Ok(core::dates::to_wire(dt.with_timezone(&chrono::Utc)));
    }

    if let Ok(d) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        // 23:59:59 rather than 00:00:00: `daysUntil` rounds, so a midnight
        // deadline on the 12th reads as "0 days" on the 12th and "-1 day" the
        // evening before, which is the wrong way round for a deadline.
        let end = d.and_hms_opt(23, 59, 59).ok_or_else(|| {
            core::error::Error::validation("opportunity", "deadlineAt", "invalid date")
        })?;
        return Ok(core::dates::to_wire(core::dates::localize(
            end,
            chrono_tz::Tz::UTC,
        )));
    }

    // `parse_from_rfc3339` on a space-separated `2026-12-01 09:00` is a common
    // enough typo in a datetime-local paste to be worth accepting.
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(trimmed, fmt) {
            return Ok(core::dates::to_wire(core::dates::localize(
                dt,
                chrono_tz::Tz::UTC,
            )));
        }
    }

    Err(core::error::Error::validation(
        "opportunity",
        "deadlineAt",
        format!("`{trimmed}` is not a date; use YYYY-MM-DD or an ISO-8601 timestamp"),
    ))
}

/// `GET /opportunities/:id/score-breakdown` (F-41).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreBreakdownBody {
    pub total: f64,
    pub components: Vec<core::scoring::ScoreComponentWire>,
}

pub async fn score_breakdown(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<ScoreBreakdownBody>> {
    let id = OpportunityId::parse(&id)
        .map_err(|_| ApiError::not_found("opportunity", &id, state.environment))?;

    let opps = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let opp = opps
        .get_one(id)
        .await
        .map_err(|_| ApiError::not_found("opportunity", id, state.environment))?;

    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    let profile = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone());
    let sources = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());

    let all_skills = skills.list().await.map_err(ApiError::from)?;
    let p = profile.get().await.map_err(ApiError::from)?;
    // A source that has since been deleted degrades to neutral trust rather than
    // failing the endpoint: the breakdown is still useful.
    let source_type = sources
        .get(opp.source_id)
        .await
        .map(|s| s.r#type)
        .unwrap_or(SourceType::Rss);

    let breakdown = core::scoring::score(
        &opp,
        Some(&p),
        &all_skills,
        &state.config.scoring,
        source_type,
        state.now(),
    );

    Ok(Json(ScoreBreakdownBody {
        total: breakdown.total_rounded(),
        components: breakdown
            .components
            .into_iter()
            .map(|c| core::scoring::ScoreComponentWire {
                name: c.name.to_string(),
                contribution: c.contribution,
                weight: c.weight,
                raw: c.raw,
                reason: c.reason,
            })
            .collect(),
    }))
}

/// `GET /needs-date` — the review queue (F-38).
pub async fn needs_date(
    State(state): State<AppState>,
    Query(q): Query<PaginationQuery>,
) -> ApiResult<Json<Page<OpportunityView>>> {
    let limit = q.page_size(state.config.page_size, 200);
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let page = repo
        .needs_date_page(limit, q.cursor.as_deref(), state.now())
        .await
        .map_err(ApiError::from)?;

    // Same projection as the live feed. This screen is where a user fixes a
    // missing date, so it is exactly the screen that must not be missing
    // `companyName`/`daysLeft` — a queue rendered with raw rows and a feed
    // rendered with projected ones is two different APIs wearing one name.
    let mut projected = crate::view::page(
        page,
        &crate::view::load_lookups(&state).await,
        state.today(),
    );
    attach_trust_summaries(&state, &mut projected).await?;
    Ok(Json(projected))
}

/// `GET /needs-date/count` — a badge count for the UI.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CountBody {
    pub count: i64,
}

pub async fn needs_date_count(State(state): State<AppState>) -> ApiResult<Json<CountBody>> {
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let count = repo.needs_date_count().await.map_err(ApiError::from)?;
    Ok(Json(CountBody { count }))
}

/// `GET /opportunities/closing-soon/count` (A2).
///
/// The count the dashboard badge needs, computed by the same predicate as
/// `closing_soon()` so the number and the list cannot disagree.
pub async fn closing_soon_count(State(state): State<AppState>) -> ApiResult<Json<CountBody>> {
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let clock = state.clock();
    let count = repo
        .closing_soon_count(clock.today(), state.config.closing_soon_days)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(CountBody { count }))
}

/// `GET /opportunities/closing-soon` (A2).
///
/// The list the count belongs to. Both call the same repository predicate, so
/// a client can fetch the badge and the list and be certain the two describe
/// the same set.
pub async fn closing_soon(
    State(state): State<AppState>,
    Query(params): Query<PaginationQuery>,
) -> ApiResult<Json<Page<OpportunityView>>> {
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let clock = state.clock();
    let today = clock.today();

    let rows = repo
        .closing_soon(today, state.config.closing_soon_days)
        .await
        .map_err(ApiError::from)?;

    let lookups = crate::view::load_lookups(&state).await;
    let limit = params.page_size(state.config.page_size, 200);
    let page: Page<Opportunity> = Page {
        items: rows.into_iter().take(limit as usize).collect(),
        next_cursor: None,
        has_more: false,
    };
    // `today` is read once and passed in, so every row on the page agrees with
    // every other row even if the request spans midnight.
    let mut projected = crate::view::page(page, &lookups, today);
    attach_trust_summaries(&state, &mut projected).await?;
    Ok(Json(projected))
}
///
/// Pagination parameters shared by the list routes.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PaginationQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl PaginationQuery {
    pub fn page_size(&self, default: u32, max: u32) -> u32 {
        core::validate::page_limit(self.limit, default, max)
    }
}

// ---------------------------------------------------------------- progress

/// `GET /progress/summary`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSummary {
    /// Was `StreakStatus`, whose `source` is an `ActivitySource` enum with no
    /// "all" variant -- which is why this handler hardcoded `Github` onto a
    /// combined number. Now `CombinedStreak`, which can say what it is.
    pub streak: crate::activity_query::CombinedStreak,
    pub totals: Vec<(String, i64)>,
    pub today: String,
}

pub async fn progress_summary(State(state): State<AppState>) -> ApiResult<Json<ProgressSummary>> {
    let snap = state.activity().read().await.map_err(ApiError::from)?;

    Ok(Json(ProgressSummary {
        // Was hardcoded to `ActivitySource::Github` while the number came from
        // `combined_streak`, i.e. every source. The dashboard was labelling a
        // combined streak as github's. Now it says what it is.
        streak: snap.combined,
        totals: snap.totals,
        today: snap.today,
    }))
}

/// `GET /progress/heatmap?range=365d` (F-51).
#[derive(Debug, Deserialize)]
pub struct HeatmapQuery {
    /// A duration suffix: `30d`, `365d`, `1y`.
    #[serde(default)]
    pub range: String,
}

pub async fn heatmap(
    State(state): State<AppState>,
    Query(q): Query<HeatmapQuery>,
) -> ApiResult<Json<place_me_db::repo_activity::Heatmap>> {
    let days = parse_range(&q.range).unwrap_or(365);
    let out = state
        .activity()
        .heatmap(days as i64)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(out))
}

/// Parses `30d` / `1y` into a day count.
///
/// An unrecognised range falls back to a year rather than erroring: a malformed
/// badge parameter should not break the dashboard.
pub fn parse_range(raw: &str) -> Option<u32> {
    let t = raw.trim().to_ascii_lowercase();
    let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len()));
    let n: u32 = num.parse().ok()?;
    match unit.trim() {
        "d" | "" => Some(n.min(3650)),
        "w" => Some((n * 7).min(3650)),
        "y" => Some(n.saturating_mul(365).min(3650)),
        _ => None,
    }
}

/// `GET /progress/streaks`
pub async fn streaks(State(state): State<AppState>) -> ApiResult<Json<Vec<StreakStatus>>> {
    // The same snapshot `/progress/summary` reads, so the combined streak on the
    // dashboard and the per-source list here cannot disagree about today or about
    // which rows are real.
    let snap = state.activity().read().await.map_err(ApiError::from)?;
    Ok(Json(snap.streaks))
}

/// `GET /progress/activity` (A5) -- the query layer's own surface.
///
/// Every other activity number is spread across `/progress/summary`,
/// `/progress/streaks` and `/progress/heatmap`, each answering a slightly
/// different question. This one returns the whole snapshot, so a client (or a
/// test) can read every number from a single response instead of inferring the
/// summary's state from three endpoints and hoping they agree.
pub async fn progress_activity(
    State(state): State<AppState>,
) -> ApiResult<Json<crate::activity_query::ActivitySnapshot>> {
    let snap = state.activity().read().await.map_err(ApiError::from)?;
    Ok(Json(snap))
}

/// `GET /progress/goals` (F-53).
pub async fn list_goals(State(state): State<AppState>) -> ApiResult<Json<Vec<Goal>>> {
    let goals = place_me_db::repo_track::SqliteGoalRepo::new(state.pool.clone());
    let activity = place_me_db::repo_activity::SqliteActivityRepo::new(state.pool.clone());
    let mut list = goals.list().await.map_err(ApiError::from)?;
    // Progress is recomputed on read so a goal never reports a stale percentage
    // after a sync.
    activity
        .refresh_goal_progress(&mut list)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(list))
}

/// `POST /progress/goals`
pub async fn create_goal(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<GoalInput>,
) -> ApiResult<(StatusCode, Json<Goal>)> {
    let goals = place_me_db::repo_track::SqliteGoalRepo::new(state.pool.clone());
    let goal = goals.create(&input).await.map_err(ApiError::from)?;
    Ok((StatusCode::CREATED, Json(goal)))
}

/// `DELETE /progress/goals/:id`
pub async fn delete_goal(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = GoalId::parse(&id).map_err(|_| ApiError::not_found("goal", &id, state.environment))?;
    let goals = place_me_db::repo_track::SqliteGoalRepo::new(state.pool.clone());
    goals.delete(id).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ skills

/// `GET /skills`
pub async fn list_skills(State(state): State<AppState>) -> ApiResult<Json<Vec<Skill>>> {
    let repo = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    Ok(Json(repo.list().await.map_err(ApiError::from)?))
}

/// `POST /skills`
pub async fn create_skill(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<SkillInput>,
) -> ApiResult<(StatusCode, Json<Skill>)> {
    let repo = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    let skill = repo.create(&input).await.map_err(ApiError::from)?;
    // A skill created straight into `done` is its first completion, so the
    // event is recorded here too — otherwise the history would depend on
    // whether the user typed the status or toggled to it.
    if skill.completed_at.is_some() {
        let recorded = place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone())
            .record_once(
                place_me_db::repo_events::SKILL_DONE,
                &skill.id.0.to_string(),
                &format!("Completed {}.", skill.name),
            )
            .await
            .map_err(ApiError::from)?;
        if recorded {
            record_activity(
                &state,
                "skill_done",
                &skill.id.0.to_string(),
                format!("Completed {}.", skill.name),
            )
            .await;
        }
    }
    Ok((StatusCode::CREATED, Json(skill)))
}

/// `PATCH /skills/:id`
pub async fn patch_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<SkillPatch>,
) -> ApiResult<Json<Skill>> {
    let id =
        SkillId::parse(&id).map_err(|_| ApiError::not_found("skill", &id, state.environment))?;

    let repo = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    let mut skill = core::traits::SkillRepo::get(&repo, id)
        .await
        .map_err(ApiError::from)?;

    if let Some(n) = patch.name.as_deref() {
        skill.name = core::validate::required("skill", "name", n).map_err(ApiError::from)?;
    }
    if let Some(c) = patch.category.as_deref() {
        skill.category = c.trim().to_string();
    }
    // Rules 1 and 2: the first transition to done stamps `completed_at` and
    // records one completion; re-saving a done skill never moves the date;
    // un-marking clears both and records the undo. The rule itself is a pure
    // function in `core::learning_rules`, tested without a database.
    let previous_status = skill.status;
    if let Some(s) = patch.status {
        skill.status = s;
        let transition = place_me_core::learning_rules::skill_transition(
            previous_status,
            s,
            skill.completed_at.as_deref(),
            &place_me_core::dates::to_wire(state.now()),
        );
        if transition.completed_at.is_some() {
            skill.completed_at = transition.completed_at;
        } else if previous_status != s && previous_status == place_me_core::enums::SkillStatus::Done
        {
            // Leaving done clears the stamp.
            skill.completed_at = None;
        }
        let events = place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone());
        match transition.event {
            Some(place_me_core::learning_rules::SkillEvent::Done) => {
                let recorded = events
                    .record_once(
                        place_me_db::repo_events::SKILL_DONE,
                        &skill.id.0.to_string(),
                        &format!("Completed {}.", skill.name),
                    )
                    .await
                    .map_err(ApiError::from)?;
                if recorded {
                    record_activity(
                        &state,
                        "skill_done",
                        &skill.id.0.to_string(),
                        format!("Completed {}.", skill.name),
                    )
                    .await;
                }
            }
            Some(place_me_core::learning_rules::SkillEvent::Undone) => {
                events
                    .clear(
                        place_me_db::repo_events::SKILL_DONE,
                        &skill.id.0.to_string(),
                        place_me_db::repo_events::SKILL_UNDONE,
                        &format!("Un-marked {}.", skill.name),
                    )
                    .await
                    .map_err(ApiError::from)?;
            }
            None => {}
        }
    }
    if let Some(l) = patch.level {
        skill.level = core::validate::skill_level("skill", l).map_err(ApiError::from)?;
    }
    // Nested options: `None` leaves the field alone, `Some(None)` clears it.
    if let Some(t) = patch.target_date {
        skill.target_date = t;
    }
    if let Some(n) = patch.notes {
        skill.notes = n;
    }

    core::traits::SkillRepo::upsert(&repo, &skill)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(skill))
}

/// `DELETE /skills/:id`
pub async fn delete_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id =
        SkillId::parse(&id).map_err(|_| ApiError::not_found("skill", &id, state.environment))?;
    let repo = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    core::traits::SkillRepo::delete(&repo, id)
        .await
        .map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /skills/gap?limit=` (F-45).
#[derive(Debug, Deserialize)]
pub struct GapQuery {
    pub limit: Option<u32>,
}

pub async fn skill_gap(
    State(state): State<AppState>,
    Query(q): Query<GapQuery>,
) -> ApiResult<Json<Vec<place_me_db::repo_learning::SkillGap>>> {
    let limit = core::validate::page_limit(q.limit, 20, 200);

    let opps = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let live = opps.live(state.now(), 500).await.map_err(ApiError::from)?;
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());

    Ok(Json(
        skills
            .gap_analysis(&live, limit as usize)
            .await
            .map_err(ApiError::from)?,
    ))
}

/// `GET /skills/next` — the "what do I do next" panel (F-49).
pub async fn next_learning_task(State(state): State<AppState>) -> ApiResult<Json<Option<Skill>>> {
    let repo = place_me_db::repo_learning::SqliteSkillRepo::new(state.pool.clone());
    Ok(Json(
        repo.next_learning_task().await.map_err(ApiError::from)?,
    ))
}

/// `GET /skills/suggestions` — candidates from the repo cache (F-46).
pub async fn skill_suggestions(State(state): State<AppState>) -> ApiResult<Json<Vec<String>>> {
    let activity = place_me_db::repo_activity::SqliteActivityRepo::new(state.pool.clone());
    let repos = activity.list_repos().await.map_err(ApiError::from)?;
    Ok(Json(
        place_me_db::repo_learning::SqliteSkillRepo::suggestions_from_repos(&repos),
    ))
}

// -------------------------------------------------------------- resources

/// `GET /resources`
pub async fn list_resources(State(state): State<AppState>) -> ApiResult<Json<Vec<Resource>>> {
    let repo = place_me_db::repo_learning::SqliteResourceRepo::new(state.pool.clone());
    Ok(Json(repo.list().await.map_err(ApiError::from)?))
}

/// `POST /resources`
pub async fn create_resource(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<ResourceInput>,
) -> ApiResult<(StatusCode, Json<Resource>)> {
    let repo = place_me_db::repo_learning::SqliteResourceRepo::new(state.pool.clone());
    let r = repo.create(&input).await.map_err(ApiError::from)?;
    record_activity(
        &state,
        "resource_saved",
        &r.id.0.to_string(),
        format!("Saved learning resource {}.", r.title),
    )
    .await;
    Ok((StatusCode::CREATED, Json(r)))
}

/// `PATCH /resources/:id`
pub async fn patch_resource(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<ResourcePatch>,
) -> ApiResult<Json<Resource>> {
    let id = ResourceId::parse(&id)
        .map_err(|_| ApiError::not_found("resource", &id, state.environment))?;
    let repo = place_me_db::repo_learning::SqliteResourceRepo::new(state.pool.clone());
    let mut r = repo.get(id).await.map_err(ApiError::from)?;
    let previous_status = r.status;

    if let Some(t) = patch.title.as_deref() {
        r.title = core::validate::required("resource", "title", t).map_err(ApiError::from)?;
    }
    if let Some(s) = patch.status {
        r.status = s;
    }
    if let Some(t) = patch.r#type {
        r.r#type = t;
    }
    if let Some(d) = patch.description {
        r.description = d;
    }
    // Union rather than replace: a caller adding one tag should not silently drop
    // the ones already there.
    if let Some(tags) = &patch.skill_tags {
        r.skill_tags = core::dedupe::union(&r.skill_tags, tags);
    }

    repo.update(&r).await.map_err(ApiError::from)?;
    if previous_status != r.status && r.status == ResourceStatus::Done {
        record_activity(
            &state,
            "resource_done",
            &r.id.0.to_string(),
            format!("Finished learning resource {}.", r.title),
        )
        .await;
    }
    Ok(Json(r))
}

/// `DELETE /resources/:id`
pub async fn delete_resource(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = ResourceId::parse(&id)
        .map_err(|_| ApiError::not_found("resource", &id, state.environment))?;
    let repo = place_me_db::repo_learning::SqliteResourceRepo::new(state.pool.clone());
    repo.delete(id).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- reminders

/// `GET /reminders`
pub async fn list_reminders(
    State(state): State<AppState>,
    Query(q): Query<ReminderQuery>,
) -> ApiResult<Json<Vec<Reminder>>> {
    let repo = place_me_db::repo_ops::SqliteReminderRepo::new(state.pool.clone());
    Ok(Json(
        repo.list(q.include_terminal.unwrap_or(false))
            .await
            .map_err(ApiError::from)?,
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct ReminderQuery {
    /// Include `sent`, `failed` and `cancelled` rows.
    pub include_terminal: Option<bool>,
}

/// `POST /reminders`
pub async fn create_reminder(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<ReminderInput>,
) -> ApiResult<(StatusCode, Json<Reminder>)> {
    // The due date is validated here rather than at send time: a reminder that can
    // never parse is one the user silently never receives.
    input.due_at.parse::<core::dates::Instant>().map_err(|_| {
        ApiError::from(Error::validation(
            "reminder",
            "dueAt",
            "must be an ISO-8601 instant",
        ))
    })?;

    let repo = place_me_db::repo_ops::SqliteReminderRepo::new(state.pool.clone());
    let (r, created) = repo
        .create_idempotent(&input.into_reminder())
        .await
        .map_err(ApiError::from)?;
    // A duplicate dedupe key is a 200, not a 409: the generator re-runs after a
    // restart and the second call is the expected case, not a conflict.
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(r),
    ))
}

/// `PATCH /reminders/:id`
#[derive(Debug, Default, Deserialize)]
pub struct ReminderPatch {
    pub due_at: Option<String>,
    pub channel: Option<String>,
    pub status: Option<String>,
}

pub async fn patch_reminder(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<ReminderPatch>,
) -> ApiResult<Json<Reminder>> {
    let id = ReminderId::parse(&id)
        .map_err(|_| ApiError::not_found("reminder", &id, state.environment))?;

    let repo = place_me_db::repo_ops::SqliteReminderRepo::new(state.pool.clone());
    let mut r = repo.get(id).await.map_err(ApiError::from)?;

    if let Some(d) = patch.due_at {
        r.due_at = d;
    }
    if let Some(c) = parse_enum::<Channel>("channel", patch.channel.as_deref())? {
        r.channel = c;
    }
    if let Some(s) = parse_enum::<ReminderStatus>("status", patch.status.as_deref())? {
        r.status = s;
    }

    repo.update(&r).await.map_err(ApiError::from)?;
    Ok(Json(r))
}

/// `DELETE /reminders/:id`
pub async fn delete_reminder(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = ReminderId::parse(&id)
        .map_err(|_| ApiError::not_found("reminder", &id, state.environment))?;
    let repo = place_me_db::repo_ops::SqliteReminderRepo::new(state.pool.clone());
    if repo.delete(id).await.map_err(ApiError::from)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("reminder", id, state.environment))
    }
}

// ------------------------------------------------------------------ digest

/// `GET /digest?kind=daily|weekly` (F-57, F-58).
#[derive(Debug, Default, Deserialize)]
pub struct DigestQuery {
    pub kind: Option<String>,
}

/// A digest as the frontend consumes it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestBody {
    pub kind: String,
    pub title: String,
    pub items: Vec<DigestItemBody>,
    pub generated_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestItemBody {
    pub label: String,
    pub url: String,
    pub detail: Option<String>,
}

/// Builds a digest from live data.
///
/// Read-only: it previews exactly what a send would contain without recording a
/// delivery, so the UI can show the user what they are about to receive.
pub async fn digest(
    State(state): State<AppState>,
    Query(q): Query<DigestQuery>,
) -> ApiResult<Json<DigestBody>> {
    let kind = q.kind.as_deref().unwrap_or("daily");
    Ok(Json(build_digest(&state, kind).await?))
}

/// The one place a digest is assembled.
///
/// Both the preview endpoint and the background sender call this, so what a
/// reader sees on the page is what actually goes out.
pub(crate) async fn build_digest(state: &AppState, kind: &str) -> ApiResult<DigestBody> {
    let opps = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());

    let today = state.today();
    let closing = opps
        .closing_soon(today, state.config.closing_soon_days)
        .await
        .map_err(ApiError::from)?;
    let live = opps.live(state.now(), 50).await.map_err(ApiError::from)?;
    // Through the same layer as the dashboard (A5): a digest that leads with a
    // 21-day streak built from seed rows is the exact bug this fixes, in the one
    // place it would be embarrassing.
    let snap = state.activity().read().await.map_err(ApiError::from)?;
    let streak = snap.combined;

    let to_item = |o: &Opportunity| DigestItemBody {
        label: format!("{} — {}", o.title, o.organizer),
        url: o.url.clone(),
        detail: o.deadline_at.as_deref().map(str::to_string),
    };

    let (title, items) = match kind {
        "weekly" => (
            "Place Me — weekly review".to_string(),
            live.iter().take(20).map(to_item).collect::<Vec<_>>(),
        ),
        "daily" => (
            "Place Me — daily digest".to_string(),
            closing.iter().map(to_item).collect::<Vec<_>>(),
        ),
        other => {
            return Err(ApiError::from(Error::validation(
                "query",
                "kind",
                format!("`{other}` is not `daily` or `weekly`"),
            )))
        }
    };

    // The streak leads the digest: it is the one number the user opens the app to
    // see, so it comes first rather than being buried in the body text.
    let mut items = items;
    if streak.current > 0 {
        items.insert(
            0,
            DigestItemBody {
                label: format!("{} day streak", streak.current),
                url: String::new(),
                detail: Some(format!("longest {}", streak.longest)),
            },
        );
    }

    Ok(DigestBody {
        kind: kind.to_string(),
        title,
        items,
        generated_at: core::dates::to_wire(state.now()),
    })
}

// ------------------------------------------------------------------ sources

/// `GET /sources` — the source list with health (F-34).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceBody {
    #[serde(flatten)]
    pub source: Source,
    /// Whether a connector exists for this source type.
    pub has_connector: bool,
}

pub async fn list_sources(State(state): State<AppState>) -> ApiResult<Json<Vec<SourceBody>>> {
    let repo = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    let sources = repo.list().await.map_err(ApiError::from)?;
    Ok(Json(
        sources
            .into_iter()
            .map(|source| SourceBody {
                has_connector: place_me_connectors::is_implemented(source.r#type),
                source,
            })
            .collect(),
    ))
}

/// `PATCH /sources/:id` (F-34).
pub async fn patch_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<SourcePatch>,
) -> ApiResult<Json<Source>> {
    let id =
        SourceId::parse(&id).map_err(|_| ApiError::not_found("source", &id, state.environment))?;
    let repo = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    Ok(Json(repo.patch(id, &patch).await.map_err(ApiError::from)?))
}

/// `DELETE /sources/:id` — remove a connector source entirely.
///
/// Disable (PATCH enabled=false) stops fetching; delete removes the row
/// so a source the user no longer wants stops cluttering Settings and
/// the sync-all set. Opportunities already fetched keep their
/// `source_id` text; only the source row goes.
pub async fn delete_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let id =
        SourceId::parse(&id).map_err(|_| ApiError::not_found("source", &id, state.environment))?;
    let repo = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    repo.delete(id).await.map_err(ApiError::from)?;
    Ok(Json(
        serde_json::json!({ "deleted": true, "id": id.0.to_string() }),
    ))
}

/// `POST /sources/:id/sync` — enqueues a run without waiting for it (F-16).
pub async fn sync_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<SyncAccepted>)> {
    let id =
        SourceId::parse(&id).map_err(|_| ApiError::not_found("source", &id, state.environment))?;

    let sources = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    // A 404 here is reported as such rather than enqueueing a job for a source that
    // does not exist.
    sources.get(id).await.map_err(ApiError::from)?;

    let jobs = place_me_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
    // Keyed by source: clicking "sync" twice returns the same pending job rather
    // than queueing the same work twice. The user gets one job id and one result.
    let job_id = jobs
        .enqueue_at_for(
            JobKind::Sync,
            serde_json::to_value(place_me_jobs::JobPayload::manual(Some(id)))
                .unwrap_or(serde_json::Value::Null),
            state.now(),
            id.0.to_string(),
        )
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SyncAccepted {
            job_id: job_id.0.to_string(),
        }),
    ))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAccepted {
    pub job_id: String,
}

// ------------------------------------------------------------------- profile

/// `GET /profile`
pub async fn get_profile(State(state): State<AppState>) -> ApiResult<Json<Profile>> {
    let repo = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone());
    Ok(Json(repo.get().await.map_err(ApiError::from)?))
}

/// `PATCH /profile`
pub async fn patch_profile(
    State(state): State<AppState>,
    crate::error::ValidJson(patch): crate::error::ValidJson<ProfilePatch>,
) -> ApiResult<Json<Profile>> {
    let repo = place_me_db::repo_learning::SqliteProfileRepo::new(state.pool.clone());
    Ok(Json(repo.patch(&patch).await.map_err(ApiError::from)?))
}

// ------------------------------------------------------------- preferences

/// `GET /preferences` (F5).
///
/// Returns the documented defaults on a fresh install rather than 404: B renders
/// a Settings page on first load, and an empty state is the correct answer for
/// "you have not set anything yet".
///
/// # `today` and `now` ride along
///
/// The frontend used to ship a pinned reference date in its own bundle, so the
/// header could print one date next to a live UTC clock reading another. "Today"
/// is a server question -- it depends on the profile timezone, which the server
/// owns and the browser does not -- so it is answered here, once, by the same
/// [`ReferenceClock`] every `days_left` in the feed already uses. Two answers to
/// "what day is it" is exactly the drift the clock module was written to stop.
///
/// These two keys are a reading, not stored state: they are absent from the
/// `Preferences` row and `PUT` ignores them, so they cannot be pinned by a
/// client or replayed from a save.
/// The `GET /preferences` body: the stored preferences, plus the server's
/// reading of the clock.
///
/// `#[serde(flatten)]` rather than building a `serde_json::Value` and writing
/// keys into it. Flattening is checked by the compiler and cannot fail at
/// runtime, whereas the map version needed an error path for a conversion that
/// cannot actually fail -- and an error path that is never taken is one nobody
/// tests. The stored preferences stay exactly as they were; these three keys are
/// additional.
#[derive(serde::Serialize)]
pub struct PreferencesWithClock {
    #[serde(flatten)]
    prefs: Preferences,
    /// The user's local date, `YYYY-MM-DD`, in the profile timezone.
    today: String,
    /// The same instant as an RFC3339 timestamp in the profile timezone.
    now: String,
    /// The IANA zone the two above were computed in, so a reader can tell which
    /// "today" this is rather than assuming UTC.
    timezone: String,
}

pub async fn get_preferences(
    State(state): State<AppState>,
) -> ApiResult<Json<PreferencesWithClock>> {
    let repo = place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone());
    let prefs = repo.get().await.map_err(ApiError::from)?;

    let clock = state.clock();
    Ok(Json(PreferencesWithClock {
        prefs,
        today: clock.today().to_string(),
        now: clock.now().with_timezone(&clock.timezone()).to_rfc3339(),
        timezone: clock.timezone().to_string(),
    }))
}

/// `PUT /preferences` (F5).
///
/// Read-modify-write on the server: a partial body updates only the keys it
/// names, and the response is the full stored object so the client never has to
/// merge a delta itself.
///
/// Validation failures come back as `DbError::Validation`, which already maps
/// to a 422 naming the offending field. An earlier version of this handler
/// formatted a message string and re-parsed it here, which silently turned every
/// rejection into a 502 -- the error was well-formed and the client had no way to
/// tell a bad request from an outage.
pub async fn put_preferences(
    State(state): State<AppState>,
    crate::error::ValidJson(patch): crate::error::ValidJson<PreferencesPatch>,
) -> ApiResult<Json<Preferences>> {
    let repo = place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone());
    Ok(Json(repo.update(&patch).await.map_err(ApiError::from)?))
}

// ------------------------------------------------------------------- verify

/// `GET /verify` — the PRD's self-check endpoint (F-67).
///
/// The report type and the checks themselves live in `place_me_db::verify` so
/// this endpoint and `place-me verify` cannot drift apart.
pub use place_me_db::verify::{VerifyCounts, VerifyReport};

/// `GET /verify` (F-68).
///
/// Delegates to `place_me_db::verify` so the endpoint and `place-me verify`
/// cannot disagree. Two implementations of "is this database healthy" would
/// eventually drift, and the CLI is what a user runs when the endpoint is not
/// reachable.
pub async fn verify(State(state): State<AppState>) -> ApiResult<Json<VerifyReport>> {
    Ok(Json(
        place_me_db::verify::verify(&state.pool, state.now()).await,
    ))
}

/// What the Settings → Phone access card shows: whether remote mode is on,
/// the exact origin a phone should open, and whether auth is configured.
///
/// `publicOrigin` is config, not a guess from request headers — behind
/// Tailscale Serve the `Host` is the public name, but deriving the origin
/// from it would let a spoofed Host claim any origin. `null` means this
/// install is loopback-only (local use), which is the default and safe state.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAccess {
    pub enabled: bool,
    pub public_origin: Option<String>,
    pub authenticated_required: bool,
    /// Detected wizard steps (installed/signed-in/published/ports). Additive:
    /// older clients ignore it, the Settings wizard keys off it.
    pub steps: crate::phone_setup::PhoneSteps,
}

pub async fn remote_access(State(state): State<AppState>) -> ApiResult<Json<RemoteAccess>> {
    // Enabled follows the *effective* origin (boot config or wizard live
    // override), so publish/unpublish flip it without a restart.
    let origin = state.effective_public_origin();
    let steps = crate::phone_setup::probe(&state).await;
    Ok(Json(RemoteAccess {
        enabled: origin.is_some(),
        public_origin: origin,
        authenticated_required: steps.password,
        steps,
    }))
}

// ------------------------------------------------------------------ metrics

/// `GET /metrics` (F-69).
///
/// Prometheus text format rather than JSON: that is what a scraper expects, and
/// emitting JSON here would mean every deployment writes a converter.
pub async fn metrics(State(state): State<AppState>) -> ApiResult<Response> {
    let opps = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let jobs = place_me_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
    let sources = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());

    let total = opps.total().await.unwrap_or(0);
    let live = opps
        .live(state.now(), 10_000)
        .await
        .map(|v| v.len())
        .unwrap_or(0);
    let needs_date = opps.needs_date_count().await.unwrap_or(0);
    let depth = jobs.depth().await.unwrap_or(0);

    let mut out = String::new();
    out.push_str("# HELP place_me_opportunities_total Total stored opportunities.\n");
    out.push_str("# TYPE place_me_opportunities_total gauge\n");
    out.push_str(&format!("place_me_opportunities_total {total}\n"));

    out.push_str("# HELP place_me_opportunities_live Opportunities in the live feed.\n");
    out.push_str("# TYPE place_me_opportunities_live gauge\n");
    out.push_str(&format!("place_me_opportunities_live {live}\n"));

    out.push_str("# HELP place_me_needs_date_total Items awaiting a date.\n");
    out.push_str("# TYPE place_me_needs_date_total gauge\n");
    out.push_str(&format!("place_me_needs_date_total {needs_date}\n"));

    out.push_str("# HELP place_me_job_queue_depth Jobs waiting to run.\n");
    out.push_str("# TYPE place_me_job_queue_depth gauge\n");
    out.push_str(&format!("place_me_job_queue_depth {depth}\n"));

    for (name, h) in sources.health().await.unwrap_or_default() {
        let label = h.as_str();
        out.push_str("# HELP place_me_source_health Source health by name.\n");
        out.push_str("# TYPE place_me_source_health gauge\n");
        out.push_str(&format!(
            "place_me_source_health{{source=\"{name}\",health=\"{label}\"}} 1\n"
        ));
    }

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        out,
    )
        .into_response())
}

// ------------------------------------------------------------- applications

/// `GET /applications`
pub async fn list_applications(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<crate::view::ApplicationView>>> {
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    let rows = repo.list().await.map_err(ApiError::from)?;
    // A4: same projection as opportunities, so an application carries a resolved
    // `company_name` rather than only the free text the user typed.
    Ok(Json(crate::view::applications(
        &rows,
        &crate::view::load_lookups(&state).await,
    )))
}

/// `POST /applications`
pub async fn create_application(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<ApplicationInput>,
) -> ApiResult<(StatusCode, Json<crate::view::ApplicationView>)> {
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    let (app, created) = repo.create(&input).await.map_err(ApiError::from)?;
    if created {
        record_activity(
            &state,
            "application_created",
            &app.id.0.to_string(),
            format!("Started tracking {} at {}.", app.role, app.company),
        )
        .await;
    }
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        // Projected on the way out, so a client that just created an entry gets
        // back a resolved company name instead of having to refetch to get one.
        Json(crate::view::ApplicationView::from_row(
            &app,
            &crate::view::load_lookups(&state).await,
        )),
    ))
}

/// `PATCH /applications/:id`
pub async fn patch_application(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<ApplicationPatch>,
) -> ApiResult<Json<crate::view::ApplicationView>> {
    let id = ApplicationId::parse(&id)
        .map_err(|_| ApiError::not_found("application", &id, state.environment))?;
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    let previous_status = if patch.status.is_some() {
        Some(repo.get(id).await.map_err(ApiError::from)?.status)
    } else {
        None
    };
    let app = repo.patch(id, &patch).await.map_err(ApiError::from)?;
    if previous_status.is_some_and(|before| before != app.status) {
        record_activity(
            &state,
            "application_status",
            &id.0.to_string(),
            format!(
                "{} at {} moved to {}.",
                app.role,
                app.company,
                app.status.as_str()
            ),
        )
        .await;
    }
    Ok(Json(crate::view::ApplicationView::from_row(
        &app,
        &crate::view::load_lookups(&state).await,
    )))
}

/// `DELETE /applications/:id`
pub async fn delete_application(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let id = ApplicationId::parse(&id)
        .map_err(|_| ApiError::not_found("application", &id, state.environment))?;
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    repo.delete(id).await.map_err(ApiError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// One row of an application's timeline. The event table already records every
/// status move; this projection adds the reader's own touchpoints without a
/// second history table that could disagree with it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationHistoryEntry {
    pub id: String,
    pub kind: String,
    pub summary: String,
    pub happened_at: String,
}

/// `GET /applications/:id/history`
pub async fn application_history(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<ApplicationHistoryEntry>>> {
    let id = ApplicationId::parse(&id)
        .map_err(|_| ApiError::not_found("application", &id, state.environment))?;
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    // A deleted row can still have events, but its page is gone. Opening the
    // history for it would be a 404 disguised as an empty timeline.
    repo.get(id).await.map_err(ApiError::from)?;
    let events = place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone())
        .list_for(&id.0.to_string(), 200)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        events
            .into_iter()
            .map(|event| ApplicationHistoryEntry {
                id: event.id,
                kind: event.kind,
                summary: event.summary,
                happened_at: event.happened_at,
            })
            .collect(),
    ))
}

/// The reader's own note on the timeline, e.g. "Recruiter call, 20 minutes".
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchpointInput {
    pub note: String,
}

/// `POST /applications/:id/history`
pub async fn log_application_touchpoint(
    State(state): State<AppState>,
    Path(id): Path<String>,
    crate::error::ValidJson(input): crate::error::ValidJson<TouchpointInput>,
) -> ApiResult<StatusCode> {
    let id = ApplicationId::parse(&id)
        .map_err(|_| ApiError::not_found("application", &id, state.environment))?;
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(state.pool.clone());
    repo.get(id).await.map_err(ApiError::from)?;

    let note = input.note.trim();
    let length = note.chars().count();
    if length == 0 {
        return Err(ApiError::unprocessable(
            "note",
            "a touchpoint cannot be empty",
            state.environment,
        ));
    }
    if length > 500 {
        return Err(ApiError::unprocessable(
            "note",
            "a touchpoint is limited to 500 characters",
            state.environment,
        ));
    }

    place_me_db::repo_events::SqliteEventRepo::new(state.pool.clone())
        .record(
            place_me_db::repo_events::APPLICATION_NOTE,
            Some(&id.0.to_string()),
            note,
        )
        .await
        .map_err(ApiError::from)?;
    record_activity(
        &state,
        "application_touchpoint",
        &format!("{}:{}", id.0, input.note.trim()),
        format!("Logged a touchpoint: {note}"),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

use axum::response::{IntoResponse, Response};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parsing_handles_the_units_the_ui_sends() {
        assert_eq!(parse_range("30d"), Some(30));
        assert_eq!(parse_range("365d"), Some(365));
        assert_eq!(parse_range("1y"), Some(365));
        assert_eq!(parse_range("4w"), Some(28));
        // A bare number is read as days, so `?range=30` works.
        assert_eq!(parse_range("30"), Some(30));
        // An absent or empty range is "no range given", which the caller turns into
        // the default rather than into zero days.
        assert_eq!(parse_range(""), None);
    }

    #[test]
    fn an_absurd_range_is_capped() {
        // Without a cap, `?range=100000y` builds a ten-million-row heatmap.
        assert_eq!(parse_range("99999d"), Some(3650));
        assert_eq!(parse_range("99y"), Some(3650));
    }

    #[test]
    fn a_bad_range_is_none_so_the_caller_falls_back() {
        assert_eq!(parse_range("abc"), None);
        assert_eq!(parse_range("30x"), None);
        assert_eq!(parse_range("-5d"), None);
    }

    #[test]
    fn page_size_is_clamped() {
        let q = OpportunityQuery {
            limit: Some(100_000),
            ..Default::default()
        };
        assert_eq!(q.page_size(50, 200), 200);

        let q = OpportunityQuery {
            limit: Some(10),
            ..Default::default()
        };
        assert_eq!(q.page_size(50, 200), 10);

        let q = OpportunityQuery::default();
        assert_eq!(q.page_size(50, 200), 50);

        // `limit=0` is a client bug. Returning the default silently would hand back
        // 50 rows to a caller that asked for none.
        let q = OpportunityQuery {
            limit: Some(0),
            ..Default::default()
        };
        assert_eq!(q.page_size(50, 200), 50);
    }

    #[test]
    fn a_blank_query_value_reads_as_absent() {
        let q = OpportunityQuery {
            r#type: Some(String::new()),
            search: Some("   ".into()),
            source_id: Some(String::new()),
            ..Default::default()
        };
        let f = q.to_filter().expect("filter");
        assert!(f.r#type.is_none());
        assert!(
            f.search.is_none(),
            "a blank search is not a search for nothing"
        );
        assert!(f.source_id.is_none());
    }

    #[test]
    fn an_unknown_enum_value_is_a_named_validation_error() {
        let q = OpportunityQuery {
            r#type: Some("internshipp".into()),
            ..Default::default()
        };
        let api = q.to_filter().expect_err("should reject a typo");
        assert_eq!(api.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(api.code(), "validation_failed");

        // The message names the offending value, so a client can show it verbatim.
        let body = crate::error::ErrorBody::from_error(
            &Error::validation("query", "type", "`internshipp` is not a recognised value"),
            core::config::Environment::Development,
            "r",
        );
        assert_eq!(body.field.as_deref(), Some("type"));
        assert!(body.message.contains("internshipp"), "{}", body.message);
    }

    #[test]
    fn a_malformed_id_is_a_named_validation_error() {
        let q = OpportunityQuery {
            source_id: Some("not-a-uuid".into()),
            ..Default::default()
        };
        assert!(q.to_filter().is_err());
    }

    #[test]
    fn valid_enum_values_are_accepted() {
        let q = OpportunityQuery {
            r#type: Some("internship".into()),
            status: Some("active".into()),
            remote_only: Some(true),
            include_needs_date: Some(false),
            verified: Some("unverified".into()),
            ..Default::default()
        };
        let f = q.to_filter().expect("filter");
        assert_eq!(f.r#type, Some(OpportunityType::Internship));
        assert_eq!(f.status, Some(OpportunityStatus::Active));
        assert_eq!(f.remote_only, Some(true));
        assert_eq!(f.include_needs_date, Some(false));
    }
}

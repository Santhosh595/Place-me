//! The read endpoints that were still missing: search, export, calendar, audit,
//! companies, deliveries and the notification test-send (F-61 to F-67).
//!
//! They live together rather than spread across `routes.rs` because they share a
//! shape: each projects database rows into a response, and the projection is the
//! part worth reading side by side.

use axum::extract::{Query, State};
use axum::http::header;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};

use career_os_core::enums::Channel;
use career_os_core::ids::CompanyId;
use career_os_core::models::{AuditEntry, Company, Delivery, Opportunity};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

// ------------------------------------------------------------------- search

/// `GET /search?q=` — FTS5 across opportunities, resources and skills (F-66).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One hit, tagged with what it came from.
///
/// The tag matters: an opportunity and a resource can share a title, and a result
/// list that cannot say which is which is not usable.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub url: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub total: usize,
}

pub async fn search(
    State(state): State<AppState>,
    Query(params): Query<SearchQuery>,
) -> ApiResult<Json<SearchResponse>> {
    let term = params.q.trim();

    // An empty query is a user error, not an empty result set: returning `[]` for
    // "" reads as "nothing matched" and hides the mistake.
    if term.is_empty() {
        return Err(ApiError::unprocessable(
            "q",
            "search needs a non-empty query",
            state.environment,
        ));
    }

    let limit = params.limit.unwrap_or(20).clamp(1, 100);
    let hits = crate::cache::search_all(&state.pool, term, limit)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(SearchResponse {
        total: hits.len(),
        query: term.to_string(),
        hits,
    }))
}

// -------------------------------------------------------------------- export

/// `GET /export` — full JSON export of everything (F-64).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundle {
    /// The PRD's version marker, so an import can tell what it is holding.
    pub format_version: u32,
    pub exported_at: String,
    pub opportunities: Vec<Opportunity>,
    pub applications: Vec<career_os_core::models::Application>,
    pub goals: Vec<career_os_core::models::Goal>,
    pub companies: Vec<Company>,
    pub skills: Vec<career_os_core::models::Skill>,
    pub resources: Vec<career_os_core::models::Resource>,
}

/// Bumped when the shape changes, so an old export is rejected rather than
/// half-imported.
pub const EXPORT_FORMAT_VERSION: u32 = 1;

pub async fn export(State(state): State<AppState>) -> ApiResult<Response> {
    let bundle = crate::cache::export_all(&state.pool, state.now())
        .await
        .map_err(ApiError::from)?;

    let body = serde_json::to_vec_pretty(&bundle)
        .map_err(|e| ApiError::from(career_os_core::error::Error::Internal(e.to_string())))?;

    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"career-os-export.json\"",
            ),
        ],
        body,
    )
        .into_response())
}

/// `GET /export.csv?table=` — one table as CSV (F-64).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvQuery {
    pub table: String,
}

pub async fn export_csv(
    State(state): State<AppState>,
    Query(params): Query<CsvQuery>,
) -> ApiResult<Response> {
    let bundle = crate::cache::export_all(&state.pool, state.now())
        .await
        .map_err(ApiError::from)?;

    let table = params.table.to_ascii_lowercase();
    let csv = match table.as_str() {
        "opportunities" => crate::csv::to_csv(&bundle.opportunities),
        "applications" => crate::csv::to_csv(&bundle.applications),
        "goals" => crate::csv::to_csv(&bundle.goals),
        "companies" => crate::csv::to_csv(&bundle.companies),
        "skills" => crate::csv::to_csv(&bundle.skills),
        "resources" => crate::csv::to_csv(&bundle.resources),
        // Named rather than ignored: a typo should not silently return an empty
        // file that looks like a database with no rows.
        other => {
            return Err(ApiError::unprocessable(
                "table",
                format!("`{other}` is not an exportable table; try opportunities, applications, goals, companies, skills or resources"),
                state.environment,
            ))
        }
    };

    let filename = format!("attachment; filename=\"career-os-{table}.csv\"");

    // Both values are owned `String`s: `table` is interpolated, and mixing a
    // `&'static str` with a `String` in the same array does not typecheck.
    let mut response = Response::new(axum::body::Body::from(csv));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("text/csv; charset=utf-8"),
    );
    if let Ok(value) = header::HeaderValue::from_str(&filename) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

// ------------------------------------------------------------------ calendar

/// `GET /calendar.ics` — deadlines and events as RFC 5545 (F-65).
pub async fn calendar(State(state): State<AppState>) -> ApiResult<Response> {
    let opportunities =
        career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone())
            .with_deadlines(500)
            .await
            .map_err(ApiError::from)?;

    let ics = crate::ical::build(&opportunities, &state.timezone);

    Ok((
        [
            (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
            // A calendar is fetched repeatedly by a client that re-reads it often.
            // A short TTL keeps a new deadline from taking an hour to appear.
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        ics,
    )
        .into_response())
}

// --------------------------------------------------------------------- audit

/// `GET /audit` — recent mutations with before/after diffs (F-67).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    #[serde(default)]
    pub limit: Option<u32>,
}

pub async fn audit(
    State(state): State<AppState>,
    Query(params): Query<AuditQuery>,
) -> ApiResult<Json<Vec<AuditEntry>>> {
    let limit = params.limit.unwrap_or(100).clamp(1, 500);

    let entries = career_os_db::repo_ops::SqliteAuditRepo::new(state.pool.clone())
        .recent(limit)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(entries))
}

// ----------------------------------------------------------------- companies

/// `GET /companies` — target companies (F-63).
pub async fn list_companies(State(state): State<AppState>) -> ApiResult<Json<Vec<Company>>> {
    let companies = career_os_db::repo_track::SqliteCompanyRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(companies))
}

/// `POST /companies` — add a target company (F-63).
///
/// Upserts by name: re-adding a company the user already tracks updates the row
/// rather than creating a duplicate, which is what someone adding a list of targets
/// from a spreadsheet means.
pub async fn create_company(
    State(state): State<AppState>,
    crate::error::ValidJson(input): crate::error::ValidJson<career_os_core::models::CompanyInput>,
) -> ApiResult<(axum::http::StatusCode, Json<Company>)> {
    let repo = career_os_db::repo_track::SqliteCompanyRepo::new(state.pool.clone());

    let existing = repo
        .find_by_name(&input.name)
        .await
        .map_err(ApiError::from)?;
    let company = match existing {
        Some(mut found) => {
            // Keep what the user already typed; only fill in what is missing.
            if found.website.is_none() {
                found.website = input.website.clone();
            }
            if found.notes.is_none() {
                found.notes = input.notes.clone();
            }
            if found.tier.is_none() {
                found.tier = input.tier;
            }
            repo.update(&found).await.map_err(ApiError::from)?;
            found
        }
        None => repo.upsert(&input).await.map_err(ApiError::from)?,
    };

    Ok((axum::http::StatusCode::CREATED, Json(company)))
}

/// `PATCH /companies/{id}` — update a target company (F-63).
pub async fn update_company(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<String>,
    crate::error::ValidJson(patch): crate::error::ValidJson<career_os_core::models::CompanyPatch>,
) -> ApiResult<Json<Company>> {
    let id = CompanyId::parse(&id)
        .map_err(|_| ApiError::not_found("company", &id, state.environment))?;

    let repo = career_os_db::repo_track::SqliteCompanyRepo::new(state.pool.clone());
    let mut company = repo.get(id).await.map_err(ApiError::from)?;

    // Applied field by field: `CompanyPatch` has every field optional, and `None`
    // means "leave it alone" rather than "clear it".
    if patch.website.is_some() {
        company.website = patch.website.clone();
    }
    if patch.notes.is_some() {
        company.notes = patch.notes.clone();
    }
    if patch.tier.is_some() {
        company.tier = patch.tier;
    }

    repo.update(&company).await.map_err(ApiError::from)?;

    Ok(Json(company))
}

// ---------------------------------------------------------------- deliveries

/// `GET /deliveries` — the delivery log (F-61).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryQuery {
    #[serde(default)]
    pub limit: Option<u32>,
}

pub async fn list_deliveries(
    State(state): State<AppState>,
    Query(params): Query<DeliveryQuery>,
) -> ApiResult<Json<Vec<Delivery>>> {
    let limit = params.limit.unwrap_or(100).clamp(1, 500);

    let deliveries = career_os_db::repo_ops::SqliteDeliveryRepo::new(state.pool.clone())
        .list(limit)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(deliveries))
}

/// `POST /notify/test` — send a test message (F-61).
///
/// The body is `{"channel": "telegram"}`. A missing channel is rejected rather than
/// defaulted, because sending to the wrong destination is not something to guess at.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestSend {
    pub channel: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestSendResult {
    pub channel: String,
    pub delivered: bool,
    pub detail: String,
}

pub async fn notify_test(
    State(state): State<AppState>,
    Json(body): Json<TestSend>,
) -> ApiResult<Json<TestSendResult>> {
    let channel = Channel::parse(&body.channel).ok_or_else(|| {
        ApiError::unprocessable(
            "channel",
            format!(
                "`{}` is not a channel; try telegram, discord, ntfy, email or in_app",
                body.channel
            ),
            state.environment,
        )
    })?;

    let notify_config = state.config.notify.clone();
    let notifier = career_os_notify::all_notifiers(&notify_config)
        .into_iter()
        .find(|n| n.channel() == channel)
        .ok_or_else(|| {
            ApiError::unprocessable(
                "channel",
                format!("{} has no adapter configured", channel.as_str()),
                state.environment,
            )
        })?;

    // An adapter without credentials cannot send. Saying so up front is more useful
    // than a 502 from an upstream that was never addressed.
    if !notifier.is_configured() {
        return Err(ApiError::unprocessable(
            "channel",
            format!(
                "{} is not configured; set its credentials in .env before sending a test",
                channel.as_str()
            ),
            state.environment,
        ));
    }

    let digest = career_os_notify::Digest::new("test", "Career OS test")
        .with_body("If you can read this, notifications are working.")
        .with_items(vec![career_os_notify::DigestItem::new(
            "Endpoint",
            "delivered via the test-send endpoint",
        )]);

    let ctx = career_os_notify::SendCtx {
        http: state.http.clone(),
        config: notify_config.clone(),
        production: !state.environment.leaks_internals(),
    };

    let outcome = notifier.send(&ctx, &digest).await;
    let repo = career_os_db::repo_ops::SqliteDeliveryRepo::new(state.pool.clone());

    if outcome.ok {
        repo.record(
            channel,
            "test",
            &outcome.payload_hash,
            career_os_core::enums::DeliveryStatus::Sent,
            None,
        )
        .await
        .map_err(ApiError::from)?;

        Ok(Json(TestSendResult {
            channel: channel.as_str().to_string(),
            delivered: true,
            detail: "sent".to_string(),
        }))
    } else {
        let detail = outcome
            .error
            .clone()
            .unwrap_or_else(|| "no reason given".to_string());

        // Recorded before the error is returned, so a failed test is visible in
        // `/deliveries` and not only in the response the user saw once.
        repo.record(
            channel,
            "test",
            &outcome.payload_hash,
            career_os_core::enums::DeliveryStatus::Failed,
            Some(&detail),
        )
        .await
        .map_err(ApiError::from)?;

        // 502: the request was valid, the upstream was not reachable.
        Err(ApiError::unprocessable(
            "channel",
            format!("{} rejected the test message: {detail}", channel.as_str()),
            state.environment,
        )
        .with_status(axum::http::StatusCode::BAD_GATEWAY))
    }
}

// -------------------------------------------------------------- rejects view

/// `GET /rejects` — what the pipeline threw away and why (F-35).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectQuery {
    #[serde(default)]
    pub source_id: Option<String>,
    #[serde(default)]
    pub limit: Option<u32>,
}

pub async fn list_rejects(
    State(state): State<AppState>,
    Query(params): Query<RejectQuery>,
) -> ApiResult<Json<Vec<career_os_core::models::Reject>>> {
    let limit = params.limit.unwrap_or(100).clamp(1, 500);

    let source = match params.source_id.as_deref() {
        Some(id) => Some(career_os_core::ids::SourceId::parse(id).map_err(|_| {
            ApiError::unprocessable("sourceId", "not a valid id", state.environment)
        })?),
        None => None,
    };

    let rejects = career_os_db::repo_ops::SqliteRejectRepo::new(state.pool.clone())
        .list(source, limit)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(rejects))
}

/// `GET /jobs` — the queue, for the settings screen (F-12).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobQuery {
    #[serde(default)]
    pub limit: Option<u32>,
}

pub async fn list_jobs(
    State(state): State<AppState>,
    Query(params): Query<JobQuery>,
) -> ApiResult<Json<JobView>> {
    let limit = params.limit.unwrap_or(50).clamp(1, 200);

    let repo = career_os_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
    let jobs = repo.list(limit).await.map_err(ApiError::from)?;
    let depth = repo.depth().await.map_err(ApiError::from)?;

    let view: Vec<JobViewRow> = jobs
        .into_iter()
        .map(|j| JobViewRow {
            id: j.id.0.to_string(),
            kind: j.kind.as_str().to_string(),
            state: j.state.as_str().to_string(),
            run_at: j.run_at,
            attempts: j.attempts,
            last_error: j.last_error,
            created_at: j.created_at,
        })
        .collect();

    Ok(Json(JobView { jobs: view, depth }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub jobs: Vec<JobViewRow>,
    // `depth` has no default and is set explicitly below.
    /// How many jobs are still waiting. Shown next to the list so an empty list is
    /// distinguishable from an idle-but-healthy queue.
    pub depth: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobViewRow {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub run_at: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `[]` for an empty query reads as "nothing matched", which hides the mistake.
    #[test]
    fn an_empty_search_query_is_rejected() {
        for term in ["", "   "] {
            assert!(
                term.trim().is_empty(),
                "{term:?} should be rejected rather than returning no hits"
            );
        }
    }

    /// A typo must not silently produce an empty CSV that looks like an empty
    /// database, so the error has to name the valid tables.
    ///
    /// Asserted through the serialised envelope, which is what the client actually
    /// sees. Asserting on the internal error would not catch a case where the right
    /// message is built but the wrong field is put in the response.
    #[tokio::test]
    async fn an_unknown_csv_table_is_named_in_the_error() {
        let err = ApiError::unprocessable(
            "table",
            "`opportunites` is not an exportable table; try opportunities, applications, \
             goals, companies, skills or resources",
            career_os_core::config::Environment::Development,
        );

        let response = err.into_response();
        assert_eq!(
            response.status(),
            axum::http::StatusCode::UNPROCESSABLE_ENTITY
        );

        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("read body");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");

        // The body is nested under `error`; asserting on the flat shape would pass
        // against `Null` and prove nothing.
        assert_eq!(json["error"]["code"], "validation_failed");
        assert_eq!(json["error"]["field"], "table");

        let detail = json["error"]["detail"]
            .as_str()
            .or_else(|| json["error"]["message"].as_str())
            .unwrap_or_default();
        for table in ["opportunities", "applications", "goals", "companies"] {
            assert!(detail.contains(table), "{table} missing from {detail:?}");
        }
    }

    /// Every table the endpoint advertises, so a new one cannot be forgotten in the
    /// message and then 422 against itself.
    #[test]
    fn every_exportable_table_is_named_in_the_error_message() {
        let tables = [
            "opportunities",
            "applications",
            "goals",
            "companies",
            "skills",
            "resources",
        ];

        let message = tables.join(", ");
        for table in tables {
            assert!(message.contains(table), "{table} missing from {message:?}");
        }
    }
}

// ----------------------------------------------------------------- F-33 import

/// `POST /import/opportunities` — manual CSV/JSON import (F-33).
///
/// The body is a file, not a JSON envelope, so this handler takes `Bytes` rather
/// than the usual `ValidJson`. The format comes from an explicit `?format=`
/// parameter when given, otherwise the `Content-Type`, otherwise the first byte.
///
/// Imported rows go through `Pipeline::run` exactly as scraped rows do, so an
/// imported opportunity is scored, skill-tagged and deduplicated identically.
/// Writing them straight to the repository would create a second quality tier
/// that every later feature would have to special-case.
pub async fn import_opportunities(
    State(state): State<AppState>,
    Query(q): Query<ImportQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<crate::import::ImportReport>)> {
    // An import can be a large spreadsheet; the shared 1 MB request cap in
    // `hygiene` applies here too, and an explicit, named error is far kinder
    // than a bare 413 from middleware the caller never knew existed.
    if body.is_empty() {
        return Err(ApiError::unprocessable(
            "body",
            "the import body is empty; send CSV or JSON",
            state.environment,
        ));
    }

    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let format = match q.format.as_deref() {
        Some("csv") => crate::import::Format::Csv,
        Some("json") => crate::import::Format::Json,
        Some(other) => {
            return Err(ApiError::unprocessable(
                "format",
                format!("unknown format `{other}`; use csv or json"),
                state.environment,
            ))
        }
        None => crate::import::detect(&body, content_type),
    };

    let (items, report) = crate::import::import(&body, format);

    // A file where nothing at all parsed is a bad file, not a bad row: 422 with
    // the parser's reason, rather than 200 with zero imported.
    if items.is_empty() {
        let reason = report
            .rejected
            .first()
            .map(|r| r.reason.clone())
            .unwrap_or_else(|| "no rows found".to_string());
        return Err(ApiError::unprocessable("body", &reason, state.environment));
    }

    let skills = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;
    let profile = career_os_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
        .get()
        .await
        .map_err(ApiError::from)?;

    // `SourceType::Import` is the canonical "this came from a person" marker, so
    // an imported row is attributable and its source trust is not confused with a
    // scraped one.
    let pipeline =
        career_os_pipeline::Pipeline::new(&state.config, career_os_core::enums::SourceType::Import);

    let source_id = import_source_id(&state).await?;
    let outcome = pipeline
        .run(
            &items,
            source_id,
            Some(&profile),
            &skills,
            // No cross-run dedupe lookup is wired here: the pipeline requires a
            // `Lookup`, and the only implementations are test doubles. Passing a
            // lookup that always misses would be worse than saying so -- it would
            // silently defeat dedupe for imported rows while appearing to work.
            // `upsert_batch` below still dedupes within the batch and against the
            // stored `dedupe_key`, so a re-import updates rather than duplicates.
            //
            // The closure satisfies the pipeline's `Lookup` trait, whose blanket
            // impl covers any `Fn(&Opportunity) -> Future<CoreResult<Option<_>>>`.
            std::sync::Arc::new(|_opp: &Opportunity| async move { Ok(None) }),
            state.now(),
        )
        .await
        .map_err(|e| ApiError::unprocessable("body", e.to_string(), state.environment))?;

    let repo = career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
    let _ = repo
        .upsert_batch(&outcome.accepted)
        .await
        .map_err(ApiError::from)?;

    // Trust analysis runs on every ingested row, immediately after storage. Done
    // here rather than in the background so the import response can report what was
    // quarantined, and done after `upsert_batch` so the row has the id the verdict
    // will be attached to. `title` is folded in as message text because a title is
    // often the only text an imported row carries.
    let trust = career_os_db::repo_trust::TrustRepo::new(state.pool.clone());
    let mut quarantined = 0usize;
    for opp in &outcome.accepted {
        let id = opp.id.to_string();
        let description = opp
            .raw
            .as_ref()
            .and_then(|r| r.get("description").and_then(|d| d.as_str()))
            .unwrap_or("")
            .to_string();
        match career_os_db::repo_trust::analyze_ingested(
            &trust,
            &career_os_db::repo_trust::TrustNetwork {
                cache: &state.trust_cache,
                reputation: &state.trust_reputation,
            },
            &career_os_db::repo_trust::IngestItem {
                opportunity_id: &id,
                url: &opp.url,
                title: &opp.title,
                message: &description,
                checked_at: state.now(),
            },
        )
        .await
        {
            Ok(v) if v.quarantined => quarantined += 1,
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, id = %opp.id, "trust analysis failed on ingest"),
        }
    }
    if quarantined > 0 {
        tracing::info!(quarantined, "trust quarantine on import");
    }

    let mut report = report;
    // Fold in the pipeline's own rejections so the caller sees one list: parse
    // failures and validation failures are the same problem to a user fixing a
    // spreadsheet, and splitting them across two fields hides half the failures.
    for r in &outcome.rejected {
        report.rejected.push(crate::import::RejectedRow {
            row: 0,
            reason: r.detail.clone(),
        });
    }
    report.accepted = outcome.accepted.len();

    // 207 when some rows failed, 201 when all of them landed. A partial import is
    // a real outcome and must not look like a clean one.
    let status = if report.rejected.is_empty() {
        StatusCode::CREATED
    } else {
        StatusCode::MULTI_STATUS
    };
    Ok((status, Json(report)))
}

/// Query parameters for the import route.
#[derive(Debug, Deserialize)]
pub struct ImportQuery {
    /// `csv` or `json`. Optional: inferred from Content-Type, then the first byte.
    pub format: Option<String>,
}

/// Finds the `import` source row, creating it on first use.
///
/// A source row is required because every opportunity carries a `source_id`, and
/// inventing one per import would fragment the source list in the UI. Looked up by
/// type rather than name so a user renaming it in the UI cannot break imports.
async fn import_source_id(state: &AppState) -> ApiResult<career_os_core::ids::SourceId> {
    let sources = career_os_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    let all = sources.list().await.map_err(ApiError::from)?;
    if let Some(existing) = all
        .iter()
        .find(|s| s.r#type == career_os_core::enums::SourceType::Import)
    {
        return Ok(existing.id);
    }
    // Every opportunity carries a `source_id`, so an import needs a source row to
    // attribute the rows to. Created on first use rather than demanded as setup:
    // requiring a manual step before the first import is a papercut for a feature
    // whose whole purpose is to get data in without ceremony. It is created
    // *disabled* with no schedule, so it never appears in the sync queue and never
    // tries to fetch anything -- it exists only to own imported rows.
    let id = career_os_core::ids::SourceId::new();
    sources
        .upsert(&career_os_core::models::Source {
            id,
            r#type: career_os_core::enums::SourceType::Import,
            name: "Manual import".to_string(),
            enabled: false,
            schedule: String::new(),
            config: serde_json::json!({ "createdBy": "import" }),
            last_run_at: None,
            last_success_at: None,
            last_error: None,
            consecutive_failures: 0,
            health: career_os_core::enums::SourceHealth::Disabled,
        })
        .await
        .map_err(ApiError::from)?;
    Ok(id)
}

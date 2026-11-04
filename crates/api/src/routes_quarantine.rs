//! Quarantine workflow: list, release, confirm-scam, and the blocklist.
//!
//! The decision flow is deliberately one-directional. The engine can *quarantine*
//! automatically and can *never* release; only the user releases. Only the user
//! blocklists. That asymmetry is the whole safety property: a false positive costs
//! the user one click to fix, and the engine has no path that can make a domain
//! blocked without a human saying so.
//!
//! Routes, all also mounted under `/api`:
//!   GET    /trust/quarantine          list quarantined items
//!   POST   /trust/quarantine/{id}/release   user says this is fine
//!   POST   /trust/quarantine/{id}/confirm   user says this is a scam
//!   GET    /trust/blocklist           domains the user has blocked
//!   DELETE /trust/blocklist/{domain}  undo a block
//!   POST   /trust/recheck             run the weekly sweep now
//!   GET    /trust/opportunities/{id}/reports   analysis history for one item

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;

use career_os_db::repo_trust::{self, BlockedDomain, TrustRepo, TrustReport, TrustState};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// How stale a verdict must be before the weekly job looks at it again.
const RECHECK_AGE_DAYS: i64 = 7;
/// Ceiling on items re-checked in one sweep, so a large corpus cannot turn a
/// weekly job into a network flood.
const RECHECK_BATCH: i64 = 200;

fn repo(state: &AppState) -> TrustRepo {
    TrustRepo::new(state.pool.clone())
}

/// `GET /trust/quarantine`
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantineQuery {
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

pub async fn list_quarantine(
    State(state): State<AppState>,
    Query(q): Query<QuarantineQuery>,
) -> ApiResult<Json<Value>> {
    let items = repo(&state)
        .list_quarantine(q.limit.unwrap_or(50), q.offset.unwrap_or(0))
        .await?;
    let ids = items
        .iter()
        .map(|item| item.opportunity_id.clone())
        .collect::<Vec<_>>();
    let mut labels = std::collections::HashMap::new();
    if !ids.is_empty() {
        let marks = (1..=ids.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql =
            format!("SELECT id, title, organizer, url FROM opportunities WHERE id IN ({marks})");
        let mut query = sqlx::query(&sql);
        for id in &ids {
            query = query.bind(id);
        }
        for row in query
            .fetch_all(&state.pool)
            .await
            .map_err(|e| ApiError::from(career_os_db::DbError::Query(e.to_string())))?
        {
            use sqlx::Row;
            labels.insert(
                row.get::<String, _>("id"),
                json!({
                    "title": row.get::<String, _>("title"),
                    "company": row.get::<String, _>("organizer"),
                    "url": row.get::<String, _>("url"),
                }),
            );
        }
    }
    let items = items
        .into_iter()
        .map(|item| {
            let mut value = serde_json::to_value(item).unwrap_or(Value::Null);
            let id = obj_id(&value).to_string();
            if let (Some(obj), Some(label)) = (value.as_object_mut(), labels.get(&id)) {
                obj.extend(label.as_object().cloned().unwrap_or_default());
            }
            value
        })
        .collect::<Vec<_>>();
    let count = items.len();
    Ok(Json(json!({ "items": items, "count": count })))
}

fn obj_id(value: &Value) -> &str {
    value
        .get("opportunityId")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// `POST /trust/quarantine/{id}/release`
///
/// Clears the quarantine flag. Deliberately does NOT clear the verdict: the item
/// was analysed, the analysis stands, and the feed may keep showing the badge. A
/// release is a statement that the user has looked at it, not that the evidence
/// was wrong.
pub async fn release(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let r = repo(&state);
    let before = r
        .get_state(&id)
        .await?
        .ok_or_else(|| ApiError::from(career_os_db::DbError::not_found("opportunity", &id)))?;
    r.set_quarantined(&id, false).await?;
    let after = r.get_state(&id).await?;
    Ok(Json(json!({
        "opportunityId": id,
        "quarantined": false,
        "previousVerdict": before.verdict,
        "state": after,
    })))
}

/// `POST /trust/quarantine/{id}/confirm`
///
/// The user has confirmed a scam. Two effects, in this order:
///
/// 1. the opportunity is confirmed (kept out of the feed), and
/// 2. its domain goes on the blocklist, so every future item from that domain is
///    auto-quarantined.
///
/// Only the domain that is actually the opportunity's own host is blocked -- never a
/// domain that merely appears in the message text. A scam listing can name any
/// company it likes; blocking on that would let an attacker blocklist their
/// competitors' domains by mentioning them.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmBody {
    #[serde(default)]
    pub reason: Option<String>,
    /// Set false to confirm this one item without blocking the domain.
    #[serde(default = "yes")]
    pub block_domain: bool,
}

fn yes() -> bool {
    true
}

pub async fn confirm_scam(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ConfirmBody>>,
) -> ApiResult<Json<Value>> {
    let b = body.map(|Json(b)| b).unwrap_or_default();
    let r = repo(&state);
    let now = state.now();

    let opp = sqlx::query("SELECT url, title FROM opportunities WHERE id = ?1")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| career_os_db::DbError::Query(e.to_string()))
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::from(career_os_db::DbError::not_found("opportunity", &id)))?;

    let url: String = opp.get("url");
    let domain = repo_trust::extract_domain(&url);
    let blocked = b.block_domain && domain.is_some();
    if let Some(d) = domain.as_deref().filter(|_| b.block_domain) {
        r.add_to_blocklist(d, b.reason.as_deref(), Some(&id), now)
            .await?;
    }
    // Confirmed means confirmed: it stays quarantined. The user can release it
    // afterwards if they change their mind, which is why release exists.
    r.set_quarantined(&id, true).await?;

    let state_after = r.get_state(&id).await?;
    Ok(Json(json!({
        "opportunityId": id,
        "confirmed": true,
        "quarantined": true,
        "domainBlocked": blocked,
        "domain": domain,
        "state": state_after,
    })))
}

/// `GET /trust/blocklist`
pub async fn list_blocklist(
    State(state): State<AppState>,
    Query(q): Query<QuarantineQuery>,
) -> ApiResult<Json<Value>> {
    let items = repo(&state).list_blocklist(q.limit.unwrap_or(200)).await?;
    Ok(Json(json!({ "items": items, "count": items.len() })))
}

/// `DELETE /trust/blocklist/{domain}`
pub async fn unblock_domain(
    State(state): State<AppState>,
    Path(domain): Path<String>,
) -> ApiResult<StatusCode> {
    let removed = repo(&state).remove_from_blocklist(&domain).await?;
    // 204 whether or not it was there: DELETE is idempotent, and a 404 here would
    // make a double-click look like a failure.
    let _ = removed;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /trust/opportunities/{id}/reports`
pub async fn reports_for(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let items = repo(&state).reports_for(&id, 50).await?;
    Ok(Json(json!({ "items": items, "count": items.len() })))
}

/// `POST /trust/recheck`
///
/// Runs the same sweep the weekly job runs, on demand, so the user can force a
/// re-check after unblocking a domain instead of waiting up to seven days to find out
/// whether their fix worked.
pub async fn recheck_now(
    State(state): State<AppState>,
) -> ApiResult<Json<repo_trust::RecheckResult>> {
    let out = repo_trust::run_recheck(
        &repo(&state),
        &repo_trust::TrustNetwork {
            cache: &state.trust_cache,
            reputation: &state.trust_reputation,
        },
        &repo_trust::RecheckSweep {
            now: state.now(),
            max_age_days: RECHECK_AGE_DAYS,
            limit: RECHECK_BATCH,
        },
    )
    .await?;
    Ok(Json(out))
}

/// Called by the ingest path for one newly-stored opportunity.
///
/// A thin wrapper: the decision logic lives in `repo_trust::analyze_ingested` so the
/// CLI sync worker and this route cannot drift apart. All this adds is access to the
/// process-wide cache and reputation providers held on `AppState`.
pub async fn analyze_on_ingest(state: &AppState, id: &str, url: &str, title: &str, message: &str) {
    let r = repo(state);
    if let Err(e) = repo_trust::analyze_ingested(
        &r,
        &repo_trust::TrustNetwork {
            cache: &state.trust_cache,
            reputation: &state.trust_reputation,
        },
        &repo_trust::IngestItem {
            opportunity_id: id,
            url,
            title,
            message,
            checked_at: state.now(),
        },
    )
    .await
    {
        // A trust failure must never fail the import. The rows are already stored and
        // are useful untrusted; the weekly re-check exists to catch anything this
        // misses, which is why the failure is logged and swallowed rather than
        // propagated.
        tracing::warn!(error = %e, id, "trust analysis failed on ingest");
    }
}

/// Types re-exported so route signatures stay readable.
pub type _TrustState = TrustState;
pub type _TrustReport = TrustReport;
pub type _BlockedDomain = BlockedDomain;

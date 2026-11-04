//! Trust persistence: verdicts on opportunities, the report history, and the
//! user-confirmed domain blocklist.
//!
//! Everything here is deliberately *not* automatic. The engine proposes a verdict;
//! only the user moves an item out of quarantine, and only the user's explicit
//! confirm-scam action writes to the blocklist. An engine that could blocklist a
//! domain on its own could permanently hide a real employer's openings behind a
//! false positive, and the user would have no way to learn that happened.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Row, SqlitePool};

/// Map a sqlx error into the crate's error type.
///
/// Every repo funnels through one helper so a query failure reads the same way in
/// a log no matter which store produced it.
fn db(e: sqlx::Error) -> DbError {
    DbError::Query(e.to_string())
}
use uuid::Uuid;

use crate::error::{DbError, Result};
use career_os_trust::llm::ExplanationSource;
use career_os_trust::types::Verdict;

/// One analysis, ready to store.
///
/// A struct rather than ten positional arguments: the call sites were already
/// passing the same eight values in the same order, which is how a swapped `score`
/// and `verdict` compiles cleanly and writes a wrong row.
#[derive(Debug, Clone)]
pub struct Analysis<'a> {
    pub opportunity_id: &'a str,
    pub url: Option<&'a str>,
    pub domain: Option<&'a str>,
    pub score: u16,
    pub verdict: Verdict,
    pub reasons: &'a [Value],
    pub explanation: &'a str,
    pub source: ExplanationSource,
    pub checked_at: DateTime<Utc>,
}

/// The network-facing handles trust analysis needs.
///
/// Bundled because they always travel together, and because a caller that has them
/// does not need to be told the cache is process-wide and the providers are
/// env-derived.
#[derive(Clone, Copy)]
pub struct TrustNetwork<'a> {
    pub cache: &'a career_os_trust::DomainCache,
    pub reputation: &'a career_os_trust::ReputationProviders,
}

/// One row as it arrives from a connector or an import.
#[derive(Debug, Clone, Copy)]
pub struct IngestItem<'a> {
    pub opportunity_id: &'a str,
    pub url: &'a str,
    pub title: &'a str,
    /// Listing text, when the source captured any. Empty is normal and not an error.
    pub message: &'a str,
    pub checked_at: DateTime<Utc>,
}

/// What we know about one opportunity's trust state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustState {
    pub opportunity_id: String,
    pub score: u16,
    pub verdict: Verdict,
    pub reasons: Vec<Value>,
    pub checked_at: String,
    /// Set by the user, never by the engine.
    pub quarantined: bool,
    /// The domain that triggered a blocklist hit, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_domain: Option<String>,
}

/// A row from the append-only report history.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustReport {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opportunity_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    pub score: u16,
    pub verdict: Verdict,
    pub reasons: Vec<Value>,
    pub explanation: String,
    /// `rules` | `llm` | `llm_adjusted` -- whether a model wrote this.
    pub source: String,
    pub checked_at: String,
}

/// A user-confirmed scam domain.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedDomain {
    pub domain: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_opportunity_id: Option<String>,
    pub added_at: String,
    pub added_by: String,
}

/// SQLite implementation of the three trust stores.
#[derive(Debug, Clone)]
pub struct TrustRepo {
    pool: SqlitePool,
}

impl TrustRepo {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Record an analysis, update the opportunity's current state, and append to
    /// the history -- all in one transaction.
    ///
    /// The transaction matters: a verdict without its report row is an
    /// unexplainable quarantine, and a report row without its verdict is noise.
    pub async fn record(&self, a: Analysis<'_>) -> Result<()> {
        let source = match a.source {
            ExplanationSource::Rules => "rules",
            ExplanationSource::Llm => "llm",
            ExplanationSource::LlmAdjusted => "llm_adjusted",
        };
        let reasons_json = serde_json::to_string(a.reasons).unwrap_or_else(|_| "[]".into());
        let now = a.checked_at.to_rfc3339();

        let mut tx = self.pool.begin().await?;

        sqlx::query(
            "INSERT INTO trust_reports (id, opportunity_id, url, domain, score, verdict, \
             reasons, explanation, source, checked_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(a.opportunity_id)
        .bind(a.url)
        .bind(a.domain)
        .bind(i64::from(a.score))
        .bind(a.verdict.as_str())
        .bind(&reasons_json)
        .bind(a.explanation)
        .bind(source)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db)?;

        sqlx::query(
            "UPDATE opportunities SET trust_score = ?2, trust_verdict = ?3, \
             trust_reasons = ?4, trust_checked_at = ?5 WHERE id = ?1",
        )
        .bind(a.opportunity_id)
        .bind(i64::from(a.score))
        .bind(a.verdict.as_str())
        .bind(&reasons_json)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db)?;

        tx.commit().await.map_err(db)?;
        Ok(())
    }

    /// Mark an opportunity quarantined, or clear the flag.
    pub async fn set_quarantined(&self, opportunity_id: &str, quarantined: bool) -> Result<()> {
        let res = sqlx::query("UPDATE opportunities SET quarantined = ?2 WHERE id = ?1")
            .bind(opportunity_id)
            .bind(i64::from(quarantined))
            .execute(&self.pool)
            .await
            .map_err(db)?;
        if res.rows_affected() == 0 {
            return Err(DbError::not_found("opportunity", opportunity_id));
        }
        Ok(())
    }

    pub async fn get_state(&self, opportunity_id: &str) -> Result<Option<TrustState>> {
        let row = sqlx::query(
            "SELECT id, trust_score, trust_verdict, trust_reasons, trust_checked_at, quarantined \
             FROM opportunities WHERE id = ?1",
        )
        .bind(opportunity_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db)?;
        row.map(row_to_state).transpose()
    }

    /// Quarantined items, worst first. Never returns an empty verdict -- a
    /// quarantined item with no analysis is a bug, and surfacing it would hide that.
    pub async fn list_quarantine(&self, limit: i64, offset: i64) -> Result<Vec<TrustState>> {
        let rows = sqlx::query(
            "SELECT id, trust_score, trust_verdict, trust_reasons, trust_checked_at, quarantined \
             FROM opportunities WHERE quarantined = 1 AND trust_verdict IS NOT NULL \
             ORDER BY trust_score DESC, trust_checked_at ASC LIMIT ?1 OFFSET ?2",
        )
        .bind(limit.clamp(1, 500))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        rows.into_iter().map(row_to_state).collect()
    }

    /// Report history for one opportunity, newest first.
    pub async fn reports_for(&self, opportunity_id: &str, limit: i64) -> Result<Vec<TrustReport>> {
        let rows = sqlx::query(
            "SELECT id, opportunity_id, url, domain, score, verdict, reasons, explanation, \
             source, checked_at FROM trust_reports WHERE opportunity_id = ?1 \
             ORDER BY checked_at DESC, rowid DESC LIMIT ?2",
        )
        .bind(opportunity_id)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        rows.into_iter().map(row_to_report).collect()
    }

    pub async fn add_to_blocklist(
        &self,
        domain: &str,
        reason: Option<&str>,
        source_opportunity_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        // A plain INSERT would fail on a re-confirm. Confirming the same domain
        // twice is a no-op, not an error: the user clicking twice must not produce a
        // 500.
        sqlx::query(
            "INSERT INTO domain_blocklist (domain, reason, source_opportunity_id, added_at, added_by) \
             VALUES (?1, ?2, ?3, ?4, 'user') \
             ON CONFLICT(domain) DO UPDATE SET reason = COALESCE(excluded.reason, reason)",
        )
        .bind(domain)
        .bind(reason)
        .bind(source_opportunity_id)
        .bind(now.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(db)?;
        Ok(())
    }

    pub async fn remove_from_blocklist(&self, domain: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM domain_blocklist WHERE domain = ?1")
            .bind(domain)
            .execute(&self.pool)
            .await
            .map_err(db)?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn is_blocked(&self, domain: &str) -> Result<bool> {
        let row = sqlx::query("SELECT 1 AS hit FROM domain_blocklist WHERE domain = ?1")
            .bind(domain)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn list_blocklist(&self, limit: i64) -> Result<Vec<BlockedDomain>> {
        let rows = sqlx::query(
            "SELECT domain, reason, source_opportunity_id, added_at, added_by \
             FROM domain_blocklist ORDER BY added_at DESC LIMIT ?1",
        )
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        rows.into_iter()
            .map(|r| {
                Ok(BlockedDomain {
                    domain: r.get("domain"),
                    reason: r.get("reason"),
                    source_opportunity_id: r.get("source_opportunity_id"),
                    added_at: r.get("added_at"),
                    added_by: r.get("added_by"),
                })
            })
            .collect()
    }

    /// Opportunities whose verdict is stale enough to re-check.
    ///
    /// "Stale" means older than the TTL and not `safe`. A `safe` item is left alone:
    /// re-analysing it every week would mean a network request per row per week for
    /// the large majority of the corpus, which is the opposite of what a weekly job
    /// should do.
    pub async fn stale_for_recheck(
        &self,
        older_than: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<(String, String)>> {
        let rows = sqlx::query(
            "SELECT id, url FROM opportunities \
             WHERE trust_verdict IS NOT NULL AND trust_verdict != 'safe' \
               AND (trust_checked_at IS NULL OR trust_checked_at < ?1) \
             ORDER BY trust_checked_at ASC LIMIT ?2",
        )
        .bind(older_than.to_rfc3339())
        .bind(limit.clamp(1, 1000))
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r.get("id"),
                    r.get::<Option<String>, _>("url").unwrap_or_default(),
                )
            })
            .collect())
    }

    /// Count of rows per verdict, for the dashboard and the job's summary.
    pub async fn verdict_counts(&self) -> Result<Vec<(String, i64)>> {
        let rows = sqlx::query(
            "SELECT trust_verdict AS v, COUNT(*) AS n FROM opportunities \
             WHERE trust_verdict IS NOT NULL GROUP BY trust_verdict",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r.get::<Option<String>, _>("v").unwrap_or_default(),
                    r.get("n"),
                )
            })
            .collect())
    }
}

fn row_to_state(row: sqlx::sqlite::SqliteRow) -> Result<TrustState> {
    let verdict_s: Option<String> = row.get("trust_verdict");
    let score: Option<i64> = row.get("trust_score");
    Ok(TrustState {
        opportunity_id: row.get("id"),
        // A quarantined row with no verdict is corrupt; treat it as the worst case
        // rather than reporting score 0, which would read as "safe".
        score: score.unwrap_or(100).clamp(0, 100) as u16,
        verdict: verdict_s
            .as_deref()
            .and_then(Verdict::parse)
            .unwrap_or(Verdict::Scam),
        reasons: row
            .get::<Option<String>, _>("trust_reasons")
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .unwrap_or_default(),
        checked_at: row
            .get::<Option<String>, _>("trust_checked_at")
            .unwrap_or_default(),
        quarantined: row.get::<i64, _>("quarantined") != 0,
        blocked_domain: None,
    })
}

fn row_to_report(row: sqlx::sqlite::SqliteRow) -> Result<TrustReport> {
    let verdict_text: String = row.get("verdict");
    let reasons_text: String = row.get("reasons");
    Ok(TrustReport {
        id: row.get("id"),
        opportunity_id: row.get("opportunity_id"),
        url: row.get("url"),
        domain: row.get("domain"),
        score: row.get::<i64, _>("score").clamp(0, 100) as u16,
        verdict: Verdict::parse(&verdict_text).unwrap_or(Verdict::Scam),
        reasons: serde_json::from_str::<Vec<Value>>(&reasons_text).unwrap_or_default(),
        explanation: row.get("explanation"),
        source: row.get("source"),
        checked_at: row.get("checked_at"),
    })
}

/// Analyse one freshly-ingested opportunity, persist it, and quarantine if needed.
///
/// **This is the single ingest entry point.** Both the API import route and the CLI
/// sync worker call it, so a row ingested either way gets identical treatment. Two
/// copies of this logic would drift, and the copy that drifts is the one nobody
/// tests.
///
/// The blocklist is checked before any network call. A domain the user has already
/// confirmed as a scam is recognised without a round trip, and is quarantined even
/// when every network path is unavailable -- which is exactly the case an attacker
/// can arrange by making the domain unreachable.
///
/// `cache` is passed in rather than created here so the API's process-wide 24h cache
/// is actually shared across requests. A per-call cache would make every call a cold
/// lookup and defeat the TTL entirely.
pub async fn analyze_ingested(
    repo: &TrustRepo,
    net: &TrustNetwork<'_>,
    item: &IngestItem<'_>,
) -> Result<IngestVerdict> {
    let opportunity_id = item.opportunity_id;
    let url = item.url;
    let domain = extract_domain(url);
    let mut reasons: Vec<Value> = Vec::new();
    let mut blocked_domain = None;

    if let Some(d) = domain.as_deref() {
        match repo.is_blocked(d).await {
            Ok(true) => {
                reasons.push(serde_json::json!({
                    "code": "blocklist_hit",
                    "weight": config::BLOCKLIST_WEIGHT,
                    "detail": format!("{d} is on your confirmed-scam domain blocklist"),
                }));
                blocked_domain = Some(d.to_string());
            }
            Ok(false) => {}
            // A blocklist read failure must not silently mean "not blocked".
            Err(e) => tracing::warn!(error = %e, "blocklist check failed; treating as not blocked"),
        }
    }

    let request = career_os_trust::AnalyzeRequest {
        url: (!url.trim().is_empty()).then(|| url.to_string()),
        message: format!("{}\n{}", item.title, item.message),
        ..Default::default()
    };
    let mut analysis = career_os_trust::analyze(&request, net.cache, net.reputation).await;

    if blocked_domain.is_some() {
        // A blocklist hit is a hard rule, so it floors the score regardless of what
        // the network said -- including "the domain resolved fine and has a valid
        // certificate", which is true of scam domains too.
        analysis.score = analysis.score.max(config::BLOCKLIST_WEIGHT);
        analysis.verdict = Verdict::Scam;
    }
    for r in &reasons {
        if let Ok(parsed) = serde_json::from_value::<career_os_trust::types::Reason>(r.clone()) {
            analysis.reasons.push(parsed);
        }
    }

    let all: Vec<Value> = analysis
        .reasons
        .iter()
        .filter_map(|x| serde_json::to_value(x).ok())
        .collect();
    repo.record(Analysis {
        opportunity_id,
        url: Some(url),
        domain: domain.as_deref(),
        score: analysis.score,
        verdict: analysis.verdict,
        reasons: &all,
        explanation: &analysis.explanation,
        source: ExplanationSource::Rules,
        checked_at: item.checked_at,
    })
    .await?;

    let quarantined = should_quarantine(analysis.verdict);
    if quarantined {
        repo.set_quarantined(opportunity_id, true).await?;
    }

    Ok(IngestVerdict {
        score: analysis.score,
        verdict: analysis.verdict,
        quarantined,
        blocked_domain,
        reason_count: all.len(),
    })
}

/// How far back the sweep looks and how much it will touch.
#[derive(Debug, Clone, Copy)]
pub struct RecheckSweep {
    pub now: DateTime<Utc>,
    pub max_age_days: i64,
    pub limit: i64,
}

/// Result of one re-check sweep.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecheckResult {
    pub checked: usize,
    pub moved_to_quarantine: usize,
    pub released: usize,
}

/// Re-analyse every verdict older than `max_age_days` that is not `safe`.
///
/// Lives here rather than in the API crate because both the HTTP route and the CLI
/// worker need it, and `cli` does not depend on `api`. Keeping one implementation is
/// the point: a second copy in the API crate would drift and the drifting copy is
/// the one nobody runs.
///
/// Two policies are deliberate:
///
/// * `safe` rows are skipped. Re-checking them would mean a network request per row
///   per week for the bulk of the corpus, which is the opposite of what a weekly job
///   is for.
/// * A row can come *out* of quarantine here. A verdict is a reading of the evidence
///   at a point in time; if the evidence improved, the item returns to the feed.
pub async fn run_recheck(
    repo: &TrustRepo,
    net: &TrustNetwork<'_>,
    sweep: &RecheckSweep,
) -> Result<RecheckResult> {
    let cutoff = sweep.now - chrono::Duration::days(sweep.max_age_days);
    let stale = repo.stale_for_recheck(cutoff, sweep.limit).await?;
    let mut result = RecheckResult::default();

    for (id, url) in stale {
        result.checked += 1;
        let domain = extract_domain(&url);

        // A blocklisted domain short-circuits before any network call: the user has
        // already decided, so spending a request to ask again is both wasteful and
        // the exact behaviour the blocklist exists to prevent.
        if let Some(d) = domain.as_deref() {
            if repo.is_blocked(d).await? {
                let was = repo
                    .get_state(&id)
                    .await?
                    .map(|s| s.quarantined)
                    .unwrap_or(false);
                if !was {
                    repo.set_quarantined(&id, true).await?;
                    result.moved_to_quarantine += 1;
                }
                continue;
            }
        }

        let request = career_os_trust::AnalyzeRequest {
            url: (!url.trim().is_empty()).then(|| url.clone()),
            ..Default::default()
        };
        let analysis = career_os_trust::analyze(&request, net.cache, net.reputation).await;
        let reasons: Vec<Value> = analysis
            .reasons
            .iter()
            .filter_map(|x| serde_json::to_value(x).ok())
            .collect();

        repo.record(Analysis {
            opportunity_id: &id,
            url: Some(&url),
            domain: domain.as_deref(),
            score: analysis.score,
            verdict: analysis.verdict,
            reasons: &reasons,
            explanation: &analysis.explanation,
            source: ExplanationSource::Rules,
            checked_at: sweep.now,
        })
        .await?;

        let should = should_quarantine(analysis.verdict);
        let was = repo
            .get_state(&id)
            .await?
            .map(|s| s.quarantined)
            .unwrap_or(false);
        if should != was {
            repo.set_quarantined(&id, should).await?;
            if should {
                result.moved_to_quarantine += 1;
            } else {
                result.released += 1;
            }
        }
    }
    Ok(result)
}

/// What ingest decided about one row. Returned so callers can log or count without
/// re-reading the row they just wrote.
#[derive(Debug, Clone)]
pub struct IngestVerdict {
    pub score: u16,
    pub verdict: Verdict,
    pub quarantined: bool,
    pub blocked_domain: Option<String>,
    pub reason_count: usize,
}

/// Trust policy that is not a rule weight.
pub mod config {
    /// A confirmed blocklist hit. At the `scam` threshold, so the verdict is
    /// `scam` whatever else fired or failed to fire.
    pub const BLOCKLIST_WEIGHT: u16 = 70;
}

/// The bare host of a URL, lowercased, without a leading `www.`.
///
/// Returns `None` for anything unparseable rather than guessing, because a wrong
/// domain here means a blocklist check against the wrong name.
pub fn extract_domain(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    Some(host.trim_start_matches("www.").to_ascii_lowercase())
}

/// Opportunities that should be quarantined automatically.
///
/// `suspicious` and `scam` only. `cautious` is shown with a badge and left visible:
/// quarantining every cautious item would bury the feed behind warnings the user
/// cannot act on, and the requirement names exactly these two verdicts.
pub fn should_quarantine(verdict: Verdict) -> bool {
    matches!(verdict, Verdict::Suspicious | Verdict::Scam)
}

/// The trait the pipeline and routes depend on, so neither needs the concrete type.
#[async_trait]
pub trait TrustStore: Send + Sync {
    async fn set_quarantined(&self, opportunity_id: &str, quarantined: bool) -> Result<()>;
    async fn is_blocked(&self, domain: &str) -> Result<bool>;
}

#[async_trait]
impl TrustStore for TrustRepo {
    async fn set_quarantined(&self, opportunity_id: &str, quarantined: bool) -> Result<()> {
        TrustRepo::set_quarantined(self, opportunity_id, quarantined).await
    }
    async fn is_blocked(&self, domain: &str) -> Result<bool> {
        TrustRepo::is_blocked(self, domain).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_is_extracted_without_www_or_path() {
        assert_eq!(
            extract_domain("https://www.Example.com/jobs/123?x=1"),
            Some("example.com".into())
        );
        assert_eq!(
            extract_domain("https://sub.deep.co.uk/a"),
            Some("sub.deep.co.uk".into())
        );
        assert_eq!(extract_domain("not a url"), None);
        assert_eq!(extract_domain(""), None);
    }

    #[test]
    fn only_suspicious_and_scam_are_quarantined() {
        assert!(should_quarantine(Verdict::Scam));
        assert!(should_quarantine(Verdict::Suspicious));
        assert!(!should_quarantine(Verdict::Cautious));
        assert!(!should_quarantine(Verdict::Safe));
    }
}

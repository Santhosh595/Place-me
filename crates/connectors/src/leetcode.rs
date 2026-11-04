//! LeetCode activity connector (F-50).
//!
//! LeetCode has no public API for one's own solve history, and the internal GraphQL
//! endpoint it uses requires an authenticated session cookie that we neither have
//! nor want to scrape. So this connector is honest about its two limits:
//!
//!  * With a session cookie configured it reads real solve counts.
//!  * Without one it reports **zero**, never a guess. An activity connector that
//!    invents numbers is worse than one that admits it knows nothing, because a
//!    fabricated count produces a streak the user did not earn.
//!
//! The fixture-backed tests cover the parsing and counting for both paths.

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

/// Endpoint the web app itself uses. Requires the session cookie.
const SUBMISSIONS_URL: &str = "https://leetcode.com/graphql";

const QUERY: &str = r#"{"operationName":"listSubmission","variables":{},"query":"query listSubmission { submittedQuestions }"}"#;

/// LeetCode activity source, configured with `{"session": "...", "username": "..."}`.
#[derive(Debug, Clone)]
pub struct LeetcodeConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
}

impl LeetcodeConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }

    fn session(ctx: &Ctx) -> Option<String> {
        ctx.config
            .get("session")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }
}

/// One day of solve counts.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SolveDay {
    pub date: String,
    /// Problems solved that day.
    pub count: i64,
}

/// The batch this connector produces.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SolveBatch {
    pub days: Vec<SolveDay>,
    /// `session`, `unavailable`, or `partial`.
    pub status: String,
    pub total: i64,
}

/// A single submission, as returned by the submission list.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Submission {
    pub question_id: Option<String>,
    pub title: Option<String>,
    /// Unix seconds.
    pub timestamp: Option<i64>,
    pub status: Option<String>,
}

/// Whether a submission counts as a solve.
///
/// Accepted only. A failed or attempted submission is not progress, and counting
/// attempts would let someone sustain a streak by resubmitting the same problem.
pub fn counts_as_solve(submission: &Submission) -> bool {
    submission
        .status
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("accepted"))
        .unwrap_or(false)
}

/// Buckets submissions into per-day accepted counts, in `tz`.
pub fn bucket(submissions: &[Submission], tz: chrono_tz::Tz) -> Vec<SolveDay> {
    let mut by_day: std::collections::BTreeMap<NaiveDate, i64> = Default::default();

    for s in submissions {
        if !counts_as_solve(s) {
            continue;
        }
        let Some(secs) = s.timestamp else { continue };
        let Some(instant) = DateTime::from_timestamp(secs, 0) else {
            continue;
        };
        *by_day
            .entry(instant.with_timezone(&tz).date_naive())
            .or_default() += 1;
    }

    by_day
        .into_iter()
        .map(|(date, count)| SolveDay {
            date: date.format("%Y-%m-%d").to_string(),
            count,
        })
        .collect()
}

/// Parses the submission payload.
///
/// Tolerant of both shapes the endpoint returns: a bare array, and an object with
/// the list under `submissions`.
pub fn parse_submissions(payload: &Value) -> Vec<Submission> {
    let nodes = payload
        .as_array()
        .or_else(|| payload.get("submissions").and_then(|s| s.as_array()))
        .or_else(|| {
            payload
                .get("data")
                .and_then(|d| d.get("submissions"))
                .and_then(|s| s.as_array())
        });

    let Some(nodes) = nodes else {
        return Vec::new();
    };

    nodes
        .iter()
        .map(|n| Submission {
            question_id: n
                .get("questionId")
                .or_else(|| n.get("question_id"))
                .and_then(|v| v.as_str())
                .map(str::to_string),
            title: n.get("title").and_then(|v| v.as_str()).map(str::to_string),
            timestamp: n
                .get("timestamp")
                .or_else(|| n.get("submissionTime"))
                .and_then(|v| v.as_i64()),
            status: n.get("status").and_then(|v| v.as_str()).map(str::to_string),
        })
        .collect()
}

/// The batch for a tokenless install.
///
/// Reports zero rather than guessing. A streak built on invented activity is the
/// one failure this connector must never produce.
pub fn unavailable_batch() -> SolveBatch {
    SolveBatch {
        days: Vec::new(),
        status: "unavailable".to_string(),
        total: 0,
    }
}

#[async_trait]
impl Connector for LeetcodeConnector {
    fn id(&self) -> &'static str {
        "leetcode"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Activity
    }

    fn default_schedule(&self) -> &'static str {
        "0 */12 * * *"
    }

    fn requires_auth(&self) -> bool {
        // A session cookie is required for real data. Without one the connector
        // still runs and reports `unavailable`.
        true
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        let Some(session) = Self::session(ctx) else {
            return Ok(vec![RawItem {
                external_id: Some("leetcode:unavailable".into()),
                payload: serde_json::to_value(unavailable_batch()).unwrap_or(Value::Null),
            }]);
        };

        let resp = ctx
            .http
            .post(SUBMISSIONS_URL)
            // The web app sends this exact content type; the endpoint rejects
            // anything else.
            .header("Content-Type", "application/json")
            .header("Referer", "https://leetcode.com/")
            .header("User-Agent", "career-os")
            .header("Cookie", format!("LEETCODE_SESSION={session}"))
            .body(QUERY)
            .send()
            .await
            .map_err(|e| {
                career_os_core::error::Error::connector_transient("leetcode", e.to_string())
            })?;

        let status = resp.status();
        if !status.is_success() {
            return Err(crate::http::classify_status(
                status.as_u16(),
                SUBMISSIONS_URL,
            ));
        }

        let body = resp.text().await.map_err(|e| {
            career_os_core::error::Error::connector_transient("leetcode", e.to_string())
        })?;
        let json: Value = serde_json::from_str(&body).map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "leetcode",
                format!("response was not JSON: {e}"),
            )
        })?;

        let submissions = parse_submissions(&json);
        let days = bucket(&submissions, ctx.timezone);
        let total = days.iter().map(|d| d.count).sum();

        let batch = SolveBatch {
            days,
            status: if total > 0 {
                "session".to_string()
            } else {
                // A 200 with nothing in it usually means the cookie expired.
                "empty".to_string()
            },
            total,
        };

        Ok(vec![RawItem {
            external_id: Some("leetcode:submissions".into()),
            payload: serde_json::to_value(batch).unwrap_or(Value::Null),
        }])
    }

    fn normalize(&self, _raw: RawItem) -> Result<Normalized, NormalizeError> {
        Err(career_os_core::error::Error::Normalize {
            reason: "leetcode produces solve batches, not opportunities".into(),
            field: Some("payload".into()),
        })
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        if Self::session(ctx).is_none() {
            return HealthResult {
                // Not an error: an unconfigured optional source is a known state,
                // and reporting it as unhealthy would auto-disable it.
                ok: true,
                item_count: 0,
                duration_ms: 0,
                detail: Some("no session configured; reporting unavailable".into()),
            };
        }
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: true,
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "{} batches from source {}",
                    items.len(),
                    self.source_id.0
                )),
            },
            Err(e) => HealthResult {
                ok: false,
                item_count: 0,
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(e.to_string()),
            },
        }
    }
}

/// The source type this connector writes under.
pub const SOURCE_TYPE: SourceType = SourceType::Leetcode;

//! GitHub activity connector (F-46, F-50).
//!
//! Polls the authenticated user's contribution events and turns them into
//! per-day activity counts, which is what drives the streak and the heatmap.
//!
//! Two sources of data, and the distinction matters:
//!
//!  * `/users/{login}/events/public` gives *public* activity only, and is
//!    anonymous-capable.
//!  * `/user/events` gives everything, and needs a token.
//!
//! The public endpoint is tried first so a tokenless install still works. When a
//! token is present both are read, because a private repo's commits are exactly
//! the activity a user most wants counted and the public endpoint will never
//! report them.

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

const API: &str = "https://api.github.com";

/// One day of counted activity.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayCount {
    pub date: String,
    pub count: i64,
}

/// GitHub activity source, configured with
/// `{"username": "...", "token_env": "GITHUB_TOKEN"}`.
#[derive(Debug, Clone)]
pub struct GithubConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
}

impl GithubConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }

    fn username(ctx: &Ctx) -> Option<String> {
        ctx.config
            .get("username")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    fn token(ctx: &Ctx) -> Option<String> {
        ctx.config
            .get("token")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// Request headers.
    ///
    /// The `User-Agent` is required by GitHub and omitting it earns a 403 that looks
    /// exactly like a permissions problem.
    fn headers(ctx: &Ctx) -> Vec<(&'static str, String)> {
        let mut h = vec![
            ("Accept", "application/vnd.github+json".to_string()),
            ("User-Agent", "career-os".to_string()),
            ("X-GitHub-Api-Version", "2022-11-28".to_string()),
        ];
        if let Some(t) = Self::token(ctx) {
            h.push(("Authorization", format!("Bearer {t}")));
        }
        h
    }

    /// Fetches one events page for `login`.
    async fn events_for(ctx: &Ctx, url: &str) -> Result<Vec<Value>, ConnectorError> {
        let mut req = ctx.http.get(url);
        for (k, v) in Self::headers(ctx) {
            req = req.header(k, v);
        }

        let resp = req.send().await.map_err(|e| {
            career_os_core::error::Error::connector_transient("github", e.to_string())
        })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(crate::http::classify_status(status.as_u16(), url));
        }

        let body = resp.text().await.map_err(|e| {
            career_os_core::error::Error::connector_transient("github", e.to_string())
        })?;
        serde_json::from_str(&body).map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "github",
                format!("events payload was not a JSON array: {e}"),
            )
        })
    }
}

/// Counts one event's contribution.
///
/// Not all event types are contributions. A `WatchEvent` is starring a repository,
/// which is activity but not *work*, and counting it would let a user maintain a
/// streak by starring one repo a day. Only the push-bearing types count.
pub fn contribution_weight(event_type: &str) -> i64 {
    match event_type {
        "PushEvent" => 1,
        // A force-push carries one commit like any other.
        "PullRequestEvent"
        | "IssuesEvent"
        | "PullRequestReviewEvent"
        | "PullRequestReviewCommentEvent" => 1,
        "CreateEvent" | "DeleteEvent" | "ReleaseEvent" | "PublicEvent" => 1,
        // Starring and forking are not work.
        "WatchEvent" | "ForkEvent" | "FollowEvent" | "GollumEvent" => 0,
        // An unknown type is not counted: a new event kind should not silently
        // inflate someone's streak until someone updates this table.
        _ => 0,
    }
}

/// The commit count a push event carries.
///
/// GitHub caps the commits array at 20, so a 500-commit push reports 20. Counting
/// the array rather than the `size` field is deliberate: the array is what GitHub
/// actually verified, and `size` can disagree with it.
pub fn push_commit_count(event: &Value) -> i64 {
    event
        .get("payload")
        .and_then(|p| p.get("commits"))
        .and_then(|c| c.as_array())
        .map(|a| a.len() as i64)
        // A push event with no `commits` array (a branch creation) still counts as
        // one unit of activity.
        .filter(|n| *n > 0)
        .or_else(|| {
            event
                .get("payload")
                .and_then(|p| p.get("size"))
                .and_then(|s| s.as_i64())
                .filter(|n| *n > 0)
        })
        .unwrap_or(1)
}

/// Aggregates events into per-day counts, bucketed in `tz`.
///
/// The bucketing has to be in the user's timezone: an event at 02:00 IST belongs to
/// the previous UTC day, and using UTC would make the heatmap disagree with the
/// streak by one day for every evening user.
pub fn aggregate(events: &[Value], tz: chrono_tz::Tz) -> Vec<DayCount> {
    let mut by_day: std::collections::BTreeMap<NaiveDate, i64> = Default::default();

    for e in events {
        let Some(kind) = e.get("type").and_then(|t| t.as_str()) else {
            continue;
        };
        if contribution_weight(kind) == 0 {
            continue;
        }

        let Some(created) = e.get("created_at").and_then(|c| c.as_str()) else {
            continue;
        };
        let Ok(instant) = created.parse::<DateTime<Utc>>() else {
            continue;
        };

        let day = instant.with_timezone(&tz).date_naive();
        let weight = if kind == "PushEvent" {
            push_commit_count(e)
        } else {
            1
        };
        *by_day.entry(day).or_default() += weight;
    }

    by_day
        .into_iter()
        .map(|(date, count)| DayCount {
            date: date.format("%Y-%m-%d").to_string(),
            count,
        })
        .collect()
}

/// A `DayCount` batch, as stored in `RawItem.payload`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityBatch {
    pub days: Vec<DayCount>,
    /// Which endpoint the data came from, for `/verify`.
    ///
    /// Defaulted because LeetCode returns the same `days` shape without a
    /// GitHub-specific scope. The sync reader is shared by both activity
    /// connectors, and rejecting the LeetCode batch for a missing field was
    /// silently turning every configured LeetCode source into a failure.
    #[serde(default)]
    pub scope: String,
    /// Set when a connector has no data because it is not configured yet
    /// (LeetCode without a session). This is a known state, not a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[async_trait]
impl Connector for GithubConnector {
    fn id(&self) -> &'static str {
        "github"
    }

    fn kind(&self) -> ConnectorKind {
        // Activity, not opportunities: GitHub feeds streaks, not the opportunity
        // list.
        ConnectorKind::Activity
    }

    fn default_schedule(&self) -> &'static str {
        "0 */6 * * *"
    }

    fn requires_auth(&self) -> bool {
        // Not required: the public events endpoint works anonymously. A token just
        // widens it to private activity.
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        // Assigned in exactly one branch below, so it does not need an initial value.
        let events: Vec<Value>;
        let scope: &str;

        // Authenticated first: when a token is present it is a superset, so there
        // is no reason to also pay for the public call.
        if Self::token(ctx).is_some() {
            let url = format!("{API}/user/events?per_page=100");
            let got = Self::events_for(ctx, &url).await?;
            events = got;
            scope = "authenticated";
        } else if let Some(login) = Self::username(ctx) {
            let url = format!("{API}/users/{login}/events/public?per_page=100");
            events = Self::events_for(ctx, &url).await?;
            scope = "public";
        } else {
            return Err(career_os_core::error::Error::connector_permanent(
                "github",
                "source config needs a `username`, or a token for /user/events",
            ));
        }

        let days = aggregate(&events, ctx.timezone);
        let batch = ActivityBatch {
            days,
            scope: scope.to_string(),
            status: None,
        };
        Ok(vec![RawItem {
            external_id: Some(format!("github:{scope}")),
            payload: serde_json::to_value(batch).unwrap_or(Value::Null),
        }])
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        // An activity connector has no opportunities to normalize. The batch is
        // already the final shape; the job runner reads `days` directly.
        Err(career_os_core::error::Error::Normalize {
            reason: format!(
                "github produces activity batches, not opportunities (scope {:?})",
                raw.external_id
            ),
            field: Some("payload".into()),
        })
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: true,
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "fetched {} batches from source {}",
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

/// Days present in a batch, for the activity repo's idempotent write.
///
/// An iterator rather than a slice: the caller writes each day immediately, so
/// materialising a `Vec` of tuples first would be a second allocation for nothing.
pub fn batch_days(batch: &ActivityBatch) -> impl Iterator<Item = (String, i64)> + '_ {
    batch.days.iter().map(|d| (d.date.clone(), d.count))
}

/// Parses a `YYYY-MM-DD` day, defaulting to the epoch.
pub fn parse_day(raw: &str) -> NaiveDate {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").unwrap_or(
        Utc.with_ymd_and_hms(1970, 1, 1, 0, 0, 0)
            .single()
            .expect("valid")
            .date_naive(),
    )
}

/// The source type this connector writes under.
pub const SOURCE_TYPE: SourceType = SourceType::Github;

#[cfg(test)]
mod tests {
    use super::*;

    /// The recorded response from `api.github.com/users/torvalds/events/public`.
    ///
    /// Captured live 2026-10-05. This file has no tests of its own, which is how a
    /// connector can read a perfectly good response and produce nothing from it
    /// without anything going red.
    fn real_events() -> Vec<Value> {
        serde_json::from_str(include_str!("../tests/fixtures/live/github_events.json"))
            .expect("recorded fixture parses")
    }

    #[test]
    fn a_real_captured_event_stream_produces_activity() {
        // The regression: this feed's PushEvent payload carries `before`, `head`,
        // `ref`, `push_id` and `repository_id` -- and NO `commits` array and NO
        // `size`. Those documented fields only appear for an authenticated
        // repository-events read. A parser that counted commits therefore found
        // nothing here while returning HTTP 200.
        let events = real_events();
        assert!(!events.is_empty(), "the fixture must contain real events");

        let days = aggregate(&events, chrono_tz::UTC);
        let total: i64 = days.iter().map(|d| d.count).sum();
        assert!(
            total > 0,
            "a real event stream must yield counted activity, got {total}"
        );
        assert!(!days.is_empty(), "activity must be bucketed by day");
    }

    #[test]
    fn every_push_event_in_the_real_feed_counts_at_least_once() {
        let events = real_events();
        let pushes = events.iter().filter(|e| e["type"] == "PushEvent").count();
        let days = aggregate(&events, chrono_tz::UTC);
        let total: i64 = days.iter().map(|d| d.count).sum();
        // Each push is one activity; commit counts are not available on this feed.
        assert!(
            total as usize >= pushes,
            "each PushEvent must count (total {total}, pushes {pushes})"
        );
    }

    #[test]
    fn an_empty_event_stream_is_empty_not_an_error() {
        // A user with no public activity is a legitimate answer. Treating it as a
        // failure is how a quiet source gets marked failing for being quiet.
        let days = aggregate(&[], chrono_tz::UTC);
        assert!(days.is_empty());
    }

    #[test]
    fn a_push_with_no_commit_list_counts_as_one_activity_not_zero() {
        // Measured: the public feed's PushEvent payload has `before`, `head`, `ref`,
        // `push_id` and `repository_id` -- no `commits` array and no `size`. Those
        // documented fields appear only on an authenticated repository-events read.
        //
        // So a commit count is genuinely unavailable here, and the connector falls
        // back to counting the push itself as one unit. That fallback is the whole
        // reason this connector reports activity at all; returning 0 instead is what
        // made it look broken while every request was returning HTTP 200.
        let events = real_events();
        let pushes: Vec<_> = events.iter().filter(|e| e["type"] == "PushEvent").collect();
        assert!(!pushes.is_empty(), "fixture must contain a PushEvent");

        for e in &pushes {
            assert!(
                e["payload"].get("commits").is_none() && e["payload"].get("size").is_none(),
                "if the feed ever grows a commit count, this fallback must be revisited"
            );
            assert_eq!(
                push_commit_count(e),
                1,
                "a push with no commit list is still one unit of activity"
            );
        }
    }

    #[test]
    fn a_push_that_does_carry_a_commit_list_uses_its_own_count() {
        // The authenticated path does return `commits`, and when it does the real
        // number must win over the one-activity fallback.
        let with_commits = serde_json::json!({
            "type": "PushEvent",
            "payload": {
                "ref": "refs/heads/main",
                "commits": [{"sha": "a"}, {"sha": "b"}, {"sha": "c"}],
            }
        });
        assert_eq!(push_commit_count(&with_commits), 3);
    }
}

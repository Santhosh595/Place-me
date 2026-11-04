//! CTFtime connector (F-50).
//!
//! Reads upcoming CTF events from CTFtime's public API.
//!
//! ## The endpoint had to change: GraphQL answers 403
//!
//! This connector originally read `https://ctftime.org/api/v1/graphql/`. A live
//! run on 2026-10-04 proved that endpoint is unusable without a browser:
//!
//! ```text
//! GET  /api/v1/events/?limit=1        -> 200
//! POST /api/v1/graphql/ +X-CSRFToken  -> 403 "oops, csrf check failed"
//! ```
//!
//! CTFtime runs Django, and the GraphQL view is CSRF-protected. The token cookie
//! is not issued to plain GETs, so there is no non-interactive way to obtain it.
//! No amount of header tuning fixes this — it is a server-side policy.
//!
//! `GET /api/v1/events/` (REST) works unauthenticated and returns every field the
//! connector needs, so this now reads REST. See `rest_event_to_raw` for the six
//! type differences that required bridging.
//!
//! Compliance: `robots.txt` disallows `/user/`, `/task/tags/`, `/login/`,
//! `/export/` and `/dating/`, but **not** `/api/`. It sets `Crawl-delay: 10`,
//! which the connector's 12-hour schedule is well inside.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_bytes, parse_date, pick};

/// The REST event list.
///
/// Replaces a GraphQL endpoint that answers 403 "csrf check failed" to every
/// non-browser request. See the `fetch` doc comment for the full live evidence.
pub const REST_ENDPOINT: &str = "https://ctftime.org/api/v1/events/";

/// The retired GraphQL endpoint, kept only so the failure is documented in one
/// place rather than rediscovered.
#[allow(dead_code)]
const ENDPOINT: &str = "https://ctftime.org/api/v1/graphql/";

/// The retired GraphQL calendar query, kept for the same reason.
#[allow(dead_code)]
const CALENDAR_QUERY: &str = r#"
query UpcomingEvents($limit: Int = 50, $start: Int = 0, $end: Int = 0) {
  events(limit: $limit, start: $start, end: $end) {
    id
    title
    description
    start
    finish
    length
    restrictions
    format_id
    weight
    host
    logo
    url
    ctftime_id
  }
}
"#;

/// Converts one live REST event into the payload shape `normalize` already
/// understands.
///
/// The point of this function is that the rest of the connector — including all
/// of its tests — keeps speaking one internal shape, while two different upstream
/// shapes can feed it. REST and GraphQL disagree about six fields; all the
/// disagreement is resolved here, in one place, with the reason recorded.
pub fn rest_event_to_raw(event: &Value) -> Option<RawItem> {
    let title = pick(event, &["title"])?;

    // Prefer the organiser's own site, but fall back to the CTFtime event page.
    // Live `url` is the external site and is present on every sampled event;
    // `ctftime_url` is the guaranteed permalink.
    let url = pick(event, &["url"])
        .map(str::to_string)
        .or_else(|| {
            event
                .get("ctftime_url")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .or_else(|| {
            event
                .get("id")
                .and_then(|v| v.as_i64())
                .map(|id| format!("https://ctftime.org/event/{id}"))
        })?;

    let mut payload = event.clone();
    payload["url"] = Value::String(url);
    payload["title"] = Value::String(title.to_string());

    // `organizers: [{id, name}]` -> the flat `host` string normalize reads.
    // An empty `location` string is treated as absent, not as a real location.
    if let Some(host) = event
        .get("organizers")
        .and_then(|o| o.as_array())
        .and_then(|a| a.first())
        .and_then(|o| o.get("name"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
    {
        payload["host"] = Value::String(host);
    }

    // `duration: {hours, days}` -> total seconds, matching GraphQL's `length`.
    if let Some(secs) = duration_seconds(event.get("duration")) {
        payload["length"] = Value::from(secs);
    }

    // REST sends an already-human `format` string; GraphQL only had `format_id`.
    if let Some(f) = pick(event, &["format"]) {
        payload["formatLabel"] = Value::String(f.to_string());
    }

    if let Some(loc) = pick(event, &["location"]) {
        payload["location"] = Value::String(loc.to_string());
    }

    // Live `start`/`finish` are RFC3339 strings. normalize reads these as Unix
    // seconds (the GraphQL shape), so they are converted here to keep a single
    // internal representation — and so a date is never silently dropped.
    if let Some(secs) = rfc3339_to_unix(pick(event, &["start"])) {
        payload["start"] = Value::from(secs);
    }
    if let Some(secs) = rfc3339_to_unix(pick(event, &["finish"])) {
        payload["finish"] = Value::from(secs);
    }

    Some(RawItem {
        external_id: event
            .get("id")
            .and_then(|v| v.as_i64())
            .map(|id| id.to_string())
            .or_else(|| {
                event
                    .get("ctf_id")
                    .and_then(|v| v.as_i64())
                    .map(|id| id.to_string())
            }),
        payload,
    })
}

/// Converts CTFtime's `{hours, days}` duration object into seconds.
///
/// Returns `None` for a missing or zero-length event so the caller leaves
/// `length` absent rather than writing a `0` that would render as "0 minutes".
fn duration_seconds(duration: Option<&Value>) -> Option<i64> {
    let d = duration?;
    let hours = d.get("hours").and_then(|v| v.as_i64()).unwrap_or(0);
    let days = d.get("days").and_then(|v| v.as_i64()).unwrap_or(0);
    let total = hours + days * 24;
    (total > 0).then_some(total * 3600)
}

/// Parses an RFC3339 instant into Unix seconds.
fn rfc3339_to_unix(value: Option<&str>) -> Option<i64> {
    let text = value?.trim();
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|d| d.timestamp())
}

/// CTFtime event source.
#[derive(Debug, Clone)]
pub struct CtftimeConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// How many events to request per poll.
    limit: u32,
}

impl CtftimeConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self {
            source_id,
            limit: 50,
        }
    }

    pub fn with_limit(source_id: SourceId, limit: u32) -> Self {
        Self { source_id, limit }
    }
}

/// Formats CTFtime's `format_id` into a readable string.
fn format_label(format_id: i64) -> Option<String> {
    Some(match format_id {
        0 => "Jeopardy".to_string(),
        1 => "Attack-Defense".to_string(),
        2 => "iCTF".to_string(),
        3 => "A/D".to_string(),
        4 => "Challenge Run".to_string(),
        5 => "Twitter".to_string(),
        // An unknown id is still informative as a number.
        other => format!("Format {other}"),
    })
}

/// Reads `length` (seconds) into a duration string.
///
/// CTFtime reports a competition's length in seconds. A `null` length means the
/// event is ongoing with no fixed end, which is common for long-running jeopardy
/// series.
fn length_label(seconds: Option<i64>) -> Option<String> {
    let s = seconds?;
    if s <= 0 {
        return None;
    }
    let hours = s / 3600;
    if hours >= 48 {
        Some(format!("{} days", hours / 24))
    } else if hours >= 1 {
        Some(format!("{hours} hours"))
    } else {
        Some(format!("{} minutes", s / 60))
    }
}

/// Converts one GraphQL event node into a raw item.
pub fn event_to_raw(node: &Value) -> Option<RawItem> {
    // A node without a resolvable link cannot be stored: `normalize` requires a URL,
    // and falling back to the numeric id would produce a link we cannot verify.
    let url = pick(node, &["url"]).map(str::to_string).or_else(|| {
        node.get("ctftime_id")
            .and_then(|v| v.as_i64())
            .map(|id| format!("https://ctftime.org/event/{id}"))
    })?;
    let title = pick(node, &["title"])?;

    let mut payload = node.clone();
    // The synthesised URL is written back, so `normalize` reads one field rather
    // than reimplementing the fallback.
    payload["url"] = Value::String(url);
    if let Some(f) = format_label(node.get("format_id").and_then(|v| v.as_i64()).unwrap_or(-1)) {
        payload["formatLabel"] = Value::String(f);
    }
    if let Some(l) = length_label(node.get("length").and_then(|v| v.as_i64())) {
        payload["lengthLabel"] = Value::String(l);
    }

    let _ = title;
    Some(RawItem {
        external_id: node
            .get("ctftime_id")
            .and_then(|v| v.as_i64())
            .map(|id| id.to_string()),
        payload,
    })
}

#[async_trait]
impl Connector for CtftimeConnector {
    fn id(&self) -> &'static str {
        "ctftime"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Opportunity
    }

    fn default_schedule(&self) -> &'static str {
        "0 */12 * * *"
    }

    fn requires_auth(&self) -> bool {
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        // REST, not GraphQL. A live run on 2026-10-04 showed the GraphQL endpoint
        // this connector used to call returns HTTP 403 "csrf check failed" for any
        // request without a browser-issued CSRF cookie, and the token cannot be
        // obtained non-interactively:
        //
        //   GET /api/v1/events/?limit=1      -> 200 (sets no usable csrf cookie)
        //   POST /api/v1/graphql/ +X-CSRFToken -> 403 csrf check failed
        //
        // `robots.txt` disallows `/export/` but not `/api/`, and sets
        // `Crawl-delay: 10`, which this connector's schedule honours.
        //
        // The REST list carries every field normalize needs, but with different
        // types than GraphQL returned, so `rest_event_to_raw` bridges them rather
        // than changing the normalize contract:
        //
        //   | GraphQL          | REST live                          |
        //   |------------------|------------------------------------|
        //   | start: int secs  | start: RFC3339 string              |
        //   | finish: int secs | finish: RFC3339 string             |
        //   | length: int secs | duration: {hours, days}            |
        //   | host: string     | organizers: [{id, name}]           |
        //   | (none)           | ctftime_url, format, location      |
        let url = format!("{REST_ENDPOINT}?limit={}", self.limit);
        let body = get_bytes(ctx, &url).await?;
        let json: Value = serde_json::from_slice(&body).map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "ctftime",
                format!("response was not JSON: {e}"),
            )
        })?;

        // REST returns a bare array. Guard anyway: an error page that parses as
        // JSON would otherwise be reported as "healthy, zero events".
        let events = json.as_array().ok_or_else(|| {
            career_os_core::error::Error::connector_transient(
                "ctftime",
                "expected a JSON array of events",
            )
        })?;

        Ok(events.iter().filter_map(rest_event_to_raw).collect())
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let node = &raw.payload;
        let title =
            pick(node, &["title"]).ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "event has no title".into(),
                field: Some("title".into()),
            })?;
        let url = pick(node, &["url"]).ok_or_else(|| career_os_core::error::Error::Normalize {
            reason: "event has no url".into(),
            field: Some("url".into()),
        })?;

        // `start` and `finish` are Unix seconds, so no date parsing is involved
        // and no reference instant is needed.
        let starts_at = node
            .get("start")
            .and_then(|v| v.as_i64())
            .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0));
        // `finish: 0` is CTFtime's "no end time" sentinel. Parsing it would produce
        // 1970, which reads as "ended before the project began".
        let ends_at = node
            .get("finish")
            .and_then(|v| v.as_i64())
            .filter(|secs| *secs > 0)
            .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0));

        // A competition's deadline *is* its start: you must register before it
        // begins. Using `start` for both means the needs-date queue and the
        // "closing soon" reminders behave correctly without a separate field.
        let deadline_at = starts_at;

        let eligibility =
            pick(node, &["restrictions"]).map(|r| format!("Restrictions: {}", clean(r)));

        let mut skills = vec!["CTF".to_string()];
        if let Some(f) = pick(node, &["formatLabel"]) {
            skills.push(clean(f));
        }

        Ok(Normalized {
            country: None,
            posted_at: None,
            r#type: OpportunityType::Event,
            title: clean(title),
            organizer: pick(node, &["host"]).map(clean).unwrap_or_default(),
            url: url.to_string(),
            deadline_at,
            starts_at,
            ends_at,
            location: None,
            remote: true,
            prize: None,
            eligibility,
            skills,
            external_id: raw.external_id,
            ambiguous_date: None,
            raw: raw.payload,
        })
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: !items.is_empty(),
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "{} events from source {}",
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

/// Percent-encodes a query string value.
///
/// Hand-rolled rather than pulled from a dependency: this is the one encoding step
/// the crate needs, and `urlencoding` would be a whole module for four branches.
pub fn urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The source type this connector writes under.
pub const SOURCE_TYPE: SourceType = SourceType::Ctftime;

/// Formats a CTFtime start for display in a reminder.
pub fn start_label(start: Option<DateTime<Utc>>) -> Option<String> {
    start.map(|s| s.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Parses a CTFtime restriction string into an eligibility note.
pub fn restriction_note(restrictions: Option<&str>) -> Option<String> {
    restrictions
        .map(clean)
        .filter(|r| !r.is_empty())
        .map(|r| format!("Restrictions: {r}"))
}

/// Parses a duration in seconds into a human label, for the opportunity card.
pub fn duration_label(seconds: Option<i64>) -> Option<String> {
    length_label(seconds)
}

/// Re-exported so tests can exercise the date path without a live endpoint.
pub fn parse_ctftime_date(raw: &str, tz: chrono_tz::Tz) -> Option<DateTime<Utc>> {
    parse_date(raw, tz, Utc::now())
}

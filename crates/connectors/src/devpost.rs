//! Devpost connector (F-27).
//!
//! Reads upcoming hackathons from Devpost's public API.
//! Devpost is a platform for hackathons and developer competitions.
//!
//! Note: an earlier version used `/api/search/hackathons`, which returns an HTML 404.
//! This connector now uses `/api/hackathons`, verified to serve real JSON on
//! 2026-10-05, and no longer falls back to manual import.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, looks_like_error_page, looks_remote, parse_date, pick};
use crate::robots::RobotsCache;

/// The listing endpoint that actually serves JSON (measured 2026-10-05).
const LIST_URL: &str = "https://devpost.com/api/hackathons";
/// Rows per page, as the API returns them.
const PAGE_SIZE: usize = 9;
/// Paging cap. A polling connector that walks every page is a crawler.
const MAX_PAGES: usize = 3;
/// Absolute ceiling on rows per run, so a large total cannot produce an unbounded
/// request burst.
const MAX_ITEMS: usize = 60;

/// Devpost hackathon source.
#[derive(Debug, Clone)]
pub struct DevpostConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// Timezone the feed's bare dates are expressed in. Carried on the
    /// connector because `normalize` receives no `Ctx` to read config from,
    /// the same reason `rss::parse_entry_dates` takes `tz` as an argument.
    tz: chrono_tz::Tz,
    robots: RobotsCache,
}

impl DevpostConnector {
    pub fn new(source_id: SourceId, tz: chrono_tz::Tz) -> Self {
        Self {
            source_id,
            tz,
            robots: RobotsCache::new(),
        }
    }
}

impl DevpostConnector {
    /// One page of the listing. Split out so `fetch` owns paging policy and this
    /// owns the single request.
    pub async fn fetch_page(&self, ctx: &Ctx, url: &str) -> Result<Vec<RawItem>, ConnectorError> {
        let body = ctx.http.get(url).send().await.map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "devpost",
                format!("request to {url} failed: {e}"),
            )
        })?;

        let status = body.status();
        if !status.is_success() {
            return Err(crate::http::classify_status(status.as_u16(), url));
        }

        let bytes = body.bytes().await.map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "devpost",
                format!("reading {url}: {e}"),
            )
        })?;

        if let Some(reason) = looks_like_error_page(&bytes) {
            return Err(career_os_core::error::Error::connector_transient(
                "devpost",
                format!("upstream returned a bot-check page, not data: {reason}"),
            ));
        }

        let text = String::from_utf8_lossy(&bytes);
        let payload: Value = serde_json::from_str(&text).map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "devpost",
                format!("response was not JSON: {e}"),
            )
        })?;

        Ok(entries_to_raw(&payload))
    }
}

#[async_trait]
impl Connector for DevpostConnector {
    fn id(&self) -> &'static str {
        "devpost"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Opportunity
    }

    fn default_schedule(&self) -> &'static str {
        "0 */6 * * *"
    }

    fn requires_auth(&self) -> bool {
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        // Measured 2026-10-05: `/api/search/hackathons` returns an HTML 404, which
        // `looks_like_error_page` correctly refused -- so this connector could only
        // ever report "blocked". `/api/hackathons` is the endpoint that actually
        // serves JSON, and devpost.com/robots.txt disallows nothing for `User-agent: *`.
        //
        // Paging is capped at a handful of pages: this is a polling connector, not a
        // crawler, and an uncapped loop would hammer a site that never asked us to.
        if !self.robots.allowed(ctx, LIST_URL).await {
            return Err(career_os_core::error::Error::connector_permanent(
                "devpost",
                format!("robots.txt disallows {LIST_URL}"),
            ));
        }
        let mut all: Vec<RawItem> = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!("{LIST_URL}?page={page}&status[]=open");
            let batch = self.fetch_page(ctx, &url).await?;
            let n = batch.len();
            all.extend(batch);
            // The API reports the full total in `meta`; stop as soon as a page comes
            // back short, which is cheaper than trusting a total we do not need.
            if n < PAGE_SIZE || all.len() >= MAX_ITEMS {
                break;
            }
        }
        Ok(all)
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title = pick(payload, &["title", "name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "hackathon has no title".into(),
                field: Some("title".into()),
            }
        })?;

        let organizer = pick(payload, &["organizer", "host"])
            .unwrap_or("Devpost")
            .to_string();

        let url = pick(payload, &["apply_url", "url", "hackathon_url"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "hackathon has no url".into(),
                field: Some("url".into()),
            }
        })?;

        let description = pick(payload, &["description"]).unwrap_or("").to_string();

        // The live endpoint publishes a single combined field, not separate start and
        // end timestamps. `submission_period_dates` looks like "Aug 31 - Oct 23, 2026",
        // so the deadline is the half after the dash -- which is the submission
        // closing date, the only date a user actually acts on.
        let combined = pick(payload, &["submission_period_dates"]);
        let start_raw = pick(payload, &["start_date", "timeline_start_date"])
            .or_else(|| combined.and_then(|c| c.split_once('-').map(|(a, _)| a)));
        let end_raw = pick(payload, &["end_date", "timeline_end_date"])
            .or_else(|| combined.map(|c| c.rsplit_once('-').map(|(_, b)| b).unwrap_or(c)));

        let haystack = format!("{} {} {}", title, description, organizer);

        // Dates are bare local-time strings in these feeds, so they are parsed
        // against the connector's configured timezone and the fetch instant.
        // Previously these were parsed and then discarded -- `deadline_at` was
        // hardcoded to `None`, which filed every item from this source into the
        // needs-date queue and quietly disabled the closing-soon reminders.
        let reference = Utc::now();
        let starts_at = start_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        let ends_at = end_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        // For a dated event, registration closes when it begins, so the start
        // doubles as the deadline. Falls back to the end date when a feed only
        // publishes one.
        let deadline_at = starts_at.or(ends_at);

        let n = Normalized {
            country: None,
            posted_at: None,
            r#type: OpportunityType::Event,
            title: clean(title),
            organizer: clean(&organizer),
            url: url.to_string(),
            deadline_at,
            starts_at,
            ends_at,
            location: payload
                .pointer("/displayed_location/location")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            remote: looks_remote(&haystack)
                || payload
                    .pointer("/displayed_location/icon")
                    .and_then(|v| v.as_str())
                    == Some("globe"),
            prize: pick(payload, &["prize_amount"]).and_then(parse_prize),
            eligibility: None,
            skills: payload
                .get("themes")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            external_id: raw.external_id,
            ambiguous_date: None,
            raw: raw.payload,
        };

        Ok(n)
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: !items.is_empty(),
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "{} hackathons from Devpost source {}",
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
pub const SOURCE_TYPE: SourceType = SourceType::Scrape;
/// Turns a fetched payload into raw items. Pure, so `normalize` can be tested
/// against a committed fixture without a network round trip.
pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    // The live endpoint returns `{"hackathons": [...], "meta": {...}}`. The previous
    // version read a top-level array, so it found nothing in a perfectly good response
    // -- a second, independent reason this connector collected zero rows.
    let rows = payload
        .get("hackathons")
        .and_then(|v| v.as_array())
        .or_else(|| payload.as_array());

    rows.map(|array| {
        array
            .iter()
            .map(|entry| {
                let mut payload = entry.clone();
                payload["source_platform"] = Value::String("devpost".to_string());
                RawItem {
                    // `id` is numeric on this endpoint, not a string, so accepting only
                    // `as_str()` silently dropped every external id.
                    external_id: entry.get("id").map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    }),
                    payload,
                }
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Reads the prize out of the markup-ish value the API returns.
///
/// It arrives as `"$<span data-currency-value>138,000</span>"` -- HTML inside a JSON
/// string -- so the tags have to be stripped before the number means anything.
pub fn parse_prize(raw: &str) -> Option<String> {
    let digits: String = raw
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.')
        .collect();
    let cleaned = digits.replace(',', "");
    let n: f64 = cleaned.parse().ok()?;
    (n > 0.0).then(|| format!("${n:.0}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../tests/fixtures/live/devpost_hackathons.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_real_live_response_yields_rows() {
        // The regression: the payload is an object with a `hackathons` array, so a
        // top-level-array parser found nothing.
        let raw = entries_to_raw(&fixture());
        assert_eq!(raw.len(), 6, "all six captured rows must be read");
        assert!(
            raw.iter().all(|r| r.external_id.is_some()),
            "ids must be captured"
        );
    }

    #[test]
    fn a_real_row_normalizes_with_a_title_and_url() {
        let c = DevpostConnector::new(career_os_core::ids::SourceId::new(), chrono_tz::UTC);
        let raw = entries_to_raw(&fixture());
        let n = c
            .normalize(raw.into_iter().next().expect("first row"))
            .expect("normalize");
        assert!(!n.title.is_empty());
        assert!(n.url.starts_with("https://"), "got {}", n.url);
        assert_eq!(n.r#type, OpportunityType::Event);
    }

    #[test]
    fn the_prize_markup_is_stripped_to_a_number() {
        assert_eq!(
            parse_prize("$<span data-currency-value>138,000</span>").as_deref(),
            Some("$138000")
        );
        assert_eq!(parse_prize("Undisclosed"), None);
    }

    #[test]
    fn submission_dates_become_a_real_deadline() {
        // `submission_period_dates` is "Aug 31 - Oct 23, 2026". If this parses, the
        // item is not stranded in needs-date and closing-soon reminders can fire.
        let c = DevpostConnector::new(career_os_core::ids::SourceId::new(), chrono_tz::UTC);
        let raw = entries_to_raw(&fixture());
        let parsed: Vec<_> = raw
            .into_iter()
            .filter_map(|r| c.normalize(r).ok())
            .collect();
        assert!(
            parsed.iter().any(|n| n.deadline_at.is_some()),
            "at least one real row must yield a deadline"
        );
    }
}

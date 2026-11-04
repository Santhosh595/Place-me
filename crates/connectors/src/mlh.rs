//! MLH connector (F-27).
//!
//! MLH's documented API (`https://api.mlh.com/v2/hackathons`) returns 401
//! without a partner token, which is why this source used to fail. The public
//! season page is a normal Inertia app: it embeds the server props in a
//! `<script data-page="app" type="application/json">` block, including
//! `props.upcomingEvents`. That HTML is the primary source now, so the
//! connector needs no credential.
//!
//! `https://mlh.io/events` redirects to the active season. If that page ever
//! moves, the connector retries the explicit current/next season paths.
//!
//! The page needs a browser User-Agent: MLH's edge returns a 302 for generic
//! agent strings even when the HTML itself is public.

use async_trait::async_trait;
use chrono::{Datelike, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, looks_remote, parse_date, pick};

const EVENTS_URL: &str = "https://mlh.io/events";
const BROWSER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131 Safari/537.36";

/// MLH hackathon source.
#[derive(Debug, Clone)]
pub struct MLHConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// Timezone bare feed dates are expressed in. `normalize` receives no `Ctx`
    /// to read config from, the same reason `rss::parse_entry_dates` takes `tz`.
    tz: chrono_tz::Tz,
}

impl MLHConnector {
    pub fn new(source_id: SourceId, tz: chrono_tz::Tz) -> Self {
        Self { source_id, tz }
    }
}

#[async_trait]
impl Connector for MLHConnector {
    fn id(&self) -> &'static str {
        "mlh"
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
        let mut last_error: Option<ConnectorError> = None;
        for url in candidate_urls() {
            match fetch_page(ctx, &url).await {
                Ok(raws) if !raws.is_empty() => return Ok(raws),
                Ok(_) => {
                    last_error = Some(career_os_core::error::Error::connector_transient(
                        "mlh",
                        format!("{url} embedded no upcoming events"),
                    ));
                }
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| {
            career_os_core::error::Error::connector_transient(
                "mlh",
                "no MLH season page could be read",
            )
        }))
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title = pick(payload, &["title", "name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "hackathon has no title".into(),
                field: Some("title".into()),
            }
        })?;

        let organizer = pick(payload, &["organizer", "host", "event_organizer"])
            .unwrap_or("MLH")
            .to_string();

        let url = pick(
            payload,
            &[
                "websiteUrl",
                "website_url",
                "apply_url",
                "url",
                "hackathon_url",
                "website",
            ],
        )
        .map(|url| {
            if url.starts_with('/') {
                format!("https://mlh.io{url}")
            } else {
                url.to_string()
            }
        })
        .ok_or_else(|| career_os_core::error::Error::Normalize {
            reason: "hackathon has no url".into(),
            field: Some("url".into()),
        })?;

        let description = pick(payload, &["description", "summary", "tagline"])
            .unwrap_or("")
            .to_string();

        let start_raw = pick(
            payload,
            &[
                "startsAt",
                "starts_at",
                "start_date",
                "start",
                "timeline_start_date",
            ],
        );
        let end_raw = pick(
            payload,
            &["endsAt", "ends_at", "end_date", "end", "timeline_end_date"],
        );

        let reference = Utc::now();
        let starts_at = start_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        let ends_at = end_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        let deadline_at = starts_at.or(ends_at);

        let location = pick(payload, &["location", "venueAddress", "venue_address"]).map(clean);
        let format = pick(payload, &["formatType", "format_type"]).unwrap_or("");
        let haystack = format!("{} {} {}", title, description, organizer);
        let remote = format.eq_ignore_ascii_case("online") || looks_remote(&haystack);

        Ok(Normalized {
            country: None,
            posted_at: None,
            r#type: OpportunityType::Event,
            title: clean(title),
            organizer: clean(&organizer),
            url,
            deadline_at,
            starts_at,
            ends_at,
            location,
            remote,
            prize: None,
            eligibility: None,
            skills: Vec::new(),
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
                    "{} hackathons from MLH source {}",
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

fn candidate_urls() -> Vec<String> {
    let year = Utc::now().year();
    vec![
        EVENTS_URL.to_string(),
        format!("https://mlh.io/seasons/{}/events", year + 1),
        format!("https://mlh.io/seasons/{year}/events"),
    ]
}

async fn fetch_page(ctx: &Ctx, url: &str) -> Result<Vec<RawItem>, ConnectorError> {
    let response = ctx
        .http
        .get(url)
        .header("User-Agent", BROWSER_AGENT)
        .header("Accept", "text/html,application/xhtml+xml")
        .send()
        .await
        .map_err(|e| {
            career_os_core::error::Error::connector_transient(
                "mlh",
                format!("request to {url} failed: {e}"),
            )
        })?;

    let status = response.status();
    if !status.is_success() {
        return Err(crate::http::classify_status(status.as_u16(), url));
    }

    let bytes = response.bytes().await.map_err(|e| {
        career_os_core::error::Error::connector_transient("mlh", format!("reading {url}: {e}"))
    })?;

    // HTML is the expected shape here, so the generic "HTML where structured
    // data was expected" guard must not run. A Cloudflare interstitial simply
    // has no `data-page` block and is reported by the parser below.
    let html = String::from_utf8_lossy(&bytes);
    let payload = extract_data_page(&html).ok_or_else(|| {
        career_os_core::error::Error::connector_transient(
            "mlh",
            format!("{url} had no Inertia data-page JSON"),
        )
    })?;
    Ok(entries_to_raw(&payload))
}

/// Finds the Inertia server-props block without depending on attribute order.
pub fn extract_data_page(html: &str) -> Option<Value> {
    let mut cursor = 0;
    while let Some(offset) = html[cursor..].find("<script") {
        let start = cursor + offset;
        let end = start + html[start..].find("</script>")?;
        let tag = &html[start..end];
        if tag.contains("data-page=\"app\"") && tag.contains("application/json") {
            let body = tag.find('>').map(|i| &tag[i + 1..])?;
            return serde_json::from_str(body.trim()).ok();
        }
        cursor = end + "</script>".len();
    }
    None
}

/// The source type this connector writes under.
pub const SOURCE_TYPE: SourceType = SourceType::Scrape;

/// Turns the Inertia props (or the old flat API array) into raw items.
pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    let rows = payload
        .pointer("/props/upcomingEvents")
        .and_then(Value::as_array)
        .or_else(|| {
            payload
                .pointer("/props/pastEvents")
                .and_then(Value::as_array)
        })
        .or_else(|| payload.get("upcomingEvents").and_then(Value::as_array))
        .or_else(|| payload.get("hackathons").and_then(Value::as_array))
        .or_else(|| payload.as_array());

    rows.map(|rows| {
        rows.iter()
            .filter_map(|entry| {
                let name = entry.get("name").or_else(|| entry.get("title"))?;
                if name.as_str().is_none_or(|name| name.trim().is_empty()) {
                    return None;
                }
                let mut payload = entry.clone();
                payload["source_platform"] = Value::String("mlh".to_string());
                let external_id = entry
                    .get("id")
                    .map(|id| match id {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .or_else(|| {
                        entry
                            .get("slug")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    });
                Some(RawItem {
                    external_id,
                    payload,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kolkata() -> chrono_tz::Tz {
        "Asia/Kolkata".parse().expect("timezone")
    }

    #[test]
    fn reads_inertia_props_and_prefers_the_website_url() {
        let payload = serde_json::json!({
            "props": {
                "upcomingEvents": [{
                    "id": 42,
                    "slug": "cal-hacks-13-0",
                    "name": "Cal Hacks 13.0",
                    "startsAt": "2026-10-23T00:00:00.000000Z",
                    "endsAt": "2026-10-25T00:00:00.000000Z",
                    "formatType": "hybrid",
                    "location": "Berkeley, CA, USA",
                    "url": "/events/cal-hacks-13-0/prizes",
                    "websiteUrl": "https://calhacks.io"
                }]
            }
        });
        let raws = entries_to_raw(&payload);
        assert_eq!(raws.len(), 1);
        let n = MLHConnector::new(SourceId::new(), kolkata())
            .normalize(raws.into_iter().next().unwrap())
            .expect("normalizes");
        assert_eq!(n.title, "Cal Hacks 13.0");
        assert_eq!(n.url, "https://calhacks.io");
        assert_eq!(n.external_id.as_deref(), Some("42"));
        assert_eq!(n.location.as_deref(), Some("Berkeley, CA, USA"));
        assert!(!n.remote);
    }

    #[test]
    fn extracts_the_script_block_when_attributes_are_reordered() {
        let html = r#"<html><script type="application/json" data-page="app">{"props":{"upcomingEvents":[{"name":"Demo","slug":"demo","startsAt":"2026-11-01","formatType":"online","url":"/events/demo"}]}}</script></html>"#;
        let payload = extract_data_page(html).expect("block");
        let raws = entries_to_raw(&payload);
        assert_eq!(raws.len(), 1);
        let n = MLHConnector::new(SourceId::new(), kolkata())
            .normalize(raws.into_iter().next().unwrap())
            .expect("normalizes");
        assert!(n.remote);
        assert_eq!(n.url, "https://mlh.io/events/demo");
    }

    #[test]
    fn ignores_a_page_without_the_props_block() {
        assert!(extract_data_page("<html><body>bot check</body></html>").is_none());
    }
}

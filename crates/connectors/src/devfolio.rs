//! Devfolio connector.
//!
//! Devfolio's web app calls an undocumented Elasticsearch proxy at
//! `https://api.devfolio.co/api/search/hackathons`. The old public-looking
//! `devfolio.co/api/hackathons?status=open` endpoint now returns HTML 404, which
//! is why this source had been failing. The proxy answers a POST body with a
//! `type` bucket (`application_open`, `upcoming`, or `past`) and returns
//! `hits.hits[]._source`.
//!
//! Only forward-looking buckets are fetched. Each hit carries exact start/end
//! times and `hackathon_setting.reg_ends_at`; the registration deadline is
//! preferred over the start date when present. No deadline is invented.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::{json, Value};

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, looks_remote, parse_date, pick, pick_path};

fn missing(reason: &str, field: &str) -> NormalizeError {
    career_os_core::error::Error::Normalize {
        reason: reason.to_string(),
        field: Some(field.to_string()),
    }
}

pub const ENDPOINT: &str = "https://api.devfolio.co/api/search/hackathons";
const BUCKETS: [&str; 2] = ["application_open", "upcoming"];
const PAGE_SIZE: u32 = 100;

#[derive(Debug, Clone)]
pub struct DevfolioConnector {
    source_id: SourceId,
    tz: chrono_tz::Tz,
}

impl DevfolioConnector {
    pub fn new(source_id: SourceId, tz: chrono_tz::Tz) -> Self {
        Self { source_id, tz }
    }
}

#[async_trait]
impl Connector for DevfolioConnector {
    fn id(&self) -> &'static str {
        "devfolio"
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
        let mut raws: Vec<RawItem> = Vec::new();
        let mut first_error: Option<ConnectorError> = None;

        for bucket in BUCKETS {
            let body = json!({ "type": bucket, "from": 0, "size": PAGE_SIZE });
            let response = ctx
                .http
                .post(ENDPOINT)
                .header("Accept", "application/json")
                .json(&body)
                .send()
                .await;

            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    let error = career_os_core::error::Error::connector_transient(
                        "devfolio",
                        format!("request to {ENDPOINT} ({bucket}) failed: {error}"),
                    );
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            let status = response.status();
            if !status.is_success() {
                let error = crate::http::classify_status(status.as_u16(), ENDPOINT);
                first_error.get_or_insert(error);
                continue;
            }
            let bytes = match response.bytes().await {
                Ok(bytes) => bytes,
                Err(error) => {
                    let error = career_os_core::error::Error::connector_transient(
                        "devfolio",
                        format!("reading {ENDPOINT} ({bucket}): {error}"),
                    );
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            let payload: Value = match serde_json::from_slice(&bytes) {
                Ok(payload) => payload,
                Err(error) => {
                    let error = career_os_core::error::Error::connector_transient(
                        "devfolio",
                        format!("{ENDPOINT} ({bucket}) was not JSON: {error}"),
                    );
                    first_error.get_or_insert(error);
                    continue;
                }
            };
            raws.extend(entries_to_raw(&payload));
        }

        raws.sort_by(|a, b| a.external_id.cmp(&b.external_id));
        raws.dedup_by(|a, b| a.external_id == b.external_id);

        if raws.is_empty() {
            return Err(first_error.unwrap_or_else(|| {
                career_os_core::error::Error::connector_transient(
                    "devfolio",
                    "the search proxy returned no open or upcoming hackathons",
                )
            }));
        }
        Ok(raws)
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title = pick(payload, &["title", "name"])
            .ok_or_else(|| missing("hackathon has no title", "title"))?;

        let organizer = pick(payload, &["organizer", "host"])
            .unwrap_or("Devfolio")
            .to_string();

        let url = pick(payload, &["apply_url", "url", "hackathon_url"])
            .map(str::to_string)
            .or_else(|| pick(payload, &["slug"]).map(|slug| format!("https://{slug}.devfolio.co")))
            .ok_or_else(|| missing("hackathon has no url or slug", "url"))?;

        let description = pick(payload, &["description", "tagline"])
            .unwrap_or("")
            .to_string();

        let start_raw = pick(payload, &["start_date", "timeline_start_date", "starts_at"]);
        let end_raw = pick(payload, &["end_date", "timeline_end_date", "ends_at"]);
        let deadline_raw = pick_path(payload, &["hackathon_setting", "reg_ends_at"])
            .or_else(|| pick(payload, &["reg_ends_at"]));

        let reference = Utc::now();
        let starts_at = start_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        let ends_at = end_raw.and_then(|raw_date| parse_date(raw_date, self.tz, reference));
        let deadline_at = deadline_raw
            .and_then(|raw_date| parse_date(raw_date, self.tz, reference))
            .or(starts_at)
            .or(ends_at);

        let location = pick(payload, &["location"]).map(clean).or_else(|| {
            let city = pick(payload, &["city"]);
            let country = pick(payload, &["country"]);
            match (city, country) {
                (Some(city), Some(country)) => Some(clean(&format!("{city}, {country}"))),
                (Some(city), None) => Some(clean(city)),
                (None, Some(country)) => Some(clean(country)),
                (None, None) => None,
            }
        });

        let haystack = format!("{} {} {}", title, description, organizer);
        let remote = payload
            .get("is_online")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || looks_remote(&haystack);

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
                    "{} hackathons from Devfolio source {}",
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

/// Accepts both the live Elasticsearch envelope (`hits.hits[]._source`) and the
/// old flat array shape, so a fixture or a future rollback still parses.
pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    let rows = payload
        .pointer("/hits/hits")
        .and_then(Value::as_array)
        .or_else(|| payload.as_array());

    rows.map(|rows| {
        rows.iter()
            .filter_map(|entry| {
                let source = entry.get("_source").unwrap_or(entry);
                if source.get("slug").is_none() && source.get("name").is_none() {
                    return None;
                }
                let external_id = source
                    .get("uuid")
                    .and_then(Value::as_str)
                    .or_else(|| source.get("id").and_then(Value::as_str))
                    .or_else(|| source.get("slug").and_then(Value::as_str))
                    .map(str::to_string);
                Some(RawItem {
                    external_id,
                    payload: source.clone(),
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
    fn reads_the_live_search_envelope_and_builds_the_slug_url() {
        let payload = serde_json::json!({
            "hits": { "hits": [ { "_source": {
                "uuid": "abc123",
                "slug": "hackvsit-7",
                "name": "HackVSIT 7.0",
                "starts_at": "2026-11-01T09:00:00+00:00",
                "ends_at": "2026-11-02T18:00:00+00:00",
                "is_online": false,
                "city": "New Delhi",
                "country": "India",
                "location": "VIPS-TC, Delhi",
                "hackathon_setting": { "reg_ends_at": "2026-10-30T18:29:00+00:00" }
            } } ] }
        });
        let raws = entries_to_raw(&payload);
        assert_eq!(raws.len(), 1);
        let n = DevfolioConnector::new(SourceId::new(), kolkata())
            .normalize(raws.into_iter().next().unwrap())
            .expect("normalizes");
        assert_eq!(n.url, "https://hackvsit-7.devfolio.co");
        assert_eq!(n.title, "HackVSIT 7.0");
        assert_eq!(n.organizer, "Devfolio");
        assert_eq!(
            n.deadline_at.map(|d| d.to_rfc3339()),
            Some("2026-10-30T18:29:00+00:00".to_string())
        );
        assert_eq!(n.location.as_deref(), Some("VIPS-TC, Delhi"));
        assert!(!n.remote);
    }

    #[test]
    fn falls_back_to_city_and_country_when_location_is_absent() {
        let payload = serde_json::json!({
            "hits": { "hits": [ { "_source": {
                "slug": "remote-hack",
                "name": "Remote Hack",
                "is_online": true,
                "city": "Remote",
                "country": "World"
            } } ] }
        });
        let raws = entries_to_raw(&payload);
        let n = DevfolioConnector::new(SourceId::new(), kolkata())
            .normalize(raws.into_iter().next().unwrap())
            .expect("normalizes");
        assert!(n.remote);
        assert_eq!(n.location.as_deref(), Some("Remote, World"));
    }
}

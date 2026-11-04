//! Arbeitnow connector.
//!
//! Reads the public job-board API at `https://www.arbeitnow.com/api/job-board-api`.
//! The response is `{ "data": [...] }` with `slug`, `company_name`, `title`,
//! `url`, `location`, `remote`, `tags`, `job_types` and `created_at`.
//!
//! `created_at` is a Unix timestamp on the live API; the converter accepts both
//! that and an ISO string so a future shape change degrades to "no posted date"
//! rather than a failed batch.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_json, looks_remote, pick};

fn missing(reason: &str, field: &str) -> NormalizeError {
    career_os_core::error::Error::Normalize {
        reason: reason.to_string(),
        field: Some(field.to_string()),
    }
}

pub const ENDPOINT: &str = "https://www.arbeitnow.com/api/job-board-api";

#[derive(Debug, Clone)]
pub struct ArbeitnowConnector {
    source_id: SourceId,
}

impl ArbeitnowConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for ArbeitnowConnector {
    fn id(&self) -> &'static str {
        "arbeitnow"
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
        let payload: Value = get_json(ctx, ENDPOINT).await?;
        Ok(entries_to_raw(&payload))
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let title = pick(&raw.payload, &["title"])
            .ok_or_else(|| missing("arbeitnow job has no title", "title"))?;
        let url = pick(&raw.payload, &["url"])
            .ok_or_else(|| missing("arbeitnow job has no url", "url"))?;
        let organizer = pick(&raw.payload, &["company_name", "company"]).unwrap_or("Arbeitnow");
        let location = pick(&raw.payload, &["location"]);
        let job_types = raw
            .payload
            .get("job_types")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let is_intern = format!("{title} {job_types}")
            .to_ascii_lowercase()
            .contains("intern");
        let skills = raw
            .payload
            .get("tags")
            .and_then(Value::as_array)
            .map(|tags| {
                tags.iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let remote = raw
            .payload
            .get("remote")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || location.map(looks_remote).unwrap_or(false);

        Ok(Normalized {
            r#type: if is_intern {
                OpportunityType::Internship
            } else {
                OpportunityType::Job
            },
            title: clean(title),
            organizer: clean(organizer),
            url: url.to_string(),
            deadline_at: None,
            posted_at: raw.payload.get("created_at").and_then(posted_day),
            country: None,
            starts_at: None,
            ends_at: None,
            location: location.map(clean),
            remote,
            prize: None,
            eligibility: None,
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
                    "{} jobs from Arbeitnow source {}",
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

fn posted_day(value: &Value) -> Option<String> {
    if let Some(seconds) = value.as_i64() {
        return DateTime::<Utc>::from_timestamp(seconds, 0)
            .map(|instant| instant.date_naive().to_string());
    }
    let raw = value.as_str()?.trim();
    let day = raw.get(..10)?;
    (day.as_bytes().get(4) == Some(&b'-') && day.as_bytes().get(7) == Some(&b'-'))
        .then(|| day.to_string())
}

pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .get("data")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| RawItem {
                    external_id: row.get("slug").and_then(Value::as_str).map(str::to_string),
                    payload: row.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const SOURCE_TYPE: SourceType = SourceType::Arbeitnow;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_maps_the_live_shape() {
        let raw = entries_to_raw(&serde_json::json!({
            "data": [{
                "slug": "backend-intern-berlin",
                "title": "Backend Intern",
                "company_name": "Example GmbH",
                "url": "https://www.arbeitnow.com/jobs/backend-intern-berlin",
                "location": "Berlin",
                "remote": false,
                "tags": ["Rust", "Postgres"],
                "job_types": ["internship"],
                "created_at": 1790000000
            }]
        }))
        .remove(0);
        let c = ArbeitnowConnector::new(SourceId::new());
        let n = c.normalize(raw).expect("normalizes");
        assert_eq!(n.title, "Backend Intern");
        assert_eq!(n.r#type, OpportunityType::Internship);
        assert_eq!(n.location.as_deref(), Some("Berlin"));
        assert!(!n.remote);
        assert!(n.posted_at.is_some());
    }
}

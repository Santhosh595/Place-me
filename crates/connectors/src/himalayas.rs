//! Himalayas connector.
//!
//! Reads the public remote-job API at `https://himalayas.app/jobs/api`.
//! Measured response shape: `{ "jobs": [...] }` with `guid`, `title`,
//! `companyName`, `applicationLink`, `locationRestrictions`, `categories`,
//! `employmentType`, Unix `pubDate` and Unix `expiryDate`. No key is needed.
//!
//! `expiryDate` is copied as a deadline when present. The API's own guidance
//! says cursor pagination is preferred, but this connector requests one bounded
//! page per poll and does not need to walk the full feed.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_json, pick};

fn missing(reason: &str, field: &str) -> NormalizeError {
    career_os_core::error::Error::Normalize {
        reason: reason.to_string(),
        field: Some(field.to_string()),
    }
}

pub const ENDPOINT: &str = "https://himalayas.app/jobs/api?limit=100";

#[derive(Debug, Clone)]
pub struct HimalayasConnector {
    source_id: SourceId,
}

impl HimalayasConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for HimalayasConnector {
    fn id(&self) -> &'static str {
        "himalayas"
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
            .ok_or_else(|| missing("himalayas job has no title", "title"))?;
        let url = pick(&raw.payload, &["applicationLink", "url", "guid"])
            .ok_or_else(|| missing("himalayas job has no application link", "applicationLink"))?;
        let organizer = pick(&raw.payload, &["companyName", "company"]).unwrap_or("Himalayas");
        let location = string_list(raw.payload.get("locationRestrictions")).join(", ");
        let employment = pick(&raw.payload, &["employmentType"]).unwrap_or("");
        let is_intern = format!("{title} {employment}")
            .to_ascii_lowercase()
            .contains("intern");
        let skills = string_list(raw.payload.get("categories"));

        Ok(Normalized {
            r#type: if is_intern {
                OpportunityType::Internship
            } else {
                OpportunityType::Job
            },
            title: clean(title),
            organizer: clean(organizer),
            url: url.to_string(),
            deadline_at: raw.payload.get("expiryDate").and_then(instant),
            posted_at: raw
                .payload
                .get("pubDate")
                .and_then(instant)
                .map(|d| d.date_naive().to_string()),
            country: None,
            starts_at: None,
            ends_at: None,
            location: (!location.is_empty()).then_some(location),
            remote: true,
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
                    "{} jobs from Himalayas source {}",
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

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(clean)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn instant(value: &Value) -> Option<DateTime<Utc>> {
    let seconds = value.as_i64()?;
    DateTime::<Utc>::from_timestamp(seconds, 0)
}

pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| RawItem {
                    external_id: row
                        .get("guid")
                        .and_then(Value::as_str)
                        .or_else(|| row.get("applicationLink").and_then(Value::as_str))
                        .map(str::to_string),
                    payload: row.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const SOURCE_TYPE: SourceType = SourceType::Himalayas;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_keeps_dates_and_locations() {
        let raw = entries_to_raw(&serde_json::json!({
            "jobs": [{
                "guid": "https://himalayas.app/companies/example/jobs/backend-intern",
                "title": "Backend Intern",
                "companyName": "Example",
                "applicationLink": "https://himalayas.app/companies/example/jobs/backend-intern",
                "locationRestrictions": ["Worldwide", "Europe"],
                "categories": ["Engineering", "Backend"],
                "employmentType": "Internship",
                "pubDate": 1793101949,
                "expiryDate": 1798285948
            }]
        }))
        .remove(0);
        let c = HimalayasConnector::new(SourceId::new());
        let n = c.normalize(raw).expect("normalizes");
        assert_eq!(n.title, "Backend Intern");
        assert_eq!(n.r#type, OpportunityType::Internship);
        assert_eq!(n.location.as_deref(), Some("Worldwide, Europe"));
        assert!(n.deadline_at.is_some());
        assert!(n.posted_at.is_some());
        assert_eq!(n.skills, vec!["Engineering", "Backend"]);
    }
}

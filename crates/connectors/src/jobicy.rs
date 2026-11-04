//! Jobicy connector.
//!
//! Reads the public remote-job API at `https://jobicy.com/api/v2/remote-jobs`.
//! Measured response shape: `{ "jobs": [...] }` with `id`, `jobTitle`,
//! `companyName`, `url`, `jobGeo`, `jobType`, `jobIndustry`, `pubDate`. No key
//! is needed. Jobicy asks for visible credit and links back to the original
//! listing; the normalized `url` is the Jobicy job page, and `organizer` keeps
//! the company name.
//!
//! No closing date is invented. Jobicy publishes `pubDate`, not a deadline.

use async_trait::async_trait;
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

pub const ENDPOINT: &str = "https://jobicy.com/api/v2/remote-jobs?count=50";

#[derive(Debug, Clone)]
pub struct JobicyConnector {
    source_id: SourceId,
}

impl JobicyConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for JobicyConnector {
    fn id(&self) -> &'static str {
        "jobicy"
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
        let title = pick(&raw.payload, &["jobTitle", "title"])
            .ok_or_else(|| missing("jobicy job has no title", "jobTitle"))?;
        let url =
            pick(&raw.payload, &["url"]).ok_or_else(|| missing("jobicy job has no url", "url"))?;
        let organizer = pick(&raw.payload, &["companyName", "company"]).unwrap_or("Jobicy");
        let location = pick(&raw.payload, &["jobGeo", "location"]);
        let job_types = string_list(raw.payload.get("jobType")).join(" ");
        let is_intern = format!("{title} {job_types}")
            .to_ascii_lowercase()
            .contains("intern");
        let skills = string_list(raw.payload.get("jobIndustry"));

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
            posted_at: pick(&raw.payload, &["pubDate", "publicationDate"]).and_then(date_only),
            country: None,
            starts_at: None,
            ends_at: None,
            location: location.map(clean),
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
                    "{} jobs from Jobicy source {}",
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
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(clean)
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(text)) => text
            .split(',')
            .map(clean)
            .filter(|s| !s.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn date_only(raw: &str) -> Option<String> {
    let day = raw.trim().get(..10)?;
    (day.as_bytes().get(4) == Some(&b'-') && day.as_bytes().get(7) == Some(&b'-'))
        .then(|| day.to_string())
}

pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| RawItem {
                    external_id: row.get("id").and_then(|v| {
                        v.as_i64()
                            .map(|n| n.to_string())
                            .or_else(|| v.as_str().map(str::to_string))
                    }),
                    payload: row.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const SOURCE_TYPE: SourceType = SourceType::Jobicy;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_maps_the_live_shape() {
        let raw = entries_to_raw(&serde_json::json!({
            "jobs": [{
                "id": 157313,
                "url": "https://jobicy.com/jobs/157313-backend-intern",
                "jobTitle": "Backend Intern",
                "companyName": "Example",
                "jobGeo": "Worldwide",
                "jobType": ["Internship"],
                "jobIndustry": ["Engineering"],
                "pubDate": "2026-10-27T09:25:37+00:00"
            }]
        }))
        .remove(0);
        let c = JobicyConnector::new(SourceId::new());
        let n = c.normalize(raw).expect("normalizes");
        assert_eq!(n.title, "Backend Intern");
        assert_eq!(n.r#type, OpportunityType::Internship);
        assert_eq!(n.posted_at.as_deref(), Some("2026-10-27"));
        assert_eq!(n.skills, vec!["Engineering"]);
        assert!(n.remote);
        assert_eq!(n.deadline_at, None);
    }
}

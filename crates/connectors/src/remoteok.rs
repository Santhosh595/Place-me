//! Remote OK connector.
//!
//! Reads the public JSON feed at `https://remoteok.com/api`. The first element
//! of the array is a legal notice rather than a job, so entries without an id or
//! position are skipped instead of becoming a row called "legal".
//!
//! Dates and salaries are copied, never inferred. Remote OK publishes no closing
//! date, so the item goes to the needs-date queue.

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

pub const ENDPOINT: &str = "https://remoteok.com/api";

#[derive(Debug, Clone)]
pub struct RemoteOkConnector {
    source_id: SourceId,
}

impl RemoteOkConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for RemoteOkConnector {
    fn id(&self) -> &'static str {
        "remoteok"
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
        let title = pick(&raw.payload, &["position", "title"])
            .ok_or_else(|| missing("remoteok job has no position", "position"))?;
        let url = pick(&raw.payload, &["url", "apply_url"])
            .ok_or_else(|| missing("remoteok job has no url", "url"))?;
        let organizer = pick(&raw.payload, &["company"]).unwrap_or("Remote OK");
        let location = pick(&raw.payload, &["location"]);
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
        let is_intern = title.to_ascii_lowercase().contains("intern");
        let prize = match (
            raw.payload.get("salary_min").and_then(Value::as_i64),
            raw.payload.get("salary_max").and_then(Value::as_i64),
        ) {
            (Some(min), Some(max)) if min > 0 && max > 0 => Some(format!("{min} - {max} USD")),
            (Some(min), _) if min > 0 => Some(format!("from {min} USD")),
            _ => None,
        };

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
            posted_at: pick(&raw.payload, &["date"]).and_then(date_only),
            country: None,
            starts_at: None,
            ends_at: None,
            location: location.map(clean),
            remote: true,
            prize,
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
                    "{} jobs from Remote OK source {}",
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

fn date_only(raw: &str) -> Option<String> {
    let day = raw.trim().get(..10)?;
    (day.as_bytes().get(4) == Some(&b'-') && day.as_bytes().get(7) == Some(&b'-'))
        .then(|| day.to_string())
}

pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter(|row| row.get("id").is_some() && row.get("position").is_some())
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

pub const SOURCE_TYPE: SourceType = SourceType::Remoteok;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legal_notice_is_not_a_job() {
        let items = entries_to_raw(&serde_json::json!([
            {"legal": "terms"},
            {"id": "12", "position": "Rust Engineer", "company": "Example", "url": "https://remoteok.com/12", "location": "Worldwide", "tags": ["Rust"], "date": "2026-10-01T00:00:00"}
        ]));
        assert_eq!(items.len(), 1);
        let c = RemoteOkConnector::new(SourceId::new());
        let n = c
            .normalize(items.into_iter().next().unwrap())
            .expect("normalizes");
        assert_eq!(n.title, "Rust Engineer");
        assert_eq!(n.r#type, OpportunityType::Job);
        assert!(n.remote);
        assert_eq!(n.deadline_at, None);
    }
}

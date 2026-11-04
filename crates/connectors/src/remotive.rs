//! Remotive connector.
//!
//! Reads the public remote-job API at `https://remotive.com/api/remote-jobs`.
//! Measured response shape: `{ "jobs": [...] }` with a stable `id`, `title`,
//! `company_name`, `url`, `candidate_required_location`, `tags` and
//! `publication_date`. The API is public JSON and needs no key.
//!
//! No deadline is invented. Remotive publishes no closing date, so the row goes
//! into the same needs-date queue as every other undated listing rather than
//! receiving a made-up one.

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

pub const ENDPOINT: &str = "https://remotive.com/api/remote-jobs?limit=100";

#[derive(Debug, Clone)]
pub struct RemotiveConnector {
    source_id: SourceId,
}

impl RemotiveConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for RemotiveConnector {
    fn id(&self) -> &'static str {
        "remotive"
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
            .ok_or_else(|| missing("remotive job has no title", "title"))?;
        let url = pick(&raw.payload, &["url"])
            .ok_or_else(|| missing("remotive job has no url", "url"))?;
        let organizer = pick(&raw.payload, &["company_name", "company"]).unwrap_or("Remotive");
        let location = pick(&raw.payload, &["candidate_required_location", "location"]);
        let job_type = pick(&raw.payload, &["job_type"]).unwrap_or("");
        let is_intern = job_type.to_ascii_lowercase().contains("intern")
            || title.to_ascii_lowercase().contains("intern");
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
            posted_at: pick(&raw.payload, &["publication_date"]).and_then(date_only),
            country: None,
            starts_at: None,
            ends_at: None,
            location: location.map(clean),
            // Every Remotive listing is remote by definition; the location is a
            // restriction on where the remote worker may live, not an office.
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
                    "{} jobs from Remotive source {}",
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

/// Keeps the calendar day and drops a time, without inventing one. A string this
/// short was not an ISO date, so it stays absent rather than being guessed.
fn date_only(raw: &str) -> Option<String> {
    let day = raw.trim().get(..10)?;
    if day.as_bytes().get(4) == Some(&b'-') && day.as_bytes().get(7) == Some(&b'-') {
        Some(day.to_string())
    } else {
        None
    }
}

pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .map(|jobs| {
            jobs.iter()
                .map(|job| RawItem {
                    external_id: job.get("id").and_then(|v| {
                        v.as_i64()
                            .map(|n| n.to_string())
                            .or_else(|| v.as_str().map(str::to_string))
                    }),
                    payload: job.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const SOURCE_TYPE: SourceType = SourceType::Remotive;

#[cfg(test)]
mod tests {
    use super::*;

    fn raw() -> RawItem {
        entries_to_raw(&serde_json::json!({
            "jobs": [{
                "id": 12,
                "url": "https://remotive.com/jobs/12",
                "title": "Backend Engineering Intern",
                "company_name": "Example",
                "candidate_required_location": "Worldwide",
                "job_type": "internship",
                "publication_date": "2026-10-01T10:00:00",
                "tags": ["Rust", "SQLite"]
            }]
        }))
        .remove(0)
    }

    #[test]
    fn normalize_keeps_the_published_facts() {
        let c = RemotiveConnector::new(SourceId::new());
        let n = c.normalize(raw()).expect("normalizes");
        assert_eq!(n.title, "Backend Engineering Intern");
        assert_eq!(n.r#type, OpportunityType::Internship);
        assert_eq!(n.posted_at.as_deref(), Some("2026-10-01"));
        assert_eq!(n.skills, vec!["Rust", "SQLite"]);
        assert_eq!(n.deadline_at, None, "no deadline is invented");
        assert!(n.remote);
    }
}

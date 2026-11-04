//! Working Nomads connector.
//!
//! Reads the public JSON feed at
//! `https://www.workingnomads.com/api/exposed_jobs/`. The response is a bare
//! array with `url`, `title`, `company_name`, `location`, `category_name`,
//! `tags` (comma-separated string) and `pub_date`. No key is needed.
//!
//! Working Nomads publishes no stable numeric id, so the original job URL is the
//! external id. That is the same value a reader would use to apply.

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

pub const ENDPOINT: &str = "https://www.workingnomads.com/api/exposed_jobs/";

#[derive(Debug, Clone)]
pub struct WorkingNomadsConnector {
    source_id: SourceId,
}

impl WorkingNomadsConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for WorkingNomadsConnector {
    fn id(&self) -> &'static str {
        "workingnomads"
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
            .ok_or_else(|| missing("working nomads job has no title", "title"))?;
        let url = pick(&raw.payload, &["url"])
            .ok_or_else(|| missing("working nomads job has no url", "url"))?;
        let organizer =
            pick(&raw.payload, &["company_name", "company"]).unwrap_or("Working Nomads");
        let location = pick(&raw.payload, &["location"]);
        let category = pick(&raw.payload, &["category_name"]).unwrap_or("");
        let is_intern = format!("{title} {category}")
            .to_ascii_lowercase()
            .contains("intern");
        let skills = pick(&raw.payload, &["tags"])
            .map(|tags| {
                tags.split(',')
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
            posted_at: pick(&raw.payload, &["pub_date", "created_at"]).and_then(date_only),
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
                    "{} jobs from Working Nomads source {}",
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
                .map(|row| RawItem {
                    external_id: row.get("url").and_then(Value::as_str).map(str::to_string),
                    payload: row.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub const SOURCE_TYPE: SourceType = SourceType::Workingnomads;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_maps_the_live_shape() {
        let raw = entries_to_raw(&serde_json::json!([{
            "url": "https://www.workingnomads.com/job/go/1960693/",
            "title": "Backend Intern",
            "company_name": "Example",
            "location": "Europe",
            "category_name": "Development",
            "tags": "rust, sqlite, api",
            "pub_date": "2026-10-21T14:06:17-04:00"
        }]))
        .remove(0);
        let c = WorkingNomadsConnector::new(SourceId::new());
        let n = c.normalize(raw).expect("normalizes");
        assert_eq!(n.title, "Backend Intern");
        assert_eq!(n.r#type, OpportunityType::Internship);
        assert_eq!(n.posted_at.as_deref(), Some("2026-10-21"));
        assert_eq!(n.skills, vec!["rust", "sqlite", "api"]);
        assert!(n.remote);
    }
}

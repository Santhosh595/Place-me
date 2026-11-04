//! Curated student perks from official programme pages.
//!
//! This is deliberately not a scraper. Student programmes change eligibility
//! and terms often, and a scraper that guesses at a current offer is worse than
//! a short list that links to the official page. Each row below points at the
//! publisher's own programme page and states only what that page is for.
//!
//! The list is data, not a demo fixture: it is created as a real `perks` source
//! by quick-start, and the normal perk sync refreshes `last_seen_at`. URLs were
//! checked on 2026-10-27.

use async_trait::async_trait;
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

const PERKS: &[(&str, &str, &str, &str)] = &[
    (
        "github-student-pack",
        "GitHub Student Developer Pack",
        "https://education.github.com/pack",
        "GitHub's bundle of developer tools and credits for verified students. Check the current partner list and eligibility on the official page.",
    ),
    (
        "jetbrains-students",
        "JetBrains Student Pack",
        "https://www.jetbrains.com/community/education/#students",
        "Free educational licences for JetBrains IDEs, subject to JetBrains' student verification.",
    ),
    (
        "figma-education",
        "Figma Education",
        "https://www.figma.com/education/",
        "Figma's education programme for students and educators. Availability and plan limits are stated on the official page.",
    ),
    (
        "notion-education",
        "Notion for Education",
        "https://www.notion.com/product/notion-for-education",
        "Notion's education plan for students and teachers, subject to its current eligibility rules.",
    ),
    (
        "azure-students",
        "Microsoft Azure for Students",
        "https://azure.microsoft.com/en-us/free/students/",
        "Microsoft's Azure offer for students. Credits, services and renewal terms are set by Microsoft.",
    ),
    (
        "aws-educate",
        "AWS Educate",
        "https://aws.amazon.com/education/awseducate/",
        "Amazon's cloud learning programme for students and educators. Check the current sign-up path and benefits.",
    ),
    (
        "google-cloud-students",
        "Google Cloud for Students",
        "https://cloud.google.com/edu/students",
        "Google Cloud's education resources and student offers, as described by Google.",
    ),
    (
        "namecheap-students",
        "Namecheap Student Domain",
        "https://nc.me/",
        "Namecheap's student domain offer. Domain extensions and terms are controlled by Namecheap.",
    ),
    (
        "spotify-student",
        "Spotify Student",
        "https://www.spotify.com/us/student/",
        "Spotify's student subscription, subject to verification and regional availability.",
    ),
    (
        "adobe-students",
        "Adobe Creative Cloud for Students",
        "https://www.adobe.com/creativecloud/buy/students.html",
        "Adobe's student and teacher pricing for Creative Cloud. Current plans and prices are on Adobe's page.",
    ),
    (
        "mongodb-students",
        "MongoDB for Students",
        "https://www.mongodb.com/students",
        "MongoDB's student learning resources and credits, as published by MongoDB.",
    ),
    (
        "postman-student-expert",
        "Postman Student Expert",
        "https://www.postman.com/student-program/student-expert/",
        "Postman's student learning programme and certification path. Check current requirements on the official page.",
    ),
];

#[derive(Debug, Clone)]
pub struct StudentPerksConnector {
    source_id: SourceId,
}

impl StudentPerksConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }
}

#[async_trait]
impl Connector for StudentPerksConnector {
    fn id(&self) -> &'static str {
        "studentperks"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Perk
    }

    fn default_schedule(&self) -> &'static str {
        // The list only changes when the app changes, so a weekly refresh is
        // enough to keep last_seen_at honest without pointless requests.
        "0 0 * * 1"
    }

    fn requires_auth(&self) -> bool {
        false
    }

    async fn fetch(&self, _ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        Ok(entries_to_raw())
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let title = raw
            .payload
            .get("title")
            .and_then(Value::as_str)
            .ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "student perk has no title".into(),
                field: Some("title".into()),
            })?;
        let url = raw
            .payload
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "student perk has no url".into(),
                field: Some("url".into()),
            })?;
        let description = raw
            .payload
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");

        Ok(Normalized {
            r#type: OpportunityType::Event,
            title: title.to_string(),
            organizer: "Official programme".to_string(),
            url: url.to_string(),
            deadline_at: None,
            posted_at: None,
            country: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: true,
            prize: None,
            eligibility: Some(description.to_string()),
            skills: Vec::new(),
            external_id: raw.external_id,
            ambiguous_date: None,
            raw: raw.payload,
        })
    }

    async fn healthcheck(&self, _ctx: &Ctx) -> HealthResult {
        HealthResult {
            ok: true,
            item_count: PERKS.len(),
            duration_ms: 0,
            detail: Some(format!(
                "{} curated student perks for source {}",
                PERKS.len(),
                self.source_id.0
            )),
        }
    }
}

pub fn entries_to_raw() -> Vec<RawItem> {
    PERKS
        .iter()
        .map(|(slug, title, url, description)| RawItem {
            external_id: Some((*slug).to_string()),
            payload: serde_json::json!({
                "title": title,
                "url": url,
                "description": description,
                "category": "student programme",
                "source_url": url,
                "is_student": true,
            }),
        })
        .collect()
}

pub const SOURCE_TYPE: SourceType = SourceType::Studentperks;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curated_perk_has_an_official_url() {
        let raw = entries_to_raw();
        assert_eq!(raw.len(), 12);
        for item in raw {
            let url = item.payload["url"].as_str().expect("url");
            assert!(url.starts_with("https://"), "{url}");
            let c = StudentPerksConnector::new(SourceId::new());
            let n = c.normalize(item).expect("normalizes");
            assert!(n.eligibility.is_some());
        }
    }
}

//! Resourify connector: student perks.
//!
//! Resourify is not a job board. It aggregates student discounts, free trials,
//! credits and freebies, and publishes each one as a schema.org
//! `SoftwareApplication` record. That is a genuinely different kind of thing from
//! an opportunity — nobody applies to a free trial and nobody is rejected from
//! one — so these rows go to the `perks` table and never touch the opportunities
//! feed, where a deadline and a relevance score would both be meaningless.
//!
//! ## What is read, and what is not invented
//!
//! Every field comes from the publisher's own JSON-LD. A record without a
//! `datePublished` stores NULL rather than today's date, and a record without an
//! offer URL is skipped rather than linked back to the summary page — sending a
//! reader to a page *about* an offer is the difference between a link and a dead
//! end.
//!
//! ## robots.txt
//!
//! Measured 2026-10-13 for `User-agent: *`: the site root is allowed; only
//! `/*?*` and `/search` are disallowed. This connector therefore never builds a
//! query string — the categories are fixed paths, and paging would be
//! `Disallow`ed. The check is still run through [`RobotsCache`] rather than
//! assumed, because a site is free to change its rules and a connector that
//! hard-codes today's answer stops being true the moment it does.

use async_trait::async_trait;
use serde_json::Value;

use career_os_core::enums::{OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::robots::RobotsCache;

/// The categories Resourify publishes. Fixed paths, one fetch each — never a
/// query string, which robots.txt disallows.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("trials", "Free trials"),
    ("credits", "Credits"),
    ("discounts", "Discounts"),
    ("freebies", "Freebies"),
];

/// Per-category cap. Resourify lists ~12 per category page and the connector
/// reads one page each; this is the ceiling if a page grows.
const MAX_PER_CATEGORY: usize = 12;

/// Absolute ceiling on perk pages fetched per run. Each one is a real HTTP
/// request to someone else's server, so the number is deliberately small: this
/// is a polite reader of a small catalogue, not a crawler.
const MAX_ITEMS: usize = 40;

/// Resourify perk source.
#[derive(Debug, Clone)]
pub struct ResourifyConnector {
    source_id: SourceId,
    robots: RobotsCache,
}

impl ResourifyConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self {
            source_id,
            robots: RobotsCache::new(),
        }
    }

    pub fn category_url(slug: &str) -> String {
        format!("https://resourify.com/category/{slug}")
    }

    pub fn resource_url(slug: &str) -> String {
        format!("https://resourify.com/resources/{slug}")
    }

    /// The resource slugs linked from one category page.
    ///
    /// Split out and pure so it can be tested against a saved fixture rather
    /// than only against the live site.
    pub fn slugs_in(html: &str) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        // Cheap and sufficient: the links are all `/resources/<slug>`. A parser
        // dependency is not worth it for one attribute, and the slug alphabet is
        // narrow enough that over-matching is not a concern in practice.
        let mut rest = html;
        while let Some(at) = rest.find("/resources/") {
            rest = &rest[at + "/resources/".len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                .unwrap_or(rest.len());
            let slug = &rest[..end];
            if !slug.is_empty() && !seen.iter().any(|s| s == slug) {
                seen.push(slug.to_string());
            }
            if end == 0 {
                break;
            }
            rest = &rest[end..];
        }
        seen
    }

    /// The first `SoftwareApplication` record on a resource page.
    pub fn application_record(html: &str) -> Option<Value> {
        for chunk in split_script_blocks(html, "application/ld+json") {
            let Ok(value) = serde_json::from_str::<Value>(chunk) else {
                continue;
            };
            if value.get("@type").and_then(Value::as_str) == Some("SoftwareApplication") {
                return Some(value);
            }
            // Some pages wrap records in a graph.
            if let Some(graph) = value.get("@graph").and_then(Value::as_array) {
                if let Some(found) = graph
                    .iter()
                    .find(|v| v.get("@type").and_then(Value::as_str) == Some("SoftwareApplication"))
                {
                    return Some(found.clone());
                }
            }
        }
        None
    }

    async fn get_text(&self, ctx: &Ctx, url: &str) -> Result<String, ConnectorError> {
        let body = ctx.http.get(url).send().await.map_err(|e| {
            career_os_core::error::Error::connector_transient("resourify", e.to_string())
        })?;
        body.text().await.map_err(|e| {
            career_os_core::error::Error::connector_transient("resourify", e.to_string())
        })
    }
}

/// The contents of every `<script type="...">...</script>` block with that type.
fn split_script_blocks<'a>(html: &'a str, script_type: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    // Search for the type VALUE, not `type>`: in real markup the attribute is
    // closed with a quote, so the text is `application/ld+json">` and a needle of
    // `application/ld+json>` matches nothing. That silently returned zero blocks
    // and made every record unfindable.
    let mut rest = html;
    while let Some(at) = rest.find(script_type) {
        // Step past the closing quote(s) and the `>` that end the opening tag.
        let Some(tag_end) = rest[at..].find('>').map(|i| at + i) else {
            break;
        };
        let after = &rest[tag_end + 1..];
        let Some(end) = after.find("</script>") else {
            break;
        };
        out.push(&after[..end]);
        rest = &after[end..];
    }
    out
}

#[async_trait]
impl Connector for ResourifyConnector {
    fn id(&self) -> &'static str {
        "resourify"
    }

    fn kind(&self) -> career_os_core::enums::ConnectorKind {
        career_os_core::enums::ConnectorKind::Perk
    }

    fn default_schedule(&self) -> &'static str {
        "0 */12 * * *"
    }

    fn requires_auth(&self) -> bool {
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        let mut raw_items: Vec<RawItem> = Vec::new();

        for (slug, _label) in CATEGORIES {
            let list_url = Self::category_url(slug);

            // Asked rather than assumed, even though the rule was measured on
            // the date in the module comment.
            if !self.robots.allowed(ctx, &list_url).await {
                return Err(career_os_core::error::Error::Connector {
                    connector: "resourify".into(),
                    reason: format!("robots.txt disallows {list_url}"),
                    permanent: true,
                });
            }

            let html = self.get_text(ctx, &list_url).await?;
            let slugs = Self::slugs_in(&html);
            let take = slugs.len().min(MAX_PER_CATEGORY);

            for slug in slugs.into_iter().take(take) {
                if raw_items.len() >= MAX_ITEMS {
                    break;
                }
                let page_url = Self::resource_url(&slug);
                if !self.robots.allowed(ctx, &page_url).await {
                    continue;
                }
                let page = match self.get_text(ctx, &page_url).await {
                    Ok(p) => p,
                    // One unreadable page must not abandon the batch; the rest of
                    // the catalogue is still worth having.
                    Err(_) => continue,
                };
                let Some(app) = Self::application_record(&page) else {
                    continue;
                };
                // The slug is our dedupe key and is known good by construction.
                if let Some(external_id) = app.get("url").and_then(Value::as_str) {
                    let _ = external_id;
                }
                raw_items.push(RawItem {
                    external_id: Some(slug.clone()),
                    payload: serde_json::json!({
                        "slug": slug,
                        "category": slug,
                        "source_url": page_url,
                        "record": app,
                    }),
                });
            }

            if raw_items.len() >= MAX_ITEMS {
                break;
            }
        }

        Ok(raw_items)
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let record = &raw.payload["record"];
        let title = record.get("name").and_then(Value::as_str).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "perk record has no name".into(),
                field: Some("name".into()),
            }
        })?;

        // Where the offer is redeemed. The publisher's `url` field; absent means
        // we do not know where to send a reader, and guessing resourify's own
        // summary page would be a link that goes nowhere useful.
        let offer_url = record
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("http"))
            .ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "perk record has no offer url".into(),
                field: Some("url".into()),
            })?;

        let description = record
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        // `datePublished` as a plain ISO date. NULL when absent — never today.
        let posted_at = record
            .get("datePublished")
            .and_then(Value::as_str)
            .map(|d| d.chars().take(10).collect::<String>())
            .filter(|d| d.len() == 10);

        let n = Normalized::blank();
        Ok(Normalized {
            r#type: OpportunityType::Perk,
            title: title.trim().to_string(),
            organizer: String::new(),
            url: offer_url.to_string(),
            posted_at,
            eligibility: Some(description),
            external_id: raw.external_id,
            raw: raw.payload,
            ..n
        })
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: true,
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "{} perks from Resourify source {}",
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
pub const SOURCE_TYPE: SourceType = SourceType::Resourify;

#[cfg(test)]
mod tests {
    use super::*;

    const CATEGORY_HTML: &str = r#"
      <a href="/resources/chatgpt-free-trial">ChatGPT</a>
      <a href="/resources/adobe-student-discount">Adobe</a>
      <a href="/resources/chatgpt-free-trial">ChatGPT again</a>
      <a href="/latest">latest</a>
      <a href="/resources/canva-free-trial">Canva</a>
    "#;

    const RESOURCE_HTML: &str = r#"
      <script type="application/ld+json">
      {"@context":"https://schema.org","@type":"BreadcrumbList","itemListElement":[]}
      </script>
      <script type="application/ld+json">
      {"@context":"https://schema.org","@type":"SoftwareApplication",
       "name":"ChatGPT Free Trial: 3, 6 and 12 Month ChatGPT Go",
       "description":"Get ChatGPT Go free for 3-12 months.",
       "applicationCategory":"AI Tools & Platforms",
       "url":"https://benefits-pro.example/","datePublished":"2026-09-01T00:00:00Z"}
      </script>
    "#;

    #[test]
    fn slugs_are_extracted_in_order_and_deduplicated() {
        assert_eq!(
            ResourifyConnector::slugs_in(CATEGORY_HTML),
            vec![
                "chatgpt-free-trial",
                "adobe-student-discount",
                "canva-free-trial"
            ]
        );
    }

    #[test]
    fn the_application_record_is_found_among_other_ld_json() {
        let rec = ResourifyConnector::application_record(RESOURCE_HTML).expect("a record");
        assert_eq!(
            rec["name"].as_str().unwrap(),
            "ChatGPT Free Trial: 3, 6 and 12 Month ChatGPT Go"
        );
        // The published date is a DATE. Truncating the time off is deliberate:
        // a perk has no deadline, so an instant would invite someone to compute
        // days remaining from something that never expires.
        assert_eq!(&rec["datePublished"].as_str().unwrap()[..10], "2026-09-01");
    }

    #[test]
    fn a_page_without_a_record_yields_nothing() {
        assert!(ResourifyConnector::application_record("<html></html>").is_none());
    }

    #[test]
    fn a_perk_without_an_offer_url_is_rejected_rather_than_linked_to_our_page() {
        let c = ResourifyConnector::new(SourceId::new());
        let raw = RawItem {
            external_id: Some("x".into()),
            payload: serde_json::json!({
                "record": {"@type":"SoftwareApplication","name":"No URL"}
            }),
        };
        assert!(
            c.normalize(raw).is_err(),
            "a perk we cannot send a reader to must not be stored"
        );
    }

    #[test]
    fn a_perk_without_a_published_date_keeps_it_null() {
        let c = ResourifyConnector::new(SourceId::new());
        let raw = RawItem {
            external_id: Some("x".into()),
            payload: serde_json::json!({
                "record": {
                    "@type": "SoftwareApplication",
                    "name": "No date",
                    "url": "https://example.com/offer"
                }
            }),
        };
        let n = c.normalize(raw).expect("normalizes");
        assert_eq!(
            n.posted_at, None,
            "today's date is not the publisher's date"
        );
    }
}

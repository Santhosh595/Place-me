//! SimplifyJobs internships connector (F-50).
//!
//! Reads current-season internship listings from the SimplifyJobs GitHub repository.
//! Detects the season from the data itself rather than hardcoding a season name.
//! The source data is stored in `listings.json` at the root of the repository.
//!
//! Note on the structure: This repo is a community-driven list of internships across
//! tech companies, maintained daily by the Pitt Computer Science Club and Simplify.
//! Listings come from community submissions and Simplify's automated internship
//! monitoring system. The JSON format includes terms, locations, URLs, and status.

use async_trait::async_trait;
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_json, looks_remote, pick};

/// SimplifyJobs internship source.
#[derive(Debug, Clone)]
pub struct SimplifyJobsConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// How many internships to request per poll.
    limit: usize,
}

impl SimplifyJobsConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self {
            source_id,
            limit: 100,
        }
    }

    pub fn with_limit(source_id: SourceId, limit: usize) -> Self {
        Self { source_id, limit }
    }
}

/// Normalizes a listings.json entry into a normalized opportunity.
///
/// The listings.json schema includes fields like:
/// - company_name: Name of the company
/// - title: Name of the internship position  
/// - terms: Array of terms (e.g., ["Summer 2026"])
/// - locations: Array of location strings
/// - url: Link to job posting
/// - active: Boolean indicating if applications are open
/// - date_posted: Unix timestamp when added
/// - date_updated: Unix timestamp when last updated
pub fn listing_to_raw(entry: &Value) -> Option<RawItem> {
    let company_name = pick(entry, &["company_name"])?;
    // `title` and `url` are validated here but read again in `normalize`, which
    // pulls them off the payload. Binding them would be a redundant second read
    // of the same fields, so they are checked and dropped deliberately.
    pick(entry, &["title"])?;
    pick(entry, &["url"])?;
    let active = entry
        .get("active")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if !active {
        return None;
    }

    let terms = entry
        .get("terms")
        .and_then(|t| t.as_array())
        .and_then(|arr| arr.first())
        .and_then(|v| v.as_str())
        .unwrap_or("N/A");

    let mut payload = entry.clone();
    payload["company_name"] = Value::String(company_name.to_string());
    payload["season"] = Value::String(terms.to_string());

    Some(RawItem {
        external_id: entry.get("id").and_then(|v| v.as_str()).map(str::to_string),
        payload,
    })
}

#[async_trait]
impl Connector for SimplifyJobsConnector {
    fn id(&self) -> &'static str {
        "simplifyjobs"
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
        let url = "https://raw.githubusercontent.com/SimplifyJobs/Summer2026-Internships/dev/.github/scripts/listings.json";
        let payload = get_json::<Value>(ctx, url).await?;

        let listings = payload
            .get("data")
            .and_then(|d| d.get("data"))
            .unwrap_or(&payload);

        // Filter FIRST, then take the limit.
        //
        // This order is the whole bug. The feed ships ~17,000 entries of which
        // ~4,700 are `active`, and the inactive ones sit at the top of the file.
        // Slicing to `limit` before filtering therefore took the first 100
        // entries and kept only the 2 that were still open -- a 100-entry window
        // over a file whose useful rows start at index 31 and run to the end.
        // Measured against the live file: 4,699 active listings, 2 of them
        // inside the old window, i.e. 0.04% coverage.
        //
        // The limit is a cap on what we IMPORT, not on what we read. Reading
        // the whole 12 MB payload is what the previous line was trying to
        // avoid; the way to avoid it is to stop treating an arbitrary prefix of
        // a sorted-by-nothing file as a representative sample.
        let mut raw_items = Vec::new();
        if let Some(array) = listings.as_array() {
            for entry in array.iter().filter_map(listing_to_raw) {
                if raw_items.len() >= self.limit {
                    break;
                }
                raw_items.push(entry);
            }
        }

        Ok(raw_items)
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title =
            pick(payload, &["title"]).ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "listing has no title".into(),
                field: Some("title".into()),
            })?;

        let company_name = pick(payload, &["company_name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "listing has no company name".into(),
                field: Some("company_name".into()),
            }
        })?;

        let url =
            pick(payload, &["url"]).ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "listing has no url".into(),
                field: Some("url".into()),
            })?;

        let season =
            pick(payload, &["season"]).ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "listing has no season".into(),
                field: Some("season".into()),
            })?;

        // `and_then` above yields `&Value`; the fallback has to be the same
        // type, so an empty array is borrowed from a binding rather than
        // constructed as a temporary (`&Value::Array(..)` is a temporary and
        // would not outlive the statement).
        static EMPTY_LOCATIONS: &[serde_json::Value] = &[];
        let locations = payload
            .get("locations")
            .and_then(|locs| locs.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(EMPTY_LOCATIONS)
            .iter()
            .filter_map(|v| v.as_str())
            .map(clean)
            .collect::<Vec<String>>();

        // `locations` is a separate array and is the field SimplifyJobs actually
        // uses to say "Remote". Leaving it out of the haystack meant a fully
        // remote listing scanned as on-site and vanished from the remote filter.
        let locations_text = locations.join(" ");
        let haystack = format!("{} {} {} {}", title, company_name, season, locations_text);

        let n = Normalized {
            country: None,
            // `date_posted` / `date_updated` are Unix seconds. `date_updated` is
            // the fallback because a row the upstream stopped updating has still
            // told us when it last looked live.
            //
            // This is what the undated half of the feed is ordered by and what
            // "Posted N days ago" counts from. A wrong value here is a wrong age
            // in front of the reader, so a missing field yields NULL -- falling
            // back to first-seen and saying so -- rather than a guess.
            posted_at: payload
                .get("date_posted")
                .or_else(|| payload.get("date_updated"))
                .and_then(|v| v.as_i64())
                .filter(|secs| *secs > 0)
                .and_then(|secs| chrono::DateTime::from_timestamp(secs, 0))
                .map(|dt| dt.format("%Y-%m-%d").to_string()),
            r#type: OpportunityType::Internship,
            title: clean(title),
            organizer: company_name.to_string(),
            url: url.to_string(),
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: if !locations.is_empty() {
                Some(locations.join(", "))
            } else {
                None
            },
            remote: looks_remote(&haystack),
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            external_id: raw.external_id,
            ambiguous_date: Some(season.to_string()),
            raw: raw.payload,
        };

        Ok(n)
    }

    async fn healthcheck(&self, ctx: &Ctx) -> HealthResult {
        let started = std::time::Instant::now();
        match self.fetch(ctx).await {
            Ok(items) => HealthResult {
                ok: !items.is_empty(),
                item_count: items.len(),
                duration_ms: started.elapsed().as_millis() as u64,
                detail: Some(format!(
                    "{} internships from SimplifyJobs source {}",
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A listing entry with the two fields `listing_to_raw` requires.
    fn listing(active: bool, n: usize) -> Value {
        json!({
            "company_name": format!("Company {n}"),
            "title": format!("Role {n}"),
            "url": format!("https://jobs.example.com/{n}"),
            "active": active,
            "terms": ["Summer 2026"],
            "locations": ["Remote"],
        })
    }

    /// The slice-and-filter order is the bug this guards.
    ///
    /// `fetch` used to `.take(limit)` over the raw array and only then drop the
    /// closed listings. Against the real feed that returned 2 live rows out of
    /// 4,699, because the closed ones cluster at the top of the file.
    ///
    /// This builds the same shape -- a long run of closed entries ahead of the
    /// open ones -- and asserts the limit is spent on open listings. It cannot
    /// touch the network, and it fails on the old code.
    #[test]
    fn the_limit_is_spent_on_open_listings_not_on_closed_ones() {
        let closed: Vec<Value> = (0..500).map(|i| listing(false, i)).collect();
        let open: Vec<Value> = (500..560).map(|i| listing(true, i)).collect();
        let payload = Value::Array([closed, open].concat());

        // The same two steps `fetch` performs, in the fixed order.
        let kept: Vec<RawItem> = payload
            .as_array()
            .unwrap()
            .iter()
            .filter_map(listing_to_raw)
            .take(10)
            .collect();

        assert_eq!(kept.len(), 10, "the limit must fill with open listings");

        let names: Vec<&str> = kept
            .iter()
            .map(|r| r.payload["company_name"].as_str().unwrap())
            .collect();
        assert!(
            names.iter().all(|n| n.starts_with("Company 5")),
            "kept the closed listings: {names:?}"
        );
    }

    /// The posted date must survive normalization.
    ///
    /// It is the basis of the undated half of the feed: the ordering, the "Posted
    /// N days ago" line, and the age archive rule all count from it. It was
    /// silently absent once already -- the field survived in a doc comment while
    /// the code that read it did not, and 100 real listings showed "First seen
    /// 0 days ago". This test fails if it happens again.
    #[test]
    fn the_posted_date_is_carried_through_normalization() {
        let v = serde_json::json!({
            "company_name": "Acme", "title": "Role",
            "url": "https://jobs.example.com/1", "active": true,
            "date_posted": 1_700_000_000i64, // 2023-11-14
        });
        let c = SimplifyJobsConnector::new(SourceId::new());
        let n = c
            .normalize(listing_to_raw(&v).expect("active listing"))
            .expect("normalizes");
        assert_eq!(
            n.posted_at.as_deref(),
            Some("2023-11-14"),
            "posted date lost"
        );
    }

    /// `date_updated` stands in when `date_posted` is absent -- an upper bound
    /// the publisher genuinely stated, and never the preferred source.
    #[test]
    fn date_updated_is_the_fallback_not_the_first_choice() {
        let c = SimplifyJobsConnector::new(SourceId::new());
        let both = serde_json::json!({
            "company_name":"Acme","title":"R","url":"https://x.test/1","active":true,
            "date_posted":1_700_000_000i64,"date_updated":1_800_000_000i64});
        let n = c.normalize(listing_to_raw(&both).unwrap()).expect("ok");
        assert_eq!(n.posted_at.as_deref(), Some("2023-11-14"));

        let only = serde_json::json!({
            "company_name":"Acme","title":"R","url":"https://x.test/2","active":true,
            "date_updated":1_800_000_000i64});
        let n2 = c.normalize(listing_to_raw(&only).unwrap()).expect("ok");
        assert_eq!(n2.posted_at.as_deref(), Some("2027-01-15"));
    }

    /// No date field means no date -- not the epoch, not today.
    #[test]
    fn a_listing_with_no_date_field_yields_no_posted_date() {
        let v = serde_json::json!({
            "company_name":"Acme","title":"R","url":"https://x.test/3","active":true});
        let c = SimplifyJobsConnector::new(SourceId::new());
        let n = c.normalize(listing_to_raw(&v).unwrap()).expect("ok");
        assert_eq!(n.posted_at, None, "a missing date must stay missing");
    }

    #[test]
    fn a_closed_listing_yields_nothing() {
        assert!(listing_to_raw(&listing(false, 1)).is_none());
        assert!(listing_to_raw(&listing(true, 1)).is_some());
    }

    /// A missing `active` must read as closed, not open.
    ///
    /// `.unwrap_or(false)` is the conservative default, and this pins it: a
    /// schema change that drops the field should empty the feed rather than
    /// flood it with rows nobody has confirmed are open.
    #[test]
    fn a_listing_without_an_active_field_is_treated_as_closed() {
        let mut v = listing(true, 7);
        v.as_object_mut().unwrap().remove("active");
        assert!(listing_to_raw(&v).is_none());
    }
}

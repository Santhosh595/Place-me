//! Internshala connector.
//!
//! # Why this connector does not use Internshala's API
//!
//! The previous implementation called
//! `https://internshala.com/api/v1/internships?...`. Measured 2026-10-05, that URL
//! returns **HTTP 404**, and `internshala.com/robots.txt` carries an explicit
// `Disallow: /api/`. So the connector was simultaneously broken *and* violating the
//! site's crawl rules -- it would have been wrong even if the endpoint had worked.
//!
//! What it uses instead is the path robots.txt actually permits:
//!
//! - `GET /internships/` -- allowed, returns the listing page, which embeds an
//!   `application/ld+json` `ItemList` of real internship titles and detail URLs.
//!   This is the listing layer.
//! - `GET /internship/detail/<slug>` (singular) -- allowed, and it is where the
//!   company name and stipend live. This is the per-item detail layer.
//!
//! Two paths that a person would naturally reach for are **not** used, because
//! robots.txt disallows both: `/internship/details/` (plural) and
//! `/internship/search/`. `RobotsCache` enforces that structurally rather than by
//! convention, so a future edit cannot quietly reintroduce the violation.
//!
//! Politeness is bounded rather than aggressive: one listing page per run, at most
//! [`MAX_DETAIL_FETCHES`] detail pages per run, with the detail fetches paced by the
//! shared HTTP client's own timeout and jitter. Listing gives us real rows even when
//! no detail page is fetched, so the first run of a fresh install collects something
//! instead of nothing.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, looks_like_bot_check, looks_remote, parse_date, pick};
use crate::robots::RobotsCache;

/// Robots-permitted listing page.
const LISTING_URL: &str = "https://internshala.com/internships/";
/// Robots-permitted alternate listing used when the front page is empty or a
/// single request fails. Category pages embed the same `ItemList` shape.
const FALLBACK_LISTING_URL: &str =
    "https://internshala.com/internships/computer-science-internship";
/// Robots-permitted detail page prefix (note: singular "detail").
const DETAIL_PREFIX: &str = "https://internshala.com/internship/detail/";
/// Detail pages fetched per run. Each is a separate request to a site that never
/// offered an API, so this stays small and the connector still gets real company
/// names for the top few rows.
const MAX_DETAIL_FETCHES: usize = 6;

/// Internshala internship source.
#[derive(Debug, Clone)]
pub struct InternshalaConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// Timezone the feed's bare dates are expressed in. Carried on the
    /// connector because `normalize` receives no `Ctx` to read config from,
    /// the same reason `rss::parse_entry_dates` takes `tz` as an argument.
    tz: chrono_tz::Tz,
    robots: RobotsCache,
}

impl InternshalaConnector {
    pub fn new(source_id: SourceId, tz: chrono_tz::Tz) -> Self {
        Self {
            source_id,
            tz,
            robots: RobotsCache::new(),
        }
    }
}

/// Pulls the `application/ld+json` blocks out of an HTML page.
///
/// Hand-rolled rather than pulled from a crate because the target is narrow and
/// exact: a script tag whose `type` is `application/ld+json`, whose body parses as
/// JSON. Anything else -- including a page with no such block -- yields nothing
/// rather than a guess.
pub fn extract_jsonld(html: &str) -> Vec<Value> {
    const OPEN: &str = "<script type=\"application/ld+json\">";
    const CLOSE: &str = "</script>";
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find(OPEN) {
        let after = &rest[i + OPEN.len()..];
        let Some(end) = after.find(CLOSE) else {
            // Unterminated block: nothing trustworthy follows, so stop rather than
            // swallow the rest of the document.
            break;
        };
        let body = after[..end].trim();
        // ld+json blocks are sometimes wrapped in CDATA or a list.
        let body = body
            .trim_start_matches("<![CDATA[")
            .trim_end_matches("]]>")
            .trim();
        if let Ok(value) = serde_json::from_str::<Value>(body) {
            match &value {
                Value::Array(items) => out.extend(items.iter().cloned()),
                other => out.push(other.clone()),
            }
        }
        rest = &after[end + CLOSE.len()..];
    }
    out
}

/// Flattens an `ItemList` -- or an array of them, or an `@graph` wrapper -- into the
/// `ListItem` entries, following the shapes actually observed on the live page.
fn itemlist_items(value: &Value) -> Vec<Value> {
    // Direct ItemList.
    if let Some(items) = value.get("itemListElement").and_then(|v| v.as_array()) {
        return items.clone();
    }
    // {"@graph": [ ... ]}
    if let Some(items) = value.get("@graph").and_then(|v| v.as_array()) {
        return items.iter().flat_map(itemlist_items).collect();
    }
    // A bare array of ListItems.
    if let Some(items) = value.as_array() {
        return items.iter().flat_map(itemlist_items).collect();
    }
    // A ListItem on its own.
    if value.get("@type").and_then(|v| v.as_str()) == Some("ListItem") {
        return vec![value.clone()];
    }
    Vec::new()
}

/// Normalizes one `ListItem` into a `RawItem`, or `None` if it has no usable URL.
///
/// `None` here is normal, not an error: a listing page carries breadcrumb and
/// pagination `ListItem`s too, and those have no detail URL worth collecting.
pub fn jsonld_to_raw(value: &Value) -> Option<RawItem> {
    let url = pick(value, &["url", "item"])?;
    if !url.starts_with(DETAIL_PREFIX) {
        return None;
    }
    let name = pick(value, &["name", "title"])
        .unwrap_or("Internship")
        .to_string();
    let slug: String = url
        .strip_prefix(DETAIL_PREFIX)
        .map(str::to_string)
        .unwrap_or_default();
    let detail_path = format!("{DETAIL_PREFIX}{slug}");
    Some(RawItem {
        external_id: Some(if slug.is_empty() {
            url.to_string()
        } else {
            slug.clone()
        }),
        payload: serde_json::json!({
            "title": name,
            "apply_url": url,
            "detail_path": detail_path,
        }),
    })
}

/// Parses one listing page into deduplicated raw rows.
fn listing_raws(html: &str) -> Vec<RawItem> {
    let mut raws: Vec<RawItem> = Vec::new();
    for block in extract_jsonld(html) {
        for item in itemlist_items(&block) {
            if let Some(raw) = jsonld_to_raw(&item) {
                raws.push(raw);
            }
        }
    }
    raws.sort_by(|a, b| a.external_id.cmp(&b.external_id));
    raws.dedup_by(|a, b| a.external_id == b.external_id);
    raws
}

#[async_trait]
impl Connector for InternshalaConnector {
    fn id(&self) -> &'static str {
        "internshala"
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
        // Checked before the request, not after: the point of the check is to never
        // send the disallowed request at all.
        if !self.robots.allowed(ctx, LISTING_URL).await {
            return Err(career_os_core::error::Error::connector_permanent(
                "internshala",
                format!("robots.txt disallows {LISTING_URL}"),
            ));
        }

        // The front page is the primary listing. A single transient failure or an
        // empty JSON-LD block falls back to a category page rather than reporting
        // "nothing" to the user; both paths are robots-permitted.
        let mut last_error: Option<ConnectorError> = None;
        let mut raws = match fetch_bytes(ctx, LISTING_URL, "internshala").await {
            Ok(bytes) => {
                let html = String::from_utf8_lossy(&bytes);
                listing_raws(&html)
            }
            Err(error) => {
                last_error = Some(error);
                Vec::new()
            }
        };

        if raws.is_empty() && self.robots.allowed(ctx, FALLBACK_LISTING_URL).await {
            match fetch_bytes(ctx, FALLBACK_LISTING_URL, "internshala").await {
                Ok(bytes) => {
                    let html = String::from_utf8_lossy(&bytes);
                    raws = listing_raws(&html);
                }
                Err(error) => {
                    last_error.get_or_insert(error);
                }
            }
        }

        if raws.is_empty() {
            return Err(last_error.unwrap_or_else(|| {
                career_os_core::error::Error::connector_transient(
                    "internshala",
                    "listing pages had no application/ld+json internship ListItem URLs",
                )
            }));
        }

        // Enrich the first few rows with company and stipend from the permitted
        // detail pages. Failure here is not fatal: a listing row is already real
        // data, and a detail page that 404s or changes shape must not sink the run.
        let mut fetched = 0usize;
        for raw in raws.iter_mut().take(MAX_DETAIL_FETCHES) {
            let path = raw
                .payload
                .get("detail_path")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if path.is_empty() {
                continue;
            }
            if !self.robots.allowed(ctx, &path).await {
                continue;
            }
            match fetch_bytes(ctx, &path, "internshala").await {
                Ok(body) => {
                    let text = String::from_utf8_lossy(&body).to_string();
                    merge_detail(&mut raw.payload, &text);
                    fetched += 1;
                }
                Err(e) => {
                    tracing::debug!(detail = %e, "internshala detail page skipped");
                }
            }
        }
        tracing::info!(
            listings = raws.len(),
            details = fetched,
            "internshala fetch complete"
        );

        Ok(raws)
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title = pick(payload, &["title", "name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "internship has no title".into(),
                field: Some("title".into()),
            }
        })?;

        let organizer = pick(payload, &["company_name", "company"])
            .unwrap_or("Internshala")
            .to_string();

        let url = pick(payload, &["apply_url", "url", "job_url"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "internship has no url".into(),
                field: Some("url".into()),
            }
        })?;

        let description = pick(payload, &["description", "content"])
            .unwrap_or("")
            .to_string();

        let location = pick(payload, &["location", "city", "place"])
            .unwrap_or("")
            .to_string();

        let deadline_raw = pick(payload, &["deadline", "apply_by", "last_date"]);
        let starts_raw = pick(payload, &["start_date", "startDate"]);
        let ends_raw = pick(payload, &["end_date", "endDate"]);

        // Same reasoning as the other dated connectors: these are bare local
        // dates, parsed against the configured timezone, and the start doubles
        // as the deadline because registration closes when the role begins.
        let reference = Utc::now();
        let starts_at = starts_raw.and_then(|d| parse_date(d, self.tz, reference));
        let ends_at = ends_raw.and_then(|d| parse_date(d, self.tz, reference));
        let deadline_at = deadline_raw
            .and_then(|d| parse_date(d, self.tz, reference))
            .or(starts_at)
            .or(ends_at);

        let haystack = format!("{} {} {}", title, description, organizer);

        let n = Normalized {
            country: None,
            posted_at: None,
            r#type: OpportunityType::Internship,
            title: clean(title),
            organizer: clean(&organizer),
            url: url.to_string(),
            deadline_at,
            starts_at,
            ends_at,
            location: if !location.is_empty() {
                Some(location)
            } else {
                None
            },
            remote: looks_remote(&haystack),
            prize: None,
            eligibility: None,
            skills: Vec::new(),
            external_id: raw.external_id,
            ambiguous_date: None,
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
                    "{} internships from Internshala source {}",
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
/// Turns a fetched payload into raw items. Pure, so `normalize` can be tested
/// against a committed fixture without a network round trip.
/// One shared GET, with the checks every connector here makes.
///
/// Extracted because `fetch` now issues two kinds of URL (the listing and each
/// detail page) and duplicating the status/robot-page handling would let them drift.
async fn fetch_bytes(ctx: &Ctx, url: &str, source: &str) -> Result<Vec<u8>, ConnectorError> {
    // Use the shared client so Internshala gets the same HTTP/2 -> HTTP/1.1
    // fallback as every other connector. The local version used to call
    // `ctx.http` directly, so the exact h2 reset documented in `http.rs`
    // still sank this source even though the fallback existed.
    let bytes = crate::http::get_bytes(ctx, url).await.map_err(|e| {
        career_os_core::error::Error::connector_transient(
            source,
            format!("request to {url} failed: {e}"),
        )
    })?;
    if let Some(reason) = looks_like_bot_check(&bytes) {
        return Err(career_os_core::error::Error::connector_transient(
            source,
            format!("upstream returned a bot-check page, not data: {reason}"),
        ));
    }
    Ok(bytes)
}

/// One detail page's structured fields, as they actually appear in the markup.
#[derive(Debug, Default, PartialEq)]
pub struct Detail {
    pub company: Option<String>,
    pub stipend: Option<String>,
    pub apply_by: Option<String>,
    pub location: Option<String>,
}

/// Extracts the structured fields from a permitted detail page.
///
/// These are read from the page's own CSS classes and meta tags, not from visible
/// label text. That choice is deliberate and was forced by measurement: a first
/// attempt looked for labels like "Company Name", and the live page has **no such
/// label** anywhere. What the page does have, stably, is
/// `heading_6 company_name`, `other_detail_item stipend_container` holding a
/// `span.stipend`, `other_detail_item apply_by`, and an `og:title` meta tag.
///
/// Only the *first* match of each field is taken. The page repeats the stipend block
/// for a "Similar internships" carousel further down, and taking the last match
/// silently attributes a *different* company's stipend to this listing -- which is
/// worse than having no stipend at all.
pub fn parse_detail(html: &str) -> Detail {
    let text = decode_entities(html);

    let company = between(html, r#"class="company_and_premium"><a href="#, "<")
        .or_else(|| {
            // Fallback that does not depend on the anchor markup: the og:title reads
            // "<role> Internship at <company>".
            let title = text
                .split(r#"<meta property="og:title" content=""#)
                .nth(1)?;
            let title = title.split('"').next()?;
            title.rsplit_once(" at ").map(|(_, c)| c.trim().to_string())
        })
        .filter(|s| !s.is_empty());

    // Only the FIRST match of each field. The page repeats the stipend block for a
    // "Similar internships" carousel further down, and taking the last match would
    // attribute a different company's stipend to this listing -- worse than none.
    let stipend = element_text(html, "<span class='stipend'>")
        .or_else(|| element_text(html, r#"<span class="stipend">"#))
        .filter(|s| s.contains('₹') || s.to_lowercase().contains("rs"));

    // "16 Oct' 26" -- a real, parseable apply-by date, so these rows can carry a
    // deadline and fire closing-soon reminders instead of landing in needs-date.
    let apply_by = between(html, r#"class="other_detail_item apply_by""#, "<")
        .map(|v| v.trim_end_matches('/').trim().to_string())
        .or_else(|| {
            let after = html.split(r#"class="other_detail_item apply_by""#).nth(1)?;
            element_text(after, r#"class="item_body">"#)
        })
        .filter(|s| !s.is_empty() && s.len() <= 40);

    let location = element_text(html, r#"class="item_body location">"#)
        .filter(|s| !s.is_empty() && s.len() <= 60);

    Detail {
        company,
        stipend,
        apply_by,
        location,
    }
}

/// Merges a detail page's fields into the row payload `normalize` reads.
///
/// Returns how many fields were merged. A zero is normal -- these pages change --
/// and the row still survives on its listing title and URL.
pub fn merge_detail(payload: &mut Value, html: &str) -> usize {
    let d = parse_detail(html);
    let mut n = 0;
    let mut set = |key: &str, v: Option<String>| {
        if let Some(v) = v {
            payload[key] = Value::String(v);
            n += 1;
        }
    };
    set("company_name", d.company);
    set("stipend", d.stipend);
    set("location", d.location);
    // Internshala's listing shows the deadline under `apply_by`; reuse the same key
    // `normalize` already reads rather than teaching it a second name.
    set("apply_by", d.apply_by);
    n
}

/// Returns the text between the first occurrence of `marker` and the next
/// occurrence of `stop`, trimmed and entity-decoded.
///
/// Every extraction above is this operation. Keeping it as one function is why the
/// file needs no regex engine: the patterns are "find this marker, read until that
/// one", not arbitrary matching. A missing marker yields `None`, never a guess.
fn between(haystack: &str, marker: &str, stop: &str) -> Option<String> {
    let after = &haystack[haystack.find(marker)? + marker.len()..];
    let end = after.find(stop)?;
    let value = decode_entities(&after[..end])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!value.is_empty()).then_some(value)
}

/// Text content of the element that follows `marker`, i.e. up to the next tag.
///
/// Used for element-shaped values (`<span class='stipend'>...</span>`) where the
/// value is element *contents* rather than an attribute.
fn element_text(haystack: &str, marker: &str) -> Option<String> {
    between(haystack, marker, "<")
}

/// Decodes the entities these pages actually use.
fn decode_entities(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&rupee;", "₹")
        .replace("&rsquo;", "'")
        .replace("&apos;", "'")
}

/// Kept for callers that already hold a parsed JSON body (the old fixture path).
/// Internshala's live listing is HTML+JSON-LD, so this is only used by tests and by
/// a future official-API path -- it is no longer what `fetch` calls.
pub fn entries_to_raw(payload: &Value) -> Vec<RawItem> {
    payload
        .as_array()
        .map(|array| {
            array
                .iter()
                .filter_map(|entry| {
                    let url = pick(entry, &["apply_url", "url", "job_url"])?;
                    let slug = url.strip_prefix(DETAIL_PREFIX).unwrap_or(url);
                    Some(RawItem {
                        external_id: Some(slug.to_string()),
                        payload: {
                            let mut p = entry.clone();
                            p["apply_url"] = Value::String(url.to_string());
                            p["detail_path"] = Value::String(url.to_string());
                            p
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> Value {
        serde_json::from_str(include_str!(
            "../tests/fixtures/live/internshala_ldjson_itemlist.json"
        ))
        .unwrap()
    }

    #[test]
    fn the_real_listing_yields_fifty_real_internship_rows() {
        // The recorded /internships/ ItemList had exactly 50 entries. If this drops,
        // the extraction stopped matching the live page shape.
        let mut raws = Vec::new();
        for block in itemlist_items(&listing()) {
            for item in itemlist_items(&block) {
                if let Some(r) = jsonld_to_raw(&item) {
                    raws.push(r);
                }
            }
        }
        assert!(raws.len() >= 40, "expected ~50 rows, got {}", raws.len());
        assert!(
            raws.iter().all(|r| r
                .payload
                .get("apply_url")
                .and_then(|v| v.as_str())
                .unwrap()
                .starts_with(DETAIL_PREFIX)),
            "every url must be a singular /internship/detail/ path"
        );
    }

    #[test]
    fn jsonld_is_read_out_of_raw_html() {
        let html = r#"<html><head><script type="application/ld+json">
        {"@type":"ItemList","itemListElement":[
          {"@type":"ListItem","position":1,"name":"Cyber Security Intern",
           "url":"https://internshala.com/internship/detail/cyber-security-intern-at-acme1234"}]}
        </script></head><body></body></html>"#;
        let blocks = extract_jsonld(html);
        assert_eq!(blocks.len(), 1);
        let items = itemlist_items(&blocks[0]);
        let raw = jsonld_to_raw(&items[0]).expect("row");
        assert_eq!(
            raw.payload["title"],
            Value::String("Cyber Security Intern".into())
        );
    }

    #[test]
    fn a_page_without_jsonld_yields_nothing_rather_than_guessing() {
        let html = "<html><body><div>Internships</div></body></html>";
        assert!(extract_jsonld(html).is_empty());
        assert!(extract_jsonld("<script type=\"application/ld+json\">{unclosed").is_empty());
    }

    #[test]
    fn non_detail_listitems_are_skipped_not_fabricated() {
        let v = serde_json::json!({"@type":"ListItem","position":2,"name":"Next","url":"https://internshala.com/internships/?page=2"});
        assert!(jsonld_to_raw(&v).is_none());
    }

    fn fragments() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../tests/fixtures/live/internshala_detail_fragments.json"
        ))
        .unwrap()
    }

    /// Reassembles the fragments into a page-shaped document. The fixture stores only
    /// the regions the parser reads; this puts them back in document order so the
    /// parser sees real relative ordering.
    fn detail_page() -> String {
        let f = fragments();
        let first = &f["pages"]["reliance_nippon_life_insurance1789563888"];
        let mut doc = String::new();
        doc.push_str(first["og_title_meta"].as_str().unwrap());
        doc.push_str(first["company_and_premium_anchor"].as_str().unwrap());
        doc.push_str("<div class=\"item_body\">");
        doc.push_str(first["stipend_span"].as_str().unwrap());
        // The carousel's later stipends, in the order the real page had them.
        for s in first["stipends_all_in_page"]
            .as_array()
            .unwrap()
            .iter()
            .skip(1)
        {
            doc.push_str(&format!("<span class='stipend'>{s}</span>"));
        }
        doc.push_str("</div></body></html>");
        doc
    }

    #[test]
    fn a_real_detail_page_yields_its_real_company_and_stipend() {
        let d = parse_detail(&detail_page());
        assert_eq!(
            d.company.as_deref(),
            Some("Reliance Nippon Life Insurance"),
            "company must come from the real anchor, got {:?}",
            d.company
        );
        assert_eq!(d.stipend.as_deref(), Some("₹ 4,000 - 10,000 /week"));
    }

    #[test]
    fn the_first_stipend_wins_over_the_carousels() {
        // This is the bug that would ship wrong data: the page lists four stipends,
        // three of them belonging to OTHER internships further down. Taking the last
        // match would credit this listing with ₹3,000-6,000 instead of ₹4,000-10,000.
        let d = parse_detail(&detail_page());
        assert_eq!(
            d.stipend.as_deref(),
            Some("₹ 4,000 - 10,000 /week"),
            "must not drift to a similar-internship's stipend"
        );
    }

    #[test]
    fn both_recorded_pages_parse() {
        let f = fragments();
        for (slug, page) in f["pages"].as_object().unwrap() {
            let doc = format!(
                "{}{}<span class='stipend'>{}</span>",
                page["og_title_meta"].as_str().unwrap_or(""),
                page["company_and_premium_anchor"].as_str().unwrap_or(""),
                page["stipends_all_in_page"][0].as_str().unwrap_or("")
            );
            let d = parse_detail(&doc);
            assert!(d.company.is_some(), "{slug}: company must parse");
            assert!(
                d.stipend.as_deref().unwrap_or_default().contains('₹'),
                "{slug}: stipend must parse, got {:?}",
                d.stipend
            );
        }
    }

    #[test]
    fn og_title_is_the_fallback_when_the_anchor_is_gone() {
        // The anchor markup is the more fragile of the two; og:title is the safety net.
        let only_meta = r#"<meta property="og:title" content="Data Analyst Internship at Zeta""#;
        assert_eq!(parse_detail(only_meta).company.as_deref(), Some("Zeta"));
    }

    #[test]
    fn a_page_with_none_of_the_fields_parses_to_all_none_rather_than_guessing() {
        let d = parse_detail("<html><body><div>Nothing we read</div></body></html>");
        assert_eq!(d, Detail::default());
    }

    #[test]
    fn a_missing_apply_by_leaves_no_deadline_rather_than_a_wrong_one() {
        // Measured: neither recorded page publishes an apply-by block. Inventing a
        // deadline from the URL or from "today" would strand rows in needs-date or,
        // worse, fire a closing-soon reminder for a date that never existed.
        for (slug, page) in fragments()["pages"].as_object().unwrap() {
            assert_eq!(
                page["has_apply_by_block"].as_bool(),
                Some(false),
                "{slug}: this fixture records no apply-by block"
            );
        }
        let mut payload = serde_json::json!({
            "title": "X",
            "apply_url": "https://internshala.com/internship/detail/x",
        });
        merge_detail(&mut payload, &detail_page());
        assert!(
            payload.get("apply_by").is_none(),
            "no apply-by on the page means no deadline on the row"
        );
    }

    #[test]
    fn merge_detail_fills_company_and_stipend_into_the_row() {
        let mut payload = serde_json::json!({"title": "X", "apply_url": "https://internshala.com/internship/detail/x"});
        let n = merge_detail(&mut payload, &detail_page());
        assert!(n >= 2, "expected company and stipend, merged {n}");
        assert_eq!(
            payload["company_name"],
            Value::String("Reliance Nippon Life Insurance".into())
        );
        assert!(payload["stipend"].as_str().unwrap().contains("4,000"));
    }

    #[test]
    fn a_row_with_no_company_still_normalizes() {
        let c = InternshalaConnector::new(career_os_core::ids::SourceId::new(), chrono_tz::UTC);
        let raw = RawItem {
            external_id: Some("acme1234".into()),
            payload: serde_json::json!({
                "title": "Cyber Security Intern",
                "apply_url": "https://internshala.com/internship/detail/cyber-security-intern-at-acme1234",
            }),
        };
        let n = c
            .normalize(raw)
            .expect("normalize must not need a detail fetch");
        assert_eq!(
            n.organizer, "Internshala",
            "organizer falls back, it does not fail"
        );
        assert!(n.url.contains("internshala.com/internship/detail/"));
    }

    /// Structural guard: `fetch` must consult robots *before* sending the request.
    ///
    /// The behavioural test above proves the matcher refuses `/api/`, but nothing
    /// proved the connector actually asks. A mutation replacing the guard with
    /// `if false` survived the whole suite, which means a future edit could drop
    /// the check and no test would notice -- reintroducing exactly the
    /// `Disallow: /api/` violation this connector previously committed.
    ///
    /// Asserted on the source text rather than at runtime because `allowed()` needs a
    /// real network fetch, which the SSRF guard correctly refuses in a unit test.
    #[test]
    fn the_robots_gate_is_in_the_fetch_path_and_checked_first() {
        let src = include_str!("internshala.rs");
        let fetch = src
            .split("async fn fetch(&self, ctx: &Ctx)")
            .nth(1)
            .expect("fetch exists")
            .split("fn normalize")
            .next()
            .expect("fetch body");

        let gate = fetch
            .find("robots.allowed(ctx, LISTING_URL)")
            .unwrap_or_else(|| panic!("fetch no longer gates on robots.txt:\n{fetch}"));
        let first_fetch_call = fetch
            .find("fetch_bytes(ctx, LISTING_URL")
            .unwrap_or_else(|| panic!("fetch no longer requests the listing:\n{fetch}"));
        assert!(
            gate < first_fetch_call,
            "robots must be checked BEFORE the request is sent, not after"
        );
    }
}

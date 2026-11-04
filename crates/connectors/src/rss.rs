//! Generic RSS/Atom connector (PRD §6, F-30).
//! !
//! Deliberately format-tolerant. Every organisation publishes its jobs or events as
//! a feed with a slightly different idea of the schema, and writing one rigid
//! parser per feed is how a collector ends up silently returning zero items from
//! half its sources. This connector reads a feed and maps whatever fields exist,
//! leaving genuinely absent ones to the pipeline's needs-date queue (F-38).
//! !
//! The five connectors are:
//! | id | kind | auth | schedule |
//! |----|------|------|----------|
//! | `github`    | activity    | optional token | `0 */6 * * *` |
//! | `leetcode`  | activity    | session cookie | `0 */12 * * *` |
//! | `ctftime`   | opportunity | none           | `0 */12 * * *` |
//! | `rss`       | opportunity | none           | `0 */6 * * *` |
//! | `ats`       | opportunity | none           | `0 */6 * * *` |
//! !
//! Two of these are activity connectors, which produce per-day counts rather than
//! opportunities. Their `normalize` returns an error by design: they have no
//! opportunity to produce, and pretending otherwise would let an activity batch be
//! inserted as a job posting.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_bytes, looks_like_error_page, looks_remote, pick, pick_path};

/// Feed source, configured with `{"url": "https://..."}`.
#[derive(Debug, Clone)]
pub struct RssConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
}

impl RssConnector {
    pub fn new(source_id: SourceId) -> Self {
        Self { source_id }
    }

    fn feed_url(ctx: &Ctx) -> Result<String, ConnectorError> {
        match pick(&ctx.config, &["url", "feed", "feedUrl"]) {
            Some(u) => Ok(u.to_string()),
            None => Err(career_os_core::error::Error::connector_permanent(
                "rss",
                "source config is missing a `url`",
            )),
        }
    }
}

/// A parsed feed entry, independent of RSS or Atom dialect.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FeedEntry {
    pub title: Option<String>,
    pub link: Option<String>,
    pub guid: Option<String>,
    pub description: Option<String>,
    pub published: Option<String>,
    /// Atom's `<updated>`, which RSS lacks.
    pub updated: Option<String>,
    pub author: Option<String>,
    pub categories: Vec<String>,
}

/// One parsed feed.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Feed {
    pub title: Option<String>,
    pub entries: Vec<FeedEntry>,
}

/// Parses RSS 2.0 and Atom from the same bytes.
///
/// Written by hand rather than pulled from a crate: the two dialects differ only in
/// element names, and the fields actually used are few enough that a dependency
/// would be more surface area than the parser itself. Both dialects also carry
/// content in CDATA sections, which have to be unwrapped.
pub fn parse_feed(body: &[u8]) -> Result<Feed, ConnectorError> {
    let text = String::from_utf8_lossy(body);
    if let Some(err) = looks_like_error_page(body) {
        return Err(career_os_core::error::Error::connector_transient(
            "rss", err,
        ));
    }

    let doc = roxmltree::Document::parse(&text).map_err(|e| {
        career_os_core::error::Error::connector_permanent(
            "rss",
            format!("feed is not valid XML: {e}"),
        )
    })?;

    let feed_title = doc
        .descendants()
        .find(|n| n.tag_name().name() == "title")
        .and_then(text_of)
        .map(|s| clean(&s));

    // RSS: /rss/channel/item. Atom: /feed/entry.
    let mut entries = Vec::new();
    for node in doc.descendants() {
        let name = node.tag_name().name();
        if name != "item" && name != "entry" {
            continue;
        }

        let mut entry = FeedEntry {
            title: None,
            link: None,
            guid: None,
            description: None,
            published: None,
            updated: None,
            author: None,
            categories: Vec::new(),
        };

        for child in node.descendants() {
            let cn = child.tag_name().name();
            match cn {
                "title" => {
                    entry.title = text_of(child).map(|s| clean(&s));
                }
                // Atom puts the URL in an attribute, RSS in the element body.
                "link" => {
                    let href = child.attribute("href").map(str::to_string);
                    entry.link = href.or_else(|| text_of(child)).map(|s| clean(&s));
                }
                "guid" | "id" => {
                    entry.guid = text_of(child).map(|s| clean(&s));
                }
                "description" | "summary" | "content" => {
                    entry.description = text_of(child).map(unescape_strip_tags);
                }
                "pubDate" | "published" | "dc:date" => {
                    entry.published = text_of(child).map(|s| clean(&s));
                }
                "updated" => {
                    entry.updated = text_of(child).map(|s| clean(&s));
                }
                "author" | "dc:creator" => {
                    entry.author = text_of(child).map(|s| clean(&s));
                }
                "category" => {
                    if let Some(c) = text_of(child) {
                        let c = clean(&c);
                        if !c.is_empty() {
                            entry.categories.push(c);
                        }
                    } else if let Some(term) = child.attribute("term") {
                        entry.categories.push(clean(term));
                    }
                }
                _ => {}
            }
        }

        entries.push(entry);
    }

    if entries.is_empty() {
        // An empty feed is legitimate (a quiet week), so this is not an error — but
        // it is worth surfacing to the health check, which distinguishes "nothing
        // new" from "the feed stopped parsing".
        return Ok(Feed {
            title: feed_title,
            entries,
        });
    }

    Ok(Feed {
        title: feed_title,
        entries,
    })
}

/// Text content of an element, with CDATA unwrapped.
fn text_of(node: roxmltree::Node) -> Option<String> {
    let raw = node.text()?;
    Some(raw.to_string())
}

/// Removes HTML tags from a description and collapses whitespace.
///
/// Feeds routinely put markup in `<description>`. Storing it raw makes the
/// opportunity list unreadable and pollutes the FTS index with tag names.
fn unescape_strip_tags(raw: String) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for c in raw.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    clean(&out)
}

/// Infers an opportunity type from feed text.
///
/// Feeds rarely declare a type, so this reads the title and description. Being
/// wrong here is cheap — the type only affects grouping and iconography — whereas
/// declaring everything an event would hide every job posting.
fn infer_type(text: &str) -> OpportunityType {
    let t = text.to_lowercase();
    const EVENT_HINTS: [&str; 8] = [
        "hackathon",
        "conference",
        "webinar",
        "workshop",
        "competition",
        "fest",
        "bootcamp",
        "summit",
    ];
    const JOB_HINTS: [&str; 9] = [
        "internship",
        "intern ",
        "hiring",
        "job opening",
        "we're hiring",
        "role:",
        "position",
        "vacancy",
        "apply now",
    ];
    if EVENT_HINTS.iter().any(|h| t.contains(h)) {
        OpportunityType::Event
    } else if JOB_HINTS.iter().any(|h| t.contains(h)) {
        OpportunityType::Internship
    } else {
        // A generic feed from a careers page is more often jobs than events, and
        // the pipeline can reclassify from content.
        OpportunityType::Internship
    }
}

#[async_trait]
impl Connector for RssConnector {
    fn id(&self) -> &'static str {
        "rss"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Opportunity
    }

    fn default_schedule(&self) -> &'static str {
        // The PRD default for RSS.
        "0 */6 * * *"
    }

    fn requires_auth(&self) -> bool {
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        let url = Self::feed_url(ctx)?;
        let body = get_bytes(ctx, &url).await?;
        let feed = parse_feed(&body)?;

        // Carry the feed title alongside each entry. It is the fallback organizer
        // for entries with no author, which is most of them, and it is only known
        // at fetch time.
        let feed_title = feed.title.clone();
        Ok(feed
            .entries
            .into_iter()
            .map(|entry| RawItem {
                external_id: entry.guid.clone(),
                payload: serde_json::json!({
                    "entry": entry,
                    "feedTitle": feed_title,
                }),
            })
            .collect())
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        // Accepts both shapes: the wrapped form produced by `fetch`, and a bare
        // entry, so a hand-built RawItem in a test still normalizes.
        let (entry, feed_title): (FeedEntry, Option<String>) = match raw.payload {
            serde_json::Value::Object(ref map) if map.contains_key("entry") => {
                let entry = serde_json::from_value(map["entry"].clone()).map_err(|e| {
                    career_os_core::error::Error::Normalize {
                        reason: format!("rss entry was not the expected shape: {e}"),
                        field: Some("payload".into()),
                    }
                })?;
                let title = map
                    .get("feedTitle")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
                (entry, title)
            }
            other => {
                let entry = serde_json::from_value(other).map_err(|e| {
                    career_os_core::error::Error::Normalize {
                        reason: format!("rss entry was not the expected shape: {e}"),
                        field: Some("payload".into()),
                    }
                })?;
                (entry, None)
            }
        };

        let title = entry
            .title
            .clone()
            .ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "entry has no title".into(),
                field: Some("title".into()),
            })?;

        // A feed entry without a link cannot be verified, stored or clicked, so it
        // is useless. A guid-only entry is better than nothing but still not
        // actionable, so it is not enough.
        let url = entry
            .link
            .clone()
            .ok_or_else(|| career_os_core::error::Error::Normalize {
                reason: "entry has no link".into(),
                field: Some("link".into()),
            })?;

        let description = entry.description.clone();
        let haystack = format!("{title} {}", description.as_deref().unwrap_or(""));

        // Feeds give no deadline field. `pubDate` is the *announcement* date, not a
        // deadline, so it must not be read as one — that is how a feed of
        // already-closed postings ends up looking live. It is recorded as
        // `published` instead and left out of the deadline.
        let n = Normalized {
            country: None,
            posted_at: None,
            r#type: infer_type(&haystack),
            title,
            organizer: organizer_from_feed(feed_title.as_deref(), entry.author.as_deref()),
            url,
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location: None,
            remote: looks_remote(&haystack),
            prize: None,
            eligibility: None,
            skills: entry.categories.clone(),
            external_id: entry.guid.clone(),
            ambiguous_date: None,
            raw: serde_json::to_value(&entry).unwrap_or(Value::Null),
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
                    "{} entries from source {}",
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

/// Organizer fallback for feeds with no author, derived from the feed's own title.
pub fn organizer_from_feed(feed_title: Option<&str>, entry_author: Option<&str>) -> String {
    match (entry_author, feed_title) {
        (Some(a), _) if !a.trim().is_empty() => clean(a),
        (None, Some(f)) if !f.trim().is_empty() => clean(f),
        _ => String::new(),
    }
}

/// Reads the announcement date out of an entry, preferring `updated`.
///
/// `updated` is when the feed last touched the item and `pubDate` is when it was
/// first announced; for our purposes the later one is the more useful signal, and
/// neither is a deadline.
pub fn announcement_date(entry: &FeedEntry) -> Option<&str> {
    entry.updated.as_deref().or(entry.published.as_deref())
}

/// Parses an RSS feed's date fields against a reference instant.
pub fn parse_entry_dates(
    entry: &FeedEntry,
    tz: chrono_tz::Tz,
    reference: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    announcement_date(entry).and_then(|raw| {
        career_os_core::dates::parse_date(raw, tz, reference)
            .ok()
            .map(|p| p.at)
    })
}

/// Deadline candidates in the order feeds actually use them.
pub const DEADLINE_KEYS: [&str; 5] = [
    "deadline",
    "deadline_at",
    "deadlineAt",
    "closingDate",
    "apply_by",
];

/// Feed-level author, as some feeds put the organisation in `<author>` at channel
/// level rather than per item.
pub fn channel_author(payload: &Value) -> Option<String> {
    pick_path(payload, &["channel", "author"]).map(clean)
}

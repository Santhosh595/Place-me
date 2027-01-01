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

use place_me_core::enums::{ConnectorKind, OpportunityType};
use place_me_core::error::{ConnectorError, NormalizeError};
use place_me_core::ids::SourceId;
use place_me_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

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
            None => Err(place_me_core::error::Error::connector_permanent(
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
        return Err(place_me_core::error::Error::connector_transient("rss", err));
    }

    // Feeds in the wild routinely emit HTML named entities (`&rsquo;`,
    // `&mdash;`) that XML does not define, which makes the whole document
    // unparseable and costs every entry in it. Valid feeds parse untouched;
    // only on failure do we rewrite undefined named entities to numeric
    // character references and parse once more.
    let sanitized;
    let doc = match roxmltree::Document::parse(&text) {
        Ok(doc) => doc,
        Err(first) => {
            sanitized = sanitize_undefined_entities(&text);
            roxmltree::Document::parse(&sanitized).map_err(|_| {
                place_me_core::error::Error::connector_permanent(
                    "rss",
                    format!("feed is not valid XML: {first}"),
                )
            })?
        }
    };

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

/// Rewrites named entities XML does not define (`&rsquo;` and friends) to
/// numeric character references, so a feed that is HTML-sloppy rather than
/// broken still parses. XML's five predefined entities and numeric
/// references pass through untouched; an entity with no HTML4 codepoint is
/// dropped (one lost character beats a lost feed). Only called after a
/// strict parse has already failed, so well-formed feeds are never altered.
fn sanitize_undefined_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            // Find the closing ';' within a plausible entity span.
            let semi = bytes[i + 1..]
                .iter()
                .take(32)
                .position(|&b| b == b';')
                .map(|p| i + 1 + p);
            if let Some(semi) = semi {
                let name = &text[i + 1..semi];
                let is_name =
                    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#');
                if is_name {
                    match name {
                        "amp" | "lt" | "gt" | "quot" | "apos" => {
                            out.push_str(&text[i..=semi]);
                        }
                        _ if name.starts_with('#') => {
                            out.push_str(&text[i..=semi]);
                        }
                        _ => {
                            if let Some(cp) = html_entity_codepoint(name) {
                                out.push_str("&#");
                                out.push_str(&cp.to_string());
                                out.push(';');
                            }
                        }
                    }
                    i = semi + 1;
                    continue;
                }
            }
        }
        // Copy one UTF-8 char verbatim.
        let ch_len = utf8_len(bytes[i]);
        let end = (i + ch_len).min(bytes.len());
        out.push_str(&text[i..end]);
        i = end;
    }
    out
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >= 0xF0 {
        4
    } else if first >= 0xE0 {
        3
    } else {
        2
    }
}

/// HTML4 named-entity codepoints (the set feeds actually emit).
fn html_entity_codepoint(name: &str) -> Option<u32> {
    Some(match name {
        "AElig" => 198,
        "Aacute" => 193,
        "Acirc" => 194,
        "Agrave" => 192,
        "Alpha" => 913,
        "Aring" => 197,
        "Atilde" => 195,
        "Auml" => 196,
        "Beta" => 914,
        "Ccedil" => 199,
        "Chi" => 935,
        "Dagger" => 8225,
        "Delta" => 916,
        "ETH" => 208,
        "Eacute" => 201,
        "Ecirc" => 202,
        "Egrave" => 200,
        "Epsilon" => 917,
        "Eta" => 919,
        "Euml" => 203,
        "Gamma" => 915,
        "Iacute" => 205,
        "Icirc" => 206,
        "Igrave" => 204,
        "Iota" => 921,
        "Iuml" => 207,
        "Kappa" => 922,
        "Lambda" => 923,
        "Mu" => 924,
        "Ntilde" => 209,
        "Nu" => 925,
        "OElig" => 338,
        "Oacute" => 211,
        "Ocirc" => 212,
        "Ograve" => 210,
        "Omega" => 937,
        "Omicron" => 927,
        "Oslash" => 216,
        "Otilde" => 213,
        "Ouml" => 214,
        "Phi" => 934,
        "Pi" => 928,
        "Prime" => 8243,
        "Psi" => 936,
        "Rho" => 929,
        "Scaron" => 352,
        "Sigma" => 931,
        "THORN" => 222,
        "Tau" => 932,
        "Theta" => 920,
        "Uacute" => 218,
        "Ucirc" => 219,
        "Ugrave" => 217,
        "Upsilon" => 933,
        "Uuml" => 220,
        "Xi" => 926,
        "Yacute" => 221,
        "Yuml" => 376,
        "Zeta" => 918,
        "aacute" => 225,
        "acirc" => 226,
        "acute" => 180,
        "aelig" => 230,
        "agrave" => 224,
        "alefsym" => 8501,
        "alpha" => 945,
        "amp" => 38,
        "and" => 8743,
        "ang" => 8736,
        "aring" => 229,
        "asymp" => 8776,
        "atilde" => 227,
        "auml" => 228,
        "bdquo" => 8222,
        "beta" => 946,
        "brvbar" => 166,
        "bull" => 8226,
        "cap" => 8745,
        "ccedil" => 231,
        "cedil" => 184,
        "cent" => 162,
        "chi" => 967,
        "circ" => 710,
        "clubs" => 9827,
        "cong" => 8773,
        "copy" => 169,
        "crarr" => 8629,
        "cup" => 8746,
        "curren" => 164,
        "dArr" => 8659,
        "dagger" => 8224,
        "darr" => 8595,
        "deg" => 176,
        "delta" => 948,
        "diams" => 9830,
        "divide" => 247,
        "eacute" => 233,
        "ecirc" => 234,
        "egrave" => 232,
        "empty" => 8709,
        "emsp" => 8195,
        "ensp" => 8194,
        "epsilon" => 949,
        "equiv" => 8801,
        "eta" => 951,
        "eth" => 240,
        "euml" => 235,
        "euro" => 8364,
        "exist" => 8707,
        "fnof" => 402,
        "forall" => 8704,
        "frac12" => 189,
        "frac14" => 188,
        "frac34" => 190,
        "frasl" => 8260,
        "gamma" => 947,
        "ge" => 8805,
        "gt" => 62,
        "hArr" => 8660,
        "harr" => 8596,
        "hearts" => 9829,
        "hellip" => 8230,
        "iacute" => 237,
        "icirc" => 238,
        "iexcl" => 161,
        "igrave" => 236,
        "image" => 8465,
        "infin" => 8734,
        "int" => 8747,
        "iota" => 953,
        "iquest" => 191,
        "isin" => 8712,
        "iuml" => 239,
        "kappa" => 954,
        "lArr" => 8656,
        "lambda" => 955,
        "lang" => 9001,
        "laquo" => 171,
        "larr" => 8592,
        "lceil" => 8968,
        "ldquo" => 8220,
        "le" => 8804,
        "lfloor" => 8970,
        "lowast" => 8727,
        "loz" => 9674,
        "lrm" => 8206,
        "lsaquo" => 8249,
        "lsquo" => 8216,
        "lt" => 60,
        "macr" => 175,
        "mdash" => 8212,
        "micro" => 181,
        "middot" => 183,
        "minus" => 8722,
        "mu" => 956,
        "nabla" => 8711,
        "nbsp" => 160,
        "ndash" => 8211,
        "ne" => 8800,
        "ni" => 8715,
        "not" => 172,
        "notin" => 8713,
        "nsub" => 8836,
        "ntilde" => 241,
        "nu" => 957,
        "oacute" => 243,
        "ocirc" => 244,
        "oelig" => 339,
        "ograve" => 242,
        "oline" => 8254,
        "omega" => 969,
        "omicron" => 959,
        "oplus" => 8853,
        "or" => 8744,
        "ordf" => 170,
        "ordm" => 186,
        "oslash" => 248,
        "otilde" => 245,
        "otimes" => 8855,
        "ouml" => 246,
        "para" => 182,
        "part" => 8706,
        "permil" => 8240,
        "perp" => 8869,
        "phi" => 966,
        "pi" => 960,
        "piv" => 982,
        "plusmn" => 177,
        "pound" => 163,
        "prime" => 8242,
        "prod" => 8719,
        "prop" => 8733,
        "psi" => 968,
        "quot" => 34,
        "rArr" => 8658,
        "radic" => 8730,
        "rang" => 9002,
        "raquo" => 187,
        "rarr" => 8594,
        "rceil" => 8969,
        "rdquo" => 8221,
        "real" => 8476,
        "reg" => 174,
        "rfloor" => 8971,
        "rho" => 961,
        "rlm" => 8207,
        "rsaquo" => 8250,
        "rsquo" => 8217,
        "sbquo" => 8218,
        "scaron" => 353,
        "sdot" => 8901,
        "sect" => 167,
        "shy" => 173,
        "sigma" => 963,
        "sigmaf" => 962,
        "sim" => 8764,
        "spades" => 9824,
        "sub" => 8834,
        "sube" => 8838,
        "sum" => 8721,
        "sup" => 8835,
        "sup1" => 185,
        "sup2" => 178,
        "sup3" => 179,
        "supe" => 8839,
        "szlig" => 223,
        "tau" => 964,
        "there4" => 8756,
        "theta" => 952,
        "thetasym" => 977,
        "thinsp" => 8201,
        "thorn" => 254,
        "tilde" => 732,
        "times" => 215,
        "trade" => 8482,
        "uArr" => 8657,
        "uacute" => 250,
        "uarr" => 8593,
        "ucirc" => 251,
        "ugrave" => 249,
        "uml" => 168,
        "upsih" => 978,
        "upsilon" => 965,
        "uuml" => 252,
        "weierp" => 8472,
        "xi" => 958,
        "yacute" => 253,
        "yen" => 165,
        "yuml" => 255,
        "zeta" => 950,
        "zwj" => 8205,
        "zwnj" => 8204,
        _ => return None,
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
                    place_me_core::error::Error::Normalize {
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
                    place_me_core::error::Error::Normalize {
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
            .ok_or_else(|| place_me_core::error::Error::Normalize {
                reason: "entry has no title".into(),
                field: Some("title".into()),
            })?;

        // A feed entry without a link cannot be verified, stored or clicked, so it
        // is useless. A guid-only entry is better than nothing but still not
        // actionable, so it is not enough.
        let url = entry
            .link
            .clone()
            .ok_or_else(|| place_me_core::error::Error::Normalize {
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
        place_me_core::dates::parse_date(raw, tz, reference)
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

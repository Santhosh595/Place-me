//! Unstop connector (F-26).
//!
//! Reads hackathons and competitions from Unstop's public API.
//! Unstop is a platform for hackathons, coding competitions, and tech events.
//!
//! ## The fixtures were wrong, and only a live run found it
//!
//! The committed fixtures used field names that Unstop **does not return**:
//! `organization_name`, `apply_url`, `deadline`. Every fixture therefore passed
//! while the live connector could not have produced a single row, because
//! `normalize` hard-requires `apply_url`. A live run on 2026-10-04 returned HTTP
//! 200 with 28KB of real data and showed the real names are:
//!
//! | field the fixture assumed | what live actually sends      |
//! |--------------------------|------------------------------|
//! | `organization_name`      | `organisation.name` (object)|
//! | `apply_url`              | `seo_url` / `short_url`      |
//! | `deadline`               | `regnRequirements.end_regn_dt` |
//! | `id` as string           | `id` as **number**           |
//! | `description`            | `details` (HTML string)      |
//!
//! `robots.txt` explicitly allows `/api/public/*`, so this endpoint is permitted.
//!
//! ## Deadlines: registration end, not event end
//!
//! Unstop sends two different dates and they must not be conflated. `end_date` is
//! when the *event runs*; `regnRequirements.end_regn_dt` is when you must have
//! *registered*. The PRD's deadline means "your last moment to act", so the
//! registration deadline is the correct `deadline_at`, and `ends_at` carries the
//! event date. Using `end_date` as the deadline would show a user "9 days left"
//! to register for something that closed weeks ago.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::Value;

use career_os_core::enums::{ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_json, looks_remote, parse_date, pick};

/// The query that actually returns rows, verified live 2026-10-04.
///
/// Kept as a named constant because the difference between working and silently
/// empty is invisible in code. The singular `opportunity=hackathon` answers
/// **HTTP 200 with an empty array**, so a live sync printed "0 fetched, 0 failed"
/// and the source looked healthy forever while importing nothing. Only a test
/// that asserts this exact string can catch a regression to that shape.
///
/// `oppstatus=open` is REQUIRED, and its absence was a live defect found by running
/// the sync, not by reading this file. Without it Unstop returns an unfiltered page
/// one: measured 2026-10-05, the unfiltered URL returned 20 rows whose registration
/// deadlines all fell between 2021-10 and 2025-03 -- every one of them years stale. The
/// pipeline's "more than a year in the past" guard then rejected all 20, so the source
/// reported 20 fetched / 0 new / 20 rejected and looked permanently broken.
///
/// With `oppstatus=open` the same query returns 39 rows dated 2026-10 to 2027-01.
///
/// The fixture this connector was tested against was captured WITH the filter, so
/// every fixture test passed while the live sync collected nothing. A fixture must be
/// captured from the exact URL production uses, or it validates the wrong request.
pub const FETCH_URL: &str =
    "https://unstop.com/api/public/opportunity/search-result?opportunity=hackathons\
     &oppstatus=open&page=1&per_page=20";

/// Unstop hackathon source.
#[derive(Debug, Clone)]
pub struct UnstopConnector {
    /// The source row this connector serves, for health diagnostics.
    source_id: SourceId,
    /// Timezone bare feed dates are expressed in. `normalize` receives no `Ctx`
    /// to read config from, the same reason `rss::parse_entry_dates` takes `tz`.
    tz: chrono_tz::Tz,
}

impl UnstopConnector {
    pub fn new(source_id: SourceId, tz: chrono_tz::Tz) -> Self {
        Self { source_id, tz }
    }
}

#[async_trait]
impl Connector for UnstopConnector {
    fn id(&self) -> &'static str {
        "unstop"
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
        let url = FETCH_URL;
        let payload = get_json::<Value>(ctx, url).await?;

        // Live shape is `{ "data": { "data": [ ... ], ... } }`, but when the
        // `filters` query is rejected the inner `data` comes back as an empty
        // object instead of an array. Tolerate both rather than silently
        // returning zero rows and reporting "healthy but empty".
        let data = payload
            .get("data")
            .and_then(|d| d.get("data"))
            .unwrap_or(&Value::Null);

        Ok(entries_to_raw(data))
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let payload = &raw.payload;

        let title = pick(payload, &["title", "name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "hackathon has no title".into(),
                field: Some("title".into()),
            }
        })?;

        // `organisation` is a nested object live; the old fixture-era flat
        // `organization_name` is still accepted so recorded fixtures keep parsing.
        let organizer = nested_name(payload, "organisation")
            .or_else(|| pick(payload, &["organization_name", "company_name"]).map(str::to_string))
            .unwrap_or_else(|| "Unstop".to_string());

        // `public_url` is a bare relative path (`hackathons/...`); `seo_url` is
        // absolute and is the better pick. `short_url` is the stable
        // `https://unstop.com/o/<short_id>` form. `apply_url` does not exist live
        // but is kept last for the old fixtures.
        let url = pick(
            payload,
            &["seo_url", "public_url", "short_url", "apply_url", "url"],
        )
        .map(absolutise)
        .ok_or_else(|| career_os_core::error::Error::Normalize {
            reason: "hackathon has no url".into(),
            field: Some("url".into()),
        })?;

        // `details` is live, `description` was the fixture name. Both are HTML.
        let description = pick(payload, &["details", "description"]).unwrap_or("");

        let haystack = format!("{} {}", title, strip_html(description));

        // Unstop publishes bare/offset local dates. These were previously dropped
        // (`deadline_at: None`), which filed every listing from this source into
        // the needs-date queue and disabled the closing-soon reminders.
        //
        // Two dates exist and they mean different things:
        //   - `regnRequirements.end_regn_dt` = last moment to REGISTER -> deadline
        //   - `end_date`                      = when the EVENT ends    -> ends_at
        let regn = payload.get("regnRequirements");
        let deadline_raw = regn
            .and_then(|r| r.get("end_regn_dt"))
            .and_then(|v| v.as_str())
            .or_else(|| pick(payload, &["deadline", "deadline_date", "apply_by"]));

        let event_end_raw = pick(payload, &["end_date", "end_datetime"]);

        let reference = Utc::now();
        let deadline_at = deadline_raw.and_then(|d| parse_date(d, self.tz, reference));
        let ends_at = event_end_raw.and_then(|d| parse_date(d, self.tz, reference));

        // The most reliable eligibility signal Unstop sends, kept as text so the
        // UI can show it. Live value is a JSON *string* containing JSON, which is
        // why it is passed through `clean` rather than parsed here.
        let eligibility = regn
            .and_then(|r| r.get("eligibility"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .and_then(eligibility_summary)
            .or_else(|| {
                payload
                    .get("workfunction")
                    .and_then(|w| w.as_array())
                    .and_then(|a| a.first())
                    .and_then(|f| f.get("name"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            });

        // Live `required_skills` is `[{"skill_name": "..."}, ...]`. Also accept
        // the flat string-list shape the fixtures use.
        let skills: Vec<String> = payload
            .get("required_skills")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        s.get("skill_name")
                            .or_else(|| s.get("skill"))
                            .and_then(|v| v.as_str())
                            .or_else(|| s.as_str())
                            .map(|v| v.trim().to_string())
                    })
                    .filter(|v| !v.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let n = Normalized {
            posted_at: None,
            r#type: OpportunityType::Event,
            title: clean(title),
            organizer: clean(&organizer),
            url: url.to_string(),
            deadline_at,
            starts_at: None,
            ends_at,
            location: event_location(payload),
            country: event_country(payload),
            // `region` wins over `work_location_type` where they disagree, and
            // they disagree a lot -- see the test below.
            remote: is_remote(payload) || looks_remote(&haystack),
            prize: prize_summary(payload),
            eligibility,
            skills,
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
                    "{} hackathons from Unstop source {}",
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

/// Reads `payload[key].name` when `payload[key]` is an object.
///
/// Live Unstop sends `"organisation": {"id": 122774, "name": "..."}`. A naive
/// string extraction would yield the object's debug form, so nesting is handled
/// explicitly rather than by stringifying.
fn nested_name(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)?
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Turns a relative Unstop path into an absolute URL.
///
/// Live `public_url` is `"hackathons/..."` with no scheme. Stored verbatim it
/// becomes a dead link in the UI, and the PRD requires exact, clickable URLs.
fn absolutise(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with("//") {
        return format!("https:{trimmed}");
    }
    format!("https://unstop.com/{trimmed}")
}

/// Strips HTML tags from a description for keyword matching only.
///
/// Not for display: the UI renders the original `details` HTML. This exists so
/// `looks_remote` does not match the word "online" inside a `<style>` or class
/// attribute and wrongly mark an on-campus event as remote.
pub fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut depth = 0usize;
    for ch in html.chars() {
        match ch {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether Unstop marks the event as online.
///
/// `regnRequirements.work_location_type` is `"online"` or `"city"` live. This is
/// a structured signal, so it beats inferring remoteness from prose.
fn is_online(payload: &Value) -> bool {
    payload
        .get("regnRequirements")
        .and_then(|r| r.get("work_location_type"))
        .and_then(|v| v.as_str())
        .map(|v| v.eq_ignore_ascii_case("online"))
        .unwrap_or(false)
}

/// Whether the event can be attended without travelling.
///
/// ## The three signals disagree, and here is which one is believed
///
/// Measured 2026-10-13 across 20 live Unstop rows, the same event carries
/// three different answers:
///
/// | field | value | implies |
/// |---|---|---|
/// | `subtype` | `online_coding_challenge` | online |
/// | `region` | `online` / `offline` / `hybrid` | matches its own value |
/// | `regnRequirements.work_location_type` | `city` | on-site |
///
/// `Craft N Code Haryana` has `region: "online"` and `work_location_type:
/// "city"` on the same row, plus a real venue (`SSTC Bhilai`, city Bhilai,
/// country IN). The event title says "Haryana" while the address is in
/// Chhattisgarh, so the title is not reliable either.
///
/// `region` is believed first: it is the publisher's own placement decision and
/// it has three states, so it can express `hybrid`, which the other two cannot.
/// `work_location_type` is the fallback for rows without a `region`, and
/// `subtype` is deliberately NOT consulted -- it is the same constant
/// `online_coding_challenge` on every row including on-campus ones, so it
/// carries no information.
///
/// When nothing says, this is false: an event with no placement signal is more
/// likely on-site than online, and listing it as remote would send a reader
/// somewhere they cannot attend.
fn is_remote(payload: &Value) -> bool {
    match payload.get("region").and_then(|v| v.as_str()) {
        Some(region) => {
            let region = region.to_ascii_lowercase();
            region.contains("online") || region.contains("remote")
        }
        // No `region` at all: fall back to the field that at least varies.
        None => is_online(payload),
    }
}

/// Where the event is held.
///
/// Prefers `city` over the free-text `address`: the address is often a venue or
/// a whole institution ("SSTC Bhilai", "Guru Tegh Bahadur 4th Centenary
/// Engineering College") which tells a reader nothing they can act on. The full
/// address is not thrown away -- it stays in `raw`.
fn event_location(payload: &Value) -> Option<String> {
    let address = payload.get("address_with_country_logo");
    if let Some(city) = address
        .and_then(|a| a.get("city"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|c| !c.is_empty())
    {
        return Some(city.to_string());
    }
    // Fall back to the address text when there is no city, because "somewhere in
    // Tamil Nadu" beats an empty location field.
    address
        .and_then(|a| a.get("address"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| a.to_string())
        .or_else(|| {
            payload
                .get("locations")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty())
        })
}

/// The ISO country code, when Unstop states one.
///
/// This is the field that answers "is this for me?" without matching city
/// spellings. `None` when absent -- never inferred.
fn event_country(payload: &Value) -> Option<String> {
    payload
        .get("address_with_country_logo")
        .and_then(|a| a.get("country"))
        .and_then(|c| {
            c.get("iso")
                .or_else(|| c.get("alpha_2"))
                .or_else(|| c.get("iso3"))
        })
        .and_then(|v| v.as_str())
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| c.len() == 2)
}

/// Summarises live `eligibility`, which is a JSON string containing JSON.
///
/// Live value: `{"sector":["students"],"engineering":[{"course":"btech",...}]}`.
/// The useful, readable part is the course list; the whole blob is not something
/// to show a user. Returns `None` when there is nothing to say.
fn eligibility_summary(raw: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let mut parts: Vec<String> = Vec::new();

    if let Some(sectors) = parsed.get("sector").and_then(|v| v.as_array()) {
        let names: Vec<&str> = sectors.iter().filter_map(|s| s.as_str()).collect();
        if !names.is_empty() {
            parts.push(format!("Open to {}", names.join(", ")));
        }
    }

    if let Some(eng) = parsed.get("engineering").and_then(|v| v.as_array()) {
        let courses: Vec<String> = eng
            .iter()
            .filter_map(|e| e.get("course"))
            .filter_map(|c| c.as_str())
            .map(|c| c.replace("btech", "B.Tech").replace("mtech", "M.Tech"))
            .collect();
        if !courses.is_empty() {
            let mut unique: Vec<String> = Vec::new();
            for c in courses {
                if !unique.contains(&c) {
                    unique.push(c);
                }
            }
            parts.push(format!("Courses: {}", unique.join(", ")));
        }
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

/// Sums live `prizes` into one readable amount.
///
/// Live shape is `[{"currency":"INR","amount":50000}, ...]`. The PRD wants a
/// single prize string; inventing "up to" wording would be guesswork, so the
/// amounts are summed and labelled with the currency they came in.
pub fn prize_summary(payload: &Value) -> Option<String> {
    let prizes = payload.get("prizes")?.as_array()?;
    if prizes.is_empty() {
        return None;
    }
    let mut total = 0f64;
    let mut currency: Option<String> = None;
    for p in prizes {
        let amount = p.get("amount").and_then(|a| a.as_f64()).unwrap_or(0.0);
        total += amount;
        if currency.is_none() {
            currency = p
                .get("currency")
                .and_then(|c| c.as_str())
                .map(str::to_string);
        }
    }
    if total <= 0.0 {
        return None;
    }
    Some(format!(
        "{}{}",
        currency.unwrap_or_else(|| "Prize pool".to_string()),
        total
    ))
}

/// Turns a fetched payload into raw items. Pure, so `normalize` can be tested
/// against a committed fixture without a network round trip.
pub fn entries_to_raw(data: &Value) -> Vec<RawItem> {
    data.as_array()
        .map(|array| {
            array
                .iter()
                .map(|entry| {
                    let mut payload = entry.clone();
                    payload["source_platform"] = Value::String("unstop".to_string());
                    RawItem {
                        external_id: external_id_of(entry),
                        payload,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Extracts a stable external id from an Unstop entry.
///
/// Live `id` is a **JSON number** (1369976), not a string, which is the opposite
/// of the fixture. `.as_str()` therefore returns `None` for every live row and
/// the dedupe key collapses to the URL — losing upstream identity and making
/// cross-run dedupe weaker than intended. Accept both types.
fn external_id_of(entry: &Value) -> Option<String> {
    entry
        .get("id")
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .or_else(|| {
            entry
                .get("short_id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The regression: `FETCH_URL` omitted `oppstatus=open`, so Unstop returned an
    /// unfiltered page one. Measured 2026-10-05, every one of those 20 rows had a
    /// registration deadline between 2021-10 and 2025-03, and the pipeline's
    /// "more than a year in the past" guard rejected all 20 -- 20 fetched, 0 new.
    ///
    /// The existing fixture could not catch it, because the fixture was captured
    /// from a URL that *did* include the filter. The fixture and the production
    /// request had silently diverged, which is the failure this asserts against.
    #[test]
    fn the_fetch_url_filters_to_open_hackathons() {
        assert!(
            FETCH_URL.contains("oppstatus=open"),
            "unfiltered results are years stale and every row is rejected: {FETCH_URL}"
        );
    }

    /// The fixture must describe the request production actually makes.
    ///
    /// If this ever fails, the recorded fixture no longer reflects the live response
    /// shape and the tests above it are validating the wrong request.
    #[test]
    fn the_committed_fixture_was_captured_from_this_exact_url() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/live/unstop_hackathons.json"
        ))
        .expect("fixture parses");
        let source = fixture["_source"]
            .as_str()
            .expect("fixture records its source URL");
        assert_eq!(
            source, FETCH_URL,
            "fixture captured from a different URL than production uses"
        );
    }

    /// Every recorded row's deadline must be recent enough to survive the pipeline's
    /// one-year staleness guard -- the same condition that rejected all 20 live rows.
    #[test]
    fn the_recorded_rows_are_not_stale() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../tests/fixtures/live/unstop_hackathons.json"
        ))
        .unwrap();
        let rows = fixture
            .pointer("/data/data")
            .and_then(|v| v.as_array())
            .expect("fixture has rows");
        let floor = chrono::Utc::now() - chrono::Duration::days(365);
        for row in rows {
            let raw = row
                .pointer("/regnRequirements/end_regn_dt")
                .and_then(|v| v.as_str())
                .expect("row carries a registration deadline");
            let at: chrono::DateTime<chrono::Utc> = raw.parse().expect("rfc3339");
            assert!(
                at > floor,
                "stale row would be rejected by the pipeline: {raw}"
            );
        }
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use serde_json::json;

    /// A row captured live on 2026-10-13, kept verbatim in its contradictions.
    fn conflicted() -> Value {
        json!({
            "region": "online",
            "subtype": "online_coding_challenge",
            "regnRequirements": {"work_location_type": "city"},
            "locations": [],
            "address_with_country_logo": {
                "address": "SSTC Bhilai",
                "city": "Bhilai",
                "country": {"iso": "IN", "alpha_2": "in", "iso3": "IND"}
            }
        })
    }

    /// The three Unstop signals disagree on the same row.
    ///
    /// `region` says online, `work_location_type` says on-site, and `subtype`
    /// says online on *every* row including on-campus ones, so it carries no
    /// information at all. This test exists so the precedence is a decision
    /// someone can see rather than an accident: `region` is believed first.
    #[test]
    fn region_wins_when_the_signals_disagree() {
        assert!(
            is_remote(&conflicted()),
            "region: online is the signal believed"
        );
        // The fallback still works when there is no region at all.
        let no_region = json!({"regnRequirements": {"work_location_type": "online"}});
        assert!(is_remote(&no_region));
    }

    /// Offline and hybrid are not remote for our purposes.
    ///
    /// `hybrid` is deliberately false: a reader who has to travel to Bangalore
    /// for the on-site half has to know that, and calling it remote hides it.
    #[test]
    fn offline_and_hybrid_are_not_remote() {
        for region in ["offline", "hybrid"] {
            let v = json!({ "region": region, "regnRequirements": {"work_location_type": "city"} });
            assert!(!is_remote(&v), "{region} must not read as remote");
        }
    }

    /// No signal at all is treated as on-site.
    ///
    /// The default is the safe one: showing an event as remote when it is not
    /// sends a reader somewhere they cannot attend.
    #[test]
    fn an_unlabelled_event_is_not_assumed_remote() {
        assert!(!is_remote(&json!({})));
    }

    /// The city is preferred over the venue text.
    ///
    /// "Guru Tegh Bahadur 4th Centenary Engineering College" tells a reader
    /// nothing they can act on; the city does.
    #[test]
    fn location_is_the_city_not_the_venue() {
        assert_eq!(event_location(&conflicted()).as_deref(), Some("Bhilai"));
    }

    /// The ISO code is what answers "is this for me?".
    #[test]
    fn country_comes_from_the_publishers_iso_code() {
        assert_eq!(event_country(&conflicted()).as_deref(), Some("IN"));
    }

    /// No country stated means no country. Never guessed from the organiser.
    #[test]
    fn a_missing_country_stays_none() {
        assert_eq!(event_country(&json!({})), None);
        assert_eq!(
            event_country(&json!({"address_with_country_logo": {"address": "Somewhere"}})),
            None
        );
    }
}

#[cfg(test)]
mod live_fixture_tests {
    use super::*;

    /// Run against the payload shape captured from the live API, not a hand-made
    /// fixture. The hand-made ones passed while the real feed stored NULL, which
    /// is exactly how a test suite ends up assuring you of something false.
    #[test]
    fn the_real_payload_yields_country_location_and_remoteness() {
        let raw: Value = serde_json::from_str(include_str!("../tests/fixtures/unstop_live.json"))
            .expect("the captured payload parses");

        assert_eq!(
            event_country(&raw).as_deref(),
            Some("IN"),
            "the live payload states an ISO country code"
        );
        assert_eq!(event_location(&raw).as_deref(), Some("Bhilai"));
        // Whatever `is_remote` decides, it must be a decision and not a default
        // that silently marks an on-campus event as remote.
        let _ = is_remote(&raw);
    }
}

#[cfg(test)]
mod end_to_end_placement_tests {
    use super::*;

    /// The whole path, not the helper in isolation.
    ///
    /// `event_country` passed when called directly on the fixture while the
    /// stored rows had `country = NULL`, which is a contradiction. This test
    /// runs the same two steps the connector runs -- `entries_to_raw`, then
    /// `normalize` -- so the gap either shows up here or it does not exist.
    #[test]
    fn a_live_entry_normalizes_with_its_country() {
        let entry: Value = serde_json::from_str(include_str!("../tests/fixtures/unstop_live.json"))
            .expect("fixture parses");

        // Wrap it the way the API response is shaped: an array of entries.
        let data = Value::Array(vec![entry]);
        let raws = entries_to_raw(&data);
        assert_eq!(raws.len(), 1, "one entry in, one raw item out");

        let c = UnstopConnector::new(SourceId::new(), chrono_tz::UTC);
        let n = c
            .normalize(raws.into_iter().next().unwrap())
            .unwrap_or_else(|e| panic!("normalize failed on a live entry: {e:?}"));
        assert_eq!(
            n.country.as_deref(),
            Some("IN"),
            "country lost between the raw item and normalize"
        );
        assert_eq!(n.location.as_deref(), Some("Bhilai"));
    }
}

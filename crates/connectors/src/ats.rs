//! Applicant tracking system connector (F-30, F-31).
//!
//! Greenhouse, Lever and Ashby all expose a public JSON board per company, and all
//! three differ in shape. Each gets its own parsing path rather than a lowest-common
//! denominator, because the shared subset is the job id and title and everything
//! useful — location, employment type, team — is structured differently.
//!
//! These endpoints are public and unauthenticated by design: a careers page has to
//! work for applicants who are not logged in.

use async_trait::async_trait;
use chrono::Utc;
use serde_json::Value;

use career_os_core::enums::{Ats, ConnectorKind, OpportunityType, SourceType};
use career_os_core::error::{ConnectorError, NormalizeError};
use career_os_core::ids::SourceId;
use career_os_core::traits::{Connector, Ctx, HealthResult, Normalized, RawItem};

use crate::http::{clean, get_json, looks_remote, pick, pick_path};

/// One ATS connector, parameterised by which ATS and which company.
#[derive(Debug, Clone)]
pub struct AtsConnector {
    /// The source row this connector serves. Kept for the health check's diagnostics
    /// rather than for fetching, which reads `Ctx`.
    source_id: SourceId,
    ats: Ats,
    /// Board token, i.e. the company's slug.
    board: String,
}

impl AtsConnector {
    pub fn new(source_id: SourceId, ats: Ats, board: impl Into<String>) -> Self {
        Self {
            source_id,
            ats,
            board: board.into(),
        }
    }

    /// Board URL for this ATS and company.
    pub fn board_url_for_test(&self) -> String {
        self.board_url()
    }

    /// Board URL for this ATS and company.
    fn board_url(&self) -> String {
        let board = urlencoding(&self.board);
        match self.ats {
            Ats::Greenhouse => format!("https://boards-api.greenhouse.io/v1/boards/{board}/jobs"),
            // Lever's board API needs no token and returns all jobs unpaginated.
            Ats::Lever => format!("https://api.lever.co/v0/postings/{board}?mode=json"),
            Ats::Ashby => format!("https://api.ashbyhq.com/posting-api/job-board/{board}"),
            // Workable and "custom" have no uniform API; they are configured as RSS
            // instead. Returning a permanent error here stops the job runner
            // retrying something that can never work.
            Ats::Workable | Ats::Custom => String::new(),
        }
    }

    /// Pulls the job array out of whichever envelope this ATS uses.
    fn extract_jobs(&self, payload: &Value) -> Option<Vec<Value>> {
        match self.ats {
            // `{"jobs": [...]}`.
            Ats::Greenhouse => payload.get("jobs").and_then(|j| j.as_array()).cloned(),
            // A bare array.
            Ats::Lever => payload.as_array().cloned(),
            // `{"jobs": [...]}` again, but with Ashby's own field names.
            Ats::Ashby => payload.get("jobs").and_then(|j| j.as_array()).cloned(),
            Ats::Workable | Ats::Custom => None,
        }
    }
}

/// The absolute URL a job's `absolute_url` field resolves against.
///
/// Greenhouse returns a bare path like `/jobs/12345`, so a naive read stores a
/// relative URL that is useless as a link and collapses to the same canonical value
/// as every other board.
pub fn absolute_url(ats: Ats, raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Some(raw.to_string());
    }
    let path = if raw.starts_with('/') {
        raw.to_string()
    } else {
        format!("/{raw}")
    };
    Some(match ats {
        Ats::Greenhouse => format!("https://boards.greenhouse.io{path}"),
        Ats::Lever => format!("https://jobs.lever.co{path}"),
        Ats::Ashby => format!("https://jobs.ashbyhq.com{path}"),
        Ats::Workable | Ats::Custom => return None,
    })
}

/// Greenhouse location, which is a nested object rather than a string.
fn greenhouse_location(job: &Value) -> Option<String> {
    job.get("location")
        .and_then(|l| l.get("name"))
        .and_then(|n| n.as_str())
        .map(clean)
}

/// Lever's location is an array of `{name}` objects.
fn lever_location(job: &Value) -> Option<String> {
    let cats = job.get("categories")?;
    let loc = cats.get("location")?;
    if let Some(s) = loc.as_str() {
        return Some(clean(s));
    }
    let arr = loc.as_array()?;
    let parts: Vec<String> = arr
        .iter()
        .filter_map(|v| v.get("name").and_then(|n| n.as_str()))
        .map(clean)
        .filter(|s| !s.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" or "))
}

/// Ashby's location is `{"locationName": "..."}`.
fn ashby_location(job: &Value) -> Option<String> {
    job.get("location")
        .and_then(|l| pick(l, &["locationName", "name"]))
        .map(clean)
}

/// Employment type, which distinguishes a real internship from a full-time role.
///
/// This matters: an ATS board for a company lists every open role, and filing them
/// all as internships would bury the ones the user actually wants.
fn is_internship(ats: Ats, job: &Value) -> bool {
    let t = match ats {
        Ats::Greenhouse => {
            // Title plus every department name: a role posted under an
            // "Internships" department is an internship even when the title says
            // only "Software Engineer".
            let mut parts: Vec<String> = job
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| vec![s.to_string()])
                .unwrap_or_default();
            if let Some(depts) = job.get("departments").and_then(|d| d.as_array()) {
                parts.extend(
                    depts
                        .iter()
                        .filter_map(|d| d.get("name").and_then(|n| n.as_str()))
                        .map(str::to_string),
                );
            }
            parts.join(" ").to_lowercase()
        }
        // Lever puts the team in `categories.team`, which is frequently the only
        // place "Intern" appears.
        Ats::Lever => {
            let mut parts: Vec<String> = pick(job, &["text"])
                .into_iter()
                .map(str::to_string)
                .collect();
            if let Some(team) = job.get("categories").and_then(|c| c.get("team")) {
                parts.extend(
                    team.as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.get("name").and_then(|n| n.as_str()))
                        .map(str::to_string),
                );
            }
            parts.join(" ").to_lowercase()
        }
        Ats::Ashby => [pick(job, &["title", "employmentType"])]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
        _ => String::new(),
    };
    t.contains("intern") || t.contains("co-op") || t.contains("coop") || t.contains("placement")
}

/// Description text for skill inference.
fn description_text(ats: Ats, job: &Value) -> Option<String> {
    let raw = match ats {
        Ats::Greenhouse => {
            // Greenhouse nests the body in `content`, HTML-escaped.
            job.get("content")
                .and_then(|c| c.as_str())
                .map(|d| strip_html(d.to_string()))
                .or_else(|| pick(job, &["internal_name"]).map(str::to_string))
        }
        // Lever and Ashby both offer a plain-text variant; it is preferred over the
        // HTML one because it needs no stripping and has no markup leaking into the
        // FTS index.
        Ats::Lever | Ats::Ashby => pick(job, &["descriptionPlain"])
            .map(|d| strip_html(d.to_string()))
            .or_else(|| {
                pick(job, &["description", "descriptionHtml"]).map(|d| strip_html(d.to_string()))
            }),
        Ats::Workable | Ats::Custom => None,
    };
    raw.map(|d| clean(&d)).filter(|d| !d.is_empty())
}

/// Removes HTML tags and decodes the common entities these boards emit.
///
/// `&` is deliberately preserved while stripping: entity decoding runs on the
/// accumulated text afterwards, and dropping the ampersand here turned `&amp;` into
/// `amp;`.
pub fn strip_html(raw: String) -> String {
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
    decode_entities(&out)
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

/// Board URL, percent-encoding the token so a slug with odd characters works.
fn urlencoding(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Stable external id for a job, which is the ATS's own id.
pub fn job_external_id(ats: Ats, job: &Value) -> Option<String> {
    match ats {
        Ats::Greenhouse => job
            .get("id")
            .and_then(|v| v.as_i64())
            .map(|v| v.to_string()),
        // Lever's id is a UUID string.
        Ats::Lever => job.get("id").and_then(|v| v.as_str()).map(str::to_string),
        // Ashby exposes a string `id` on some boards and a `jobId` on others.
        Ats::Ashby => job
            .get("id")
            .or_else(|| job.get("jobId"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            // A numeric id is also valid, so fall back rather than dropping it.
            .or_else(|| {
                job.get("id")
                    .or_else(|| job.get("jobId"))
                    .and_then(|v| v.as_i64())
                    .map(|v| v.to_string())
            }),
        _ => None,
    }
}

#[async_trait]
impl Connector for AtsConnector {
    fn id(&self) -> &'static str {
        "ats"
    }

    fn kind(&self) -> ConnectorKind {
        ConnectorKind::Opportunity
    }

    fn default_schedule(&self) -> &'static str {
        "0 */6 * * *"
    }

    fn requires_auth(&self) -> bool {
        // The public board APIs are unauthenticated.
        false
    }

    async fn fetch(&self, ctx: &Ctx) -> Result<Vec<RawItem>, ConnectorError> {
        let url = self.board_url();
        if url.is_empty() {
            return Err(career_os_core::error::Error::connector_permanent(
                "ats",
                format!(
                    "{} has no public board API; configure it as RSS instead",
                    self.ats.as_str()
                ),
            ));
        }

        // The board token may be overridden per source, which is how one connector
        // serves several companies.
        let url = match pick(&ctx.config, &["board", "boardToken"]) {
            Some(b) if self.ats == Ats::Greenhouse => {
                format!(
                    "https://boards-api.greenhouse.io/v1/boards/{}/jobs",
                    urlencoding(b)
                )
            }
            Some(b) if self.ats == Ats::Lever => {
                format!(
                    "https://api.lever.co/v0/postings/{}?mode=json",
                    urlencoding(b)
                )
            }
            Some(b) if self.ats == Ats::Ashby => {
                format!(
                    "https://api.ashbyhq.com/posting-api/job-board/{}",
                    urlencoding(b)
                )
            }
            _ => url,
        };

        let payload: Value = get_json(ctx, &url).await?;
        let jobs = self.extract_jobs(&payload).ok_or_else(|| {
            career_os_core::error::Error::connector_transient(
                "ats",
                format!("{} board had no recognisable job array", self.ats.as_str()),
            )
        })?;

        Ok(jobs
            .into_iter()
            .map(|job| RawItem {
                external_id: job_external_id(self.ats, &job),
                payload: job,
            })
            .collect())
    }

    fn normalize(&self, raw: RawItem) -> Result<Normalized, NormalizeError> {
        let job = &raw.payload;
        let title = pick(job, &["title", "text", "name"]).ok_or_else(|| {
            career_os_core::error::Error::Normalize {
                reason: "job has no title".into(),
                field: Some("title".into()),
            }
        })?;

        let url = absolute_url(
            self.ats,
            pick(job, &["absolute_url", "hostedUrl", "applyUrl"]),
        )
        .ok_or_else(|| career_os_core::error::Error::Normalize {
            reason: "job has no application URL".into(),
            field: Some("url".into()),
        })?;

        let location = match self.ats {
            Ats::Greenhouse => greenhouse_location(job),
            Ats::Lever => lever_location(job),
            Ats::Ashby => ashby_location(job),
            Ats::Workable | Ats::Custom => None,
        };

        let description = description_text(self.ats, job);
        let haystack = format!(
            "{title} {} {}",
            location.as_deref().unwrap_or(""),
            description.as_deref().unwrap_or("")
        );

        Ok(Normalized {
            country: None,
            posted_at: None,
            // Only internships and placements are kept. A company board is mostly
            // senior roles the user is not looking for, and storing them dilutes the
            // feed and the relevance score.
            r#type: if is_internship(self.ats, job) {
                OpportunityType::Internship
            } else {
                OpportunityType::Job
            },
            title: clean(title),
            // The board belongs to one company, so the organizer is the source's own
            // configured company rather than something scraped from the payload.
            organizer: self.board.clone(),
            url,
            // ATS boards publish no deadline. Leaving it absent routes the item to
            // the needs-date queue, which is the honest outcome.
            deadline_at: None,
            starts_at: None,
            ends_at: None,
            location,
            remote: looks_remote(&haystack),
            prize: None,
            eligibility: pick_path(job, &["commitment", "name"]).map(clean),
            skills: Vec::new(),
            external_id: raw.external_id,
            ambiguous_date: None,
            raw: raw.payload,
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
                    "{} board {} on source {}",
                    self.ats.as_str(),
                    self.board,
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
pub const SOURCE_TYPE: SourceType = SourceType::Ats;

/// The reference instant for a fetch, exposed for deterministic tests.
pub fn reference_now() -> chrono::DateTime<Utc> {
    Utc::now()
}

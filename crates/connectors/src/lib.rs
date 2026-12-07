//! One module per upstream source, each implementing [`Connector`].
//! !
//! Adding a connector must require edits only inside this crate plus one
//! registration line (PRD §6). Each connector keeps all network access in
//! `fetch` and all parsing in `normalize`, so the parsing half is unit-testable
//! against committed fixtures with no network at all.
//! !
//! ## The connectors
//! !
//! | id | kind | auth | schedule |
//! |----|------|------|----------|
//! | `github`           | activity    | optional token | `0 */6 * * *` |
//! | `leetcode`         | activity    | session cookie | `0 */12 * * *` |
//! | `ctftime`          | opportunity | none           | `0 */12 * * *` |
//! | `rss`              | opportunity | none           | `0 */6 * * *` |
//! | `ats`              | opportunity | none           | `0 */6 * * *` |
//! | `simplifyjobs`     | opportunity | none           | `0 */6 * * *` |
//! | `unstop`           | opportunity | none           | `0 */6 * * *` |
//! | `devfolio`         | opportunity | none           | `0 */6 * * *` |
//! | `devpost`          | opportunity | none           | `0 */6 * * *` |
//! | `mlh`              | opportunity | none           | `0 */6 * * *` |
//! | `internshala`      | opportunity | none           | `0 */6 * * *` |
//! | `remotive`         | opportunity | none           | `0 */6 * * *` |
//! | `arbeitnow`        | opportunity | none           | `0 */6 * * *` |
//! | `remoteok`         | opportunity | none           | `0 */6 * * *` |
//! | `jobicy`           | opportunity | none           | `0 */6 * * *` |
//! | `himalayas`        | opportunity | none           | `0 */6 * * *` |
//! | `workingnomads`    | opportunity | none           | `0 */6 * * *` |
//! | `studentperks`     | perk        | none           | `0 0 * * 1` |
//! | `resourify`        | opportunity | none           | `0 */12 * * *` |
//! !
//! Two of these are activity connectors (`github`, `leetcode`). Their `normalize`
//! returns an error by design: they have no opportunity to produce, and pretending
//! otherwise would let an activity batch be inserted as a job posting.

#![forbid(unsafe_code)]

pub mod arbeitnow;
pub mod ats;
pub mod ctftime;
pub mod devfolio;
pub mod devpost;
pub mod github;
pub mod himalayas;
pub mod http;
pub mod internshala;
pub mod jobicy;
pub mod leetcode;
pub mod mlh;
pub mod remoteok;
pub mod remotive;
pub mod resourify;
pub mod robots;
pub mod rss;
pub mod simplifyjobs;
pub mod studentperks;
pub mod unstop;
pub mod workingnomads;
use place_me_core::enums::{Ats, ConnectorKind, SourceType};
use place_me_core::error::Error;
use place_me_core::ids::SourceId;
use place_me_core::traits::{Connector, Ctx, HealthResult};
/// Everything needed to build a connector from a source row.
#[derive(Debug, Clone)]
pub struct ConnectorSpec {
    pub source_id: SourceId,
    pub source_type: SourceType,
    pub config: serde_json::Value,
}
/// Reads the display timezone from a source row's config.
///
/// `build` has no `Ctx` to read global settings from, and `normalize` receives
/// none either, so the timezone the source's bare dates should be interpreted in
/// travels with the source spec. Defaults to `Asia/Kolkata`, the PRD default,
/// rather than to UTC -- a bare `2026-11-02` from an Indian feed means November
/// 2nd in India, and parsing it as UTC shifts the deadline by 5h30m.
fn config_tz(spec: &ConnectorSpec) -> chrono_tz::Tz {
    spec.config
        .get("timezone")
        .or_else(|| spec.config.get("tz"))
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<chrono_tz::Tz>().ok())
        .unwrap_or_else(|| {
            place_me_core::config::DEFAULT_TIMEZONE
                .parse()
                .expect("DEFAULT_TIMEZONE is a valid IANA zone")
        })
}

/// Builds the connector for a source, or `None` for a type with no implementation.
///
/// `None` rather than an error: `place-me verify` asks which sources have no
/// connector, and a list of those is the useful answer.
pub fn build(spec: &ConnectorSpec) -> Option<Box<dyn Connector>> {
    match spec.source_type {
        SourceType::Github => Some(Box::new(github::GithubConnector::new(spec.source_id))),
        SourceType::Leetcode => Some(Box::new(leetcode::LeetcodeConnector::new(spec.source_id))),
        SourceType::Ctftime => Some(Box::new(ctftime::CtftimeConnector::new(spec.source_id))),
        SourceType::Resourify => Some(Box::new(resourify::ResourifyConnector::new(spec.source_id))),
        SourceType::Studentperks => Some(Box::new(studentperks::StudentPerksConnector::new(
            spec.source_id,
        ))),
        SourceType::Rss => Some(Box::new(rss::RssConnector::new(spec.source_id))),
        SourceType::Ats => {
            let ats = spec
                .config
                .get("ats")
                .and_then(|v| v.as_str())
                .and_then(Ats::parse)
                .unwrap_or(Ats::Greenhouse);
            let board = spec
                .config
                .get("board")
                .or_else(|| spec.config.get("boardToken"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some(Box::new(ats::AtsConnector::new(spec.source_id, ats, board)))
        }
        SourceType::Simplifyjobs => Some(Box::new(simplifyjobs::SimplifyJobsConnector::new(
            spec.source_id,
        ))),
        SourceType::Unstop => Some(Box::new(unstop::UnstopConnector::new(
            spec.source_id,
            config_tz(spec),
        ))),
        SourceType::Devfolio => Some(Box::new(devfolio::DevfolioConnector::new(
            spec.source_id,
            config_tz(spec),
        ))),
        SourceType::Devpost => Some(Box::new(devpost::DevpostConnector::new(
            spec.source_id,
            config_tz(spec),
        ))),
        SourceType::Mlh => Some(Box::new(mlh::MLHConnector::new(
            spec.source_id,
            config_tz(spec),
        ))),
        SourceType::Internshala => Some(Box::new(internshala::InternshalaConnector::new(
            spec.source_id,
            config_tz(spec),
        ))),
        SourceType::Remotive => Some(Box::new(remotive::RemotiveConnector::new(spec.source_id))),
        SourceType::Arbeitnow => Some(Box::new(arbeitnow::ArbeitnowConnector::new(spec.source_id))),
        SourceType::Remoteok => Some(Box::new(remoteok::RemoteOkConnector::new(spec.source_id))),
        SourceType::Jobicy => Some(Box::new(jobicy::JobicyConnector::new(spec.source_id))),
        SourceType::Himalayas => Some(Box::new(himalayas::HimalayasConnector::new(spec.source_id))),
        SourceType::Workingnomads => Some(Box::new(workingnomads::WorkingNomadsConnector::new(
            spec.source_id,
        ))),
        SourceType::Scrape => {
            // A generic scrape row may still be a SimplifyJobs repo, decided by
            // its config rather than its type.
            // Matched case-insensitively: the canonical repo slug is
            // `SimplifyJobs`, and a case-sensitive `contains("simplifyjobs")`
            // silently missed every real row, falling through to the RSS
            // connector and fetching the wrong thing.
            let config_str = spec.config.to_string().to_lowercase();
            if config_str.contains("simplifyjobs") {
                Some(Box::new(simplifyjobs::SimplifyJobsConnector::new(
                    spec.source_id,
                )))
            } else {
                Some(Box::new(rss::RssConnector::new(spec.source_id)))
            }
        }
        SourceType::Import | SourceType::Picoctf => None,
    }
}
/// Every connector id, for `place-me doctor`.
pub const CONNECTOR_IDS: [&str; 19] = [
    "github",
    "leetcode",
    "ctftime",
    "rss",
    "ats",
    "simplifyjobs",
    "unstop",
    "devfolio",
    "devpost",
    "mlh",
    "internshala",
    "remotive",
    "arbeitnow",
    "remoteok",
    "jobicy",
    "himalayas",
    "workingnomads",
    "studentperks",
    "resourify",
];
/// The schedule to use when a source row has none of its own.
pub fn default_schedule(source_type: SourceType) -> &'static str {
    match source_type {
        SourceType::Resourify => "0 */12 * * *",
        SourceType::Studentperks => "0 0 * * 1",
        SourceType::Github | SourceType::Rss | SourceType::Ats => "0 */6 * * *",
        SourceType::Leetcode | SourceType::Ctftime => "0 */12 * * *",
        SourceType::Scrape => "0 0 * * *",
        SourceType::Import => "0 0 1 * *",
        // PRD 4.2: internship/hackathon feeds every 6h. These are all listing
        // feeds of that shape; `Scrape` stays daily because generic scrapes are
        // the fragile ones.
        SourceType::Simplifyjobs
        | SourceType::Unstop
        | SourceType::Devfolio
        | SourceType::Devpost
        | SourceType::Mlh
        | SourceType::Internshala
        | SourceType::Remotive
        | SourceType::Arbeitnow
        | SourceType::Remoteok
        | SourceType::Jobicy
        | SourceType::Himalayas
        | SourceType::Workingnomads => "0 */6 * * *",
        // Only reached for an unimplemented source; daily, so `doctor` re-checks
        // without hammering.
        SourceType::Picoctf => "0 0 * * *",
    }
}
/// Whether this source type has a connector at all.
///
/// `Picoctf` is deliberately absent: it has no public API for personal solve
/// history, so the source stays unimplemented and the PRD marks it blocked rather
/// than shipping a scraper that would break the moment the page changed.
pub fn is_implemented(source_type: SourceType) -> bool {
    !matches!(source_type, SourceType::Import | SourceType::Picoctf)
}
/// Runs a healthcheck and converts a failure into a message, so `doctor` can print
/// one line per source rather than handling a `Result` each time.
pub async fn health_line(connector: &dyn Connector, ctx: &Ctx) -> String {
    match connector.healthcheck(ctx).await {
        HealthResult {
            ok: true,
            item_count,
            duration_ms,
            detail,
        } => format!(
            "{:<10} ok    {item_count:>5} items  {duration_ms:>5}ms  {}",
            connector.id(),
            detail.unwrap_or_default()
        ),
        HealthResult {
            ok: false,
            item_count,
            duration_ms,
            detail,
        } => format!(
            "{:<10} FAIL          {item_count:>5}        {duration_ms:>5}ms  {}",
            connector.id(),
            detail.unwrap_or_else(|| "no detail".into())
        ),
    }
}
/// Whether a connector needs credentials before it can return anything useful.
///
/// Used by `doctor` to warn at startup rather than letting every sync fail.
pub fn needs_auth_message(source_type: SourceType) -> Option<&'static str> {
    match source_type {
        SourceType::Leetcode => {
            Some("leetcode needs a session cookie in the source config; without one it reports `unavailable`")
        }
        _ => None,
    }
}

/// Classifies a fetch failure for the job runner's retry decision.
pub fn is_permanent(err: &Error) -> bool {
    err.is_permanent()
}

/// Kind label for logs.
pub fn kind_label(kind: ConnectorKind) -> &'static str {
    kind.as_str()
}

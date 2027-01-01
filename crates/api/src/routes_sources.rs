//! Creating a connector source.
//!
//! **Why this file exists.** Twelve connectors with real fetching code were
//! written and tested, and there was no way to create a source row: `/sources`
//! had GET, PATCH and sync, but no POST. The only non-test code that inserted a
//! source was the import handler, and it created a *disabled* one explicitly so
//! it would "never try to fetch anything". So the extraction machinery existed
//! and could never run -- not through the API, not through the UI, not by a
//! reader. This is that missing POST.
//!
//! # Scheduling
//!
//! The default is `0 0,12 * * *` -- 12:00 and 00:00 in the **profile's**
//! timezone, which is Asia/Kolkata on this install. `is_due` and the worker
//! interpret the cron in the reader's zone (F-13), so "12pm" means 12pm where
//! the reader is rather than 12pm UTC, which is 5:30pm for most of India.
//!
//! New sources start **enabled**: a source the reader just added and that then
//! silently never ran would be indistinguishable from a broken connector. The
//! switch to turn it off lives in Settings and is one click.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use place_me_db::row::string as row_string;
use serde::{Deserialize, Serialize};

use place_me_core::enums::{SourceHealth, SourceType};
use place_me_core::ids::SourceId;
use place_me_core::models::{Source, SourcePatch};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Twice a day, on the hour, in the reader's timezone.
pub const DEFAULT_SCHEDULE: &str = "0 0,12 * * *";

/// What the reader is choosing between. Deliberately a curated list rather than
/// every `SourceType`: `import` is not a thing you schedule, and offering it
/// would put a row in the list that can never produce anything.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceKind {
    pub id: String,
    pub label: String,
    /// What it collects, so the reader is not picking from twelve bare names.
    pub blurb: String,
    /// True when it needs a token or a cookie the reader has to supply.
    pub needs_auth: bool,
    /// The config keys this kind reads, so the form can ask for them.
    pub config_fields: &'static [ConfigField],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigField {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Secrets must not be echoed back into a GET response.
    pub secret: bool,
}

const TEXT: bool = false;
const SECRET: bool = true;

const fn field(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    secret: bool,
) -> ConfigField {
    ConfigField {
        key,
        label,
        placeholder,
        secret,
    }
}

// The arrays are `const`, not built by the helper at runtime: a `&[...]` of
// values returned by a non-const fn is a temporary, and borrowing it into a
// `static` field does not survive the end of the statement.
const MLH_FIELDS: &[ConfigField] = &[];
const ATS_FIELDS: &[ConfigField] = &[
    field("ats", "Board type", "greenhouse | lever | ashby", TEXT),
    field(
        "boards",
        "Board tokens",
        "one token per board, comma separated",
        TEXT,
    ),
];
const RSS_FIELDS: &[ConfigField] = &[field(
    "url",
    "Feed URL",
    "https://example.com/feed.xml",
    TEXT,
)];
const GITHUB_FIELDS: &[ConfigField] = &[field("username", "Username", "octocat", TEXT)];
const LEETCODE_FIELDS: &[ConfigField] = &[
    field("username", "Username", "your handle", TEXT),
    field("session", "Session cookie", "paste the cookie", SECRET),
];

/// The kinds a reader may add, with the fields each one needs.
pub fn kinds() -> Vec<SourceKind> {
    let no_fields: &[ConfigField] = &[];
    vec![
        SourceKind {
            id: "simplifyjobs".into(),
            label: "SimplifyJobs".into(),
            blurb: "New-grad and intern listings, deduplicated by the repo that publishes them."
                .into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "studentperks".into(),
            label: "Student perk catalogue".into(),
            blurb: "A curated list of official student programmes, each linking to the publisher's own page. No key needed.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "resourify".into(),
            label: "Resourify".into(),
            blurb: "Student discounts, free trials, credits and freebies. Perks, not roles -- these never appear in the opportunities feed."
                .into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "unstop".into(),
            label: "Unstop".into(),
            blurb: "Student competitions and internships.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "internshala".into(),
            label: "Internshala".into(),
            blurb: "Indian internships and job listings.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "devfolio".into(),
            label: "Devfolio".into(),
            blurb: "Tech internships and open-source projects.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "devpost".into(),
            label: "Devpost".into(),
            blurb: "Hackathons listed on Devpost.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "ctftime".into(),
            label: "CTFtime".into(),
            blurb: "Capture-the-flag events.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "remotive".into(),
            label: "Remotive".into(),
            blurb: "Remote roles from Remotive's public job API. No key needed.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "arbeitnow".into(),
            label: "Arbeitnow".into(),
            blurb: "Public job-board API with remote and European roles.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "remoteok".into(),
            label: "Remote OK".into(),
            blurb: "Remote roles from Remote OK's public JSON feed.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "jobicy".into(),
            label: "Jobicy".into(),
            blurb: "Remote roles from Jobicy's public API. No key needed.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "himalayas".into(),
            label: "Himalayas".into(),
            blurb: "Remote roles from Himalayas' public API, including expiry dates.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "workingnomads".into(),
            label: "Working Nomads".into(),
            blurb: "Remote roles from Working Nomads' public JSON feed.".into(),
            needs_auth: false,
            config_fields: no_fields,
        },
        SourceKind {
            id: "mlh".into(),
            label: "MLH".into(),
            blurb: "Major League Hackathons from the public season pages. No token needed.".into(),
            needs_auth: false,
            config_fields: MLH_FIELDS,
        },
        SourceKind {
            id: "ats".into(),
            label: "Company boards".into(),
            blurb: "Greenhouse, Lever or Ashby job boards. Needs a board token.".into(),
            needs_auth: true,
            config_fields: ATS_FIELDS,
        },
        SourceKind {
            id: "rss".into(),
            label: "RSS feed".into(),
            blurb: "Any feed that publishes opportunities. Needs its URL.".into(),
            needs_auth: false,
            config_fields: RSS_FIELDS,
        },
        SourceKind {
            id: "github".into(),
            label: "GitHub activity".into(),
            blurb:
                "Commits and activity for a username. This produces ACTIVITY, not opportunities."
                    .into(),
            needs_auth: false,
            config_fields: GITHUB_FIELDS,
        },
        SourceKind {
            id: "leetcode".into(),
            label: "LeetCode".into(),
            blurb: "Solved-problem activity for a username.".into(),
            needs_auth: true,
            config_fields: LEETCODE_FIELDS,
        },
    ]
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSource {
    /// One of the ids from [`kinds`].
    pub kind: String,
    pub name: Option<String>,
    /// Overrides the 12pm/12am default. An empty string means "use the
    /// default" rather than "never run", because a source with no schedule
    /// cannot be picked up by the worker at all and would silently do nothing.
    pub schedule: Option<String>,
    #[serde(default)]
    pub config: serde_json::Value,
    /// Defaults to true. A source just added that never runs is
    /// indistinguishable from a broken connector.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedSource {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub schedule: String,
    pub enabled: bool,
}

/// `GET /sources/kinds` -- what can be added, and what each one needs.
pub async fn list_kinds(State(state): State<AppState>) -> ApiResult<Json<Vec<SourceKind>>> {
    let _ = state;
    Ok(Json(kinds()))
}

/// `POST /sources` — add a connector.
pub async fn create_source(
    State(state): State<AppState>,
    Json(body): Json<CreateSource>,
) -> ApiResult<(StatusCode, Json<CreatedSource>)> {
    let kind_id = body.kind.trim().to_ascii_lowercase();
    let Some(kind) = kinds().into_iter().find(|k| k.id == kind_id) else {
        return Err(ApiError::unprocessable(
            "kind",
            "that is not a connector this build can run",
            state.environment,
        ));
    };

    // A required config key that is missing is refused here rather than left to
    // fail on the first scheduled run: a source that errors every night is
    // worse than one that never got created.
    let config = body.config;
    for f in kind.config_fields {
        if !f.secret {
            let missing = match config.get(f.key) {
                None | Some(serde_json::Value::Null) => true,
                Some(serde_json::Value::String(s)) => s.trim().is_empty(),
                _ => false,
            };
            if missing {
                return Err(ApiError::unprocessable(
                    f.key,
                    format!("{} is required for a {} source", f.label, kind.label),
                    state.environment,
                ));
            }
        }
    }

    let schedule = match body.schedule.as_deref().map(str::trim) {
        None | Some("") => DEFAULT_SCHEDULE.to_string(),
        Some(expr) => {
            // Rejected at creation rather than at 00:00, when `is_due` quietly
            // returns false forever and the source simply never fires.
            if place_me_core::cron::Cron::parse(expr).is_err() {
                return Err(ApiError::unprocessable(
                    "schedule",
                    "that is not a cron expression this build understands",
                    state.environment,
                ));
            }
            expr.to_string()
        }
    };

    let id = SourceId::new();
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| kind.label.clone());

    let source = Source {
        id,
        r#type: SourceType::parse(&kind.id).ok_or_else(|| {
            ApiError::unprocessable("kind", "unknown connector", state.environment)
        })?,
        name,
        enabled: body.enabled,
        schedule,
        config,
        last_run_at: None,
        last_success_at: None,
        last_error: None,
        consecutive_failures: 0,
        health: if body.enabled {
            SourceHealth::Stale
        } else {
            SourceHealth::Disabled
        },
    };

    place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone())
        .upsert(&source)
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(CreatedSource {
            id: id.to_string(),
            kind: kind.id,
            name: source.name,
            schedule: source.schedule,
            enabled: source.enabled,
        }),
    ))
}

/// The public sources a fresh install can start with. All of these are
/// server-rendered pages or public JSON, so there is no key to paste and no
/// reason to make the reader assemble the obvious set by hand.
const QUICK_START_KINDS: &[&str] = &[
    "internshala",
    "simplifyjobs",
    "unstop",
    "devfolio",
    "devpost",
    "mlh",
    "ctftime",
    "remotive",
    "arbeitnow",
    "remoteok",
    "jobicy",
    "himalayas",
    "workingnomads",
    "studentperks",
    "resourify",
];

/// Public RSS feeds that need no key and are useful to a student job search.
///
/// These are ordinary `rss` sources, not new connector types: the generic feed
/// parser already handles them, and a preset keeps the quick-start button from
/// asking the reader to paste seven URLs. Every URL was fetched on 2026-10-27
/// and returned a non-empty RSS/Atom document.
const PUBLIC_FEEDS: &[(&str, &str)] = &[
    (
        "We Work Remotely",
        "https://weworkremotely.com/remote-jobs.rss",
    ),
    ("EU Remote Jobs", "https://euremotejobs.com/feed/"),
    (
        "NoDesk Remote Jobs",
        "https://nodesk.co/remote-jobs/index.xml",
    ),
    ("Jobspresso", "https://jobspresso.co/jobs/feed/"),
    ("Python Job Board", "https://www.python.org/jobs/feed/rss/"),
    // LaraJobs removed 2026-12-25: its `/feed` and successor `/rss` both
    // return 404 since the board rebuild, and its robots.txt disallows the
    // homepage the replacement would have to scrape. A dead preset only
    // manufactures a permanently failing source.
    ("VueJobs", "https://vuejobs.com/feed"),
    ("WordPress Jobs", "https://jobs.wordpress.net/feed/"),
];

/// `POST /sources/quick-start` — make sure the public sources exist, enable
/// them, and queue one sync for each.
///
/// This is the empty-state button. It is deliberately separate from
/// `sync-all`: `sync-all` respects the reader's switches, while quick-start is
/// an explicit "set up the public feeds and fetch them now" action. It never
/// touches a source type outside the public set and never changes a config the
/// reader supplied.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickStartBody {
    /// Public sources created because the row did not exist.
    pub created: usize,
    /// Existing public sources that were switched back on.
    pub reenabled: usize,
    /// Every enabled source considered for this sync.
    pub sources: usize,
    /// Jobs actually queued (deduped by the job repo).
    pub queued: usize,
    pub expired_deleted: u64,
    pub expired_kept: u64,
    pub jobs: Vec<String>,
}

pub async fn quick_start(State(state): State<AppState>) -> ApiResult<Json<QuickStartBody>> {
    let repo = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone());
    let existing = repo.list().await.map_err(ApiError::from)?;
    let mut created = 0usize;
    let mut reenabled = 0usize;

    for kind_id in QUICK_START_KINDS {
        let Some(kind) = kinds().into_iter().find(|k| k.id == *kind_id) else {
            continue;
        };
        let Some(source_type) = SourceType::parse(&kind.id) else {
            continue;
        };

        if let Some(current) = existing.iter().find(|s| s.r#type == source_type) {
            if !current.enabled {
                let patch = SourcePatch {
                    enabled: Some(true),
                    schedule: None,
                    config: None,
                };
                repo.patch(current.id, &patch)
                    .await
                    .map_err(ApiError::from)?;
                reenabled += 1;
            }
            continue;
        }

        let source = Source {
            id: SourceId::new(),
            r#type: source_type,
            name: kind.label.clone(),
            enabled: true,
            schedule: place_me_connectors::default_schedule(source_type).to_string(),
            config: serde_json::json!({}),
            last_run_at: None,
            last_success_at: None,
            last_error: None,
            consecutive_failures: 0,
            health: SourceHealth::Stale,
        };
        repo.upsert(&source).await.map_err(ApiError::from)?;
        created += 1;
    }

    for (name, url) in PUBLIC_FEEDS {
        if let Some(current) = existing.iter().find(|s| s.name == *name) {
            if !current.enabled {
                let patch = SourcePatch {
                    enabled: Some(true),
                    schedule: None,
                    config: None,
                };
                repo.patch(current.id, &patch)
                    .await
                    .map_err(ApiError::from)?;
                reenabled += 1;
            }
            continue;
        }

        let source = Source {
            id: SourceId::new(),
            r#type: SourceType::Rss,
            name: (*name).to_string(),
            enabled: true,
            schedule: place_me_connectors::default_schedule(SourceType::Rss).to_string(),
            config: serde_json::json!({ "url": url }),
            last_run_at: None,
            last_success_at: None,
            last_error: None,
            consecutive_failures: 0,
            health: SourceHealth::Stale,
        };
        repo.upsert(&source).await.map_err(ApiError::from)?;
        created += 1;
    }

    let sync = queue_enabled(&state).await?;
    Ok(Json(QuickStartBody {
        created,
        reenabled,
        sources: sync.sources,
        queued: sync.queued,
        expired_deleted: sync.expired_deleted,
        expired_kept: sync.expired_kept,
        jobs: sync.jobs,
    }))
}

/// `POST /sources/sync-all` — fetch every enabled source now.
///
/// One button, because "refresh" on the Opportunities screen should mean "get me
/// current data", and asking which source would make the common case take two
/// clicks to say the obvious thing. Each source is queued separately and
/// deduplicated on `(kind, source)`, so a source already waiting is not queued
/// twice -- pressing refresh twice does not stack two jobs for the same feed.
///
/// Declared **before** `/sources/{id}` in the router so `sync-all` cannot be
/// read as a source id.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAllBody {
    /// Sources considered (enabled ones).
    pub sources: usize,
    /// Jobs actually queued. Less than `sources` when one is already pending.
    pub queued: usize,
    /// Rows deleted by the retention sweep that runs with it.
    pub expired_deleted: u64,
    /// Expired rows deliberately KEPT because the reader is working on them.
    pub expired_kept: u64,
    pub jobs: Vec<String>,
}

pub async fn sync_all(State(state): State<AppState>) -> ApiResult<Json<SyncAllBody>> {
    Ok(Json(queue_enabled(&state).await?))
}

async fn queue_enabled(state: &AppState) -> ApiResult<SyncAllBody> {
    let sources = place_me_db::repo_ops::SqliteSourceRepo::new(state.pool.clone())
        .list()
        .await
        .map_err(ApiError::from)?;

    let enabled: Vec<_> = sources.into_iter().filter(|s| s.enabled).collect();
    let jobs = place_me_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
    let mut ids = Vec::new();

    for s in &enabled {
        match jobs
            .enqueue_at_for(
                place_me_core::enums::JobKind::Sync,
                serde_json::to_value(place_me_jobs::JobPayload::source(s.id)).unwrap_or_default(),
                state.now(),
                s.id.0.to_string(),
            )
            .await
        {
            Ok(id) => ids.push(id.0.to_string()),
            // The queue dedupes on (kind, source), so this arm means "one was
            // already waiting" rather than a failure.
            Err(_) => continue,
        }
    }

    // Retention runs with the refresh rather than on its own schedule: the
    // moment we learn an opportunity has ended is the moment we know it can be
    // removed, so tying the two keeps the table from growing between presses.
    let (expired_deleted, expired_kept) =
        place_me_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone())
            .purge_expired_untracked(state.now())
            .await
            .map_err(ApiError::from)?;

    Ok(SyncAllBody {
        sources: enabled.len(),
        queued: ids.len(),
        expired_deleted,
        expired_kept,
        jobs: ids,
    })
}

/// `GET /opportunities/facets` — which skills and companies actually occur.
///
/// The filter bar is built from **this**, not from the dictionary. Two reasons:
///
///  1. The dictionary has 95 skills; a fresh install uses three of them. Offering
///     95 checkboxes to filter by is a worse interface than offering the ones
///     that would actually change the result.
///  2. It stays correct as the corpus grows without the frontend being told.
///
/// Skills are returned already grouped by dictionary category and sorted by how
/// often they occur, so the picker can show "most common here" without knowing
/// anything about the taxonomy.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facet {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyFacet {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facets {
    pub skills: Vec<Facet>,
    pub companies: Vec<CompanyFacet>,
    /// Per-source counts over the same population as `total`, so a stat like
    /// "how many sources feed this list" cannot be derived from a truncated
    /// first page and under-report by however much the page happened to hold.
    pub sources: Vec<Facet>,
    pub total: i64,
}

pub async fn facets(State(state): State<AppState>) -> ApiResult<Json<Facets>> {
    use sqlx::Row as _;
    use std::collections::BTreeMap;

    // The population the default opportunity listing shows: live rows only
    // (not archived/dismissed), undated rows excluded (they park in their own
    // review queue), and seed/test rows excluded. Facets describing any other
    // set would disagree with the list they facet.
    let rows = sqlx::query(
        "SELECT skills, organizer, source_id FROM opportunities
          WHERE status NOT IN ('archived', 'dismissed', 'needs_date')
            AND is_seed = 0 AND is_test = 0",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let source_names: BTreeMap<String, String> = sqlx::query("SELECT id, name FROM sources")
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::from)?
        .iter()
        .map(|r| (r.get::<String, _>("id"), r.get::<String, _>("name")))
        .collect();

    let mut skills: BTreeMap<String, i64> = BTreeMap::new();
    let mut companies: BTreeMap<String, i64> = BTreeMap::new();
    let mut sources_by_id: BTreeMap<String, i64> = BTreeMap::new();
    let total = rows.len() as i64;

    for row in &rows {
        let raw = row_string(row, "skills");
        // `skills` is a JSON array; an unreadable one is skipped rather than
        // failing the whole facets call, because a facets endpoint that 500s on
        // one bad row takes the filter bar down entirely.
        if let Ok(list) = serde_json::from_str::<Vec<String>>(&raw) {
            for s in list {
                if !s.trim().is_empty() {
                    *skills.entry(s).or_insert(0) += 1;
                }
            }
        }
        let org = row_string(row, "organizer");
        if !org.trim().is_empty() {
            *companies.entry(org).or_insert(0) += 1;
        }
        let source_id = row_string(row, "source_id");
        if !source_id.trim().is_empty() {
            *sources_by_id.entry(source_id).or_insert(0) += 1;
        }
    }

    // Merge by display name: two source rows can share a name (a re-added
    // feed), and the reader counts sources by the name they see.
    let mut sources_map: BTreeMap<String, i64> = BTreeMap::new();
    for (id, count) in sources_by_id {
        let name = source_names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| "Unknown source".to_string());
        *sources_map.entry(name).or_insert(0) += count;
    }
    let mut sources: Vec<Facet> = sources_map
        .into_iter()
        .map(|(name, count)| Facet { name, count })
        .collect();
    sources.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

    // Most common first, alphabetical within a count, so the order is stable
    // between requests -- a facet list that reshuffles makes the bar unusable.
    let mut skills: Vec<Facet> = skills
        .into_iter()
        .map(|(name, count)| Facet { name, count })
        .collect();
    skills.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

    let mut companies: Vec<CompanyFacet> = companies
        .into_iter()
        .map(|(name, count)| CompanyFacet { name, count })
        .collect();
    companies.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

    Ok(Json(Facets {
        skills,
        companies,
        sources,
        total,
    }))
}

//! The Apps endpoints.
//!
//! - `GET    /apps`              the built-in catalogue merged with the reader's
//! - `POST   /apps`              add one of the reader's own
//! - `DELETE /apps/{id}`         remove one of the reader's own
//! - `POST   /apps/{id}/open`    record an open, for "frequently used"
//!
//! # The handover rule, and where it lives
//!
//! Deciding "open the native app, else the web" happens in the **browser**, not
//! here: only the page can observe whether it lost visibility to a handing-off
//! app. What the server owns is the data that rule needs — the web URL, the app
//! scheme, and the record of what has been opened — and the refusal to guess.
//! `/open` takes an id the server already knows, so the recorded name cannot be
//! whatever string the client felt like sending.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};

use career_os_core::apps::{builtin, AppCategory, AppEntry};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

type Repo = career_os_db::repo_apps::SqliteAppRepo;

/// Trailing window for "frequently used".
const FREQUENT_WINDOW_DAYS: i64 = 90;
const FREQUENT_LIMIT: u32 = 8;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrequentApp {
    pub app_id: String,
    pub kind: String,
    pub name: String,
    pub opens: i64,
    pub last_opened: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsView {
    /// Built-ins first, then the reader's, each by category.
    pub builtin: Vec<AppEntry>,
    pub custom: Vec<AppEntry>,
    /// Ranked by opens in the window, then recency.
    pub frequent: Vec<FrequentApp>,
    /// Opens recorded in total. Zero on a fresh install, which is why the
    /// section says "nothing opened yet" rather than showing an empty ranking.
    pub total_opens: i64,
    /// How long to wait before assuming the native app did not take the link.
    pub handover_grace_ms: u32,
    pub categories: Vec<String>,
}

pub async fn list(State(state): State<AppState>) -> ApiResult<Json<AppsView>> {
    let repo = Repo::new(state.pool.clone());
    let custom = repo.list_custom().await.map_err(ApiError::from)?;

    let custom_entries: Vec<AppEntry> = custom
        .into_iter()
        .map(|c| AppEntry {
            builtin: false,
            id: c.id,
            name: c.name,
            category: c.category,
            web_url: c.web_url,
            app_scheme: c.app_scheme,
            icon: c.icon,
        })
        .collect();

    let frequent = repo
        .frequent(state.now(), FREQUENT_WINDOW_DAYS, FREQUENT_LIMIT)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|u| FrequentApp {
            app_id: u.app_id,
            kind: u.kind,
            name: u.name,
            opens: u.opens,
            last_opened: u.last_opened,
        })
        .collect();

    Ok(Json(AppsView {
        total_opens: repo.total_opens().await.map_err(ApiError::from)?,
        builtin: builtin(),
        custom: custom_entries,
        frequent,
        handover_grace_ms: career_os_core::apps::HANDOVER_GRACE_MS,
        categories: AppCategory::ALL
            .iter()
            .map(|c| c.label().to_string())
            .collect(),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddApp {
    pub name: String,
    pub category: String,
    pub web_url: String,
    #[serde(default)]
    pub app_scheme: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

/// Accept only schemes a browser could plausibly hand off.
///
/// A `javascript:` or `data:` URL here would be stored and later rendered as an
/// `href`, so it is refused at the door rather than escaped later.
fn scheme_is_safe(raw: &str) -> bool {
    let Some((scheme, _)) = raw.split_once(':') else {
        return false;
    };
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
    {
        return false;
    }
    // The scheme itself must not be a URL scheme -- that is what happens when a
    // web URL is pasted into the scheme field, and it makes the button do
    // nothing at all.
    !matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "javascript" | "data" | "file" | "blob" | "about"
    )
}

pub async fn add(
    State(state): State<AppState>,
    Json(body): Json<AddApp>,
) -> ApiResult<(StatusCode, Json<AppEntry>)> {
    let Some(category) = AppCategory::parse(&body.category) else {
        return Err(ApiError::unprocessable(
            "category",
            "category must be developer, student or employee",
            state.environment,
        ));
    };
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "name",
            "an app needs a name",
            state.environment,
        ));
    }
    let url = body.web_url.trim();
    // http(s) only. A reader pasting `javascript:...` into a URL field that is
    // later rendered as an href is the one input path here that could execute.
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(ApiError::unprocessable(
            "webUrl",
            "the web link must start with http:// or https://",
            state.environment,
        ));
    }
    let scheme = body
        .app_scheme
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(s) = scheme {
        if !scheme_is_safe(s) {
            return Err(ApiError::unprocessable(
                "appScheme",
                "that is not an app scheme -- use something like myapp:// , not a web url",
                state.environment,
            ));
        }
    }

    // Reject an icon nobody drew. Storing it would render the fallback forever
    // and look like a rendering bug rather than a typo in the request.
    let icon = body.icon.as_deref().unwrap_or("globe");
    if !career_os_core::apps::is_known_icon(icon) {
        return Err(ApiError::unprocessable(
            "icon",
            format!(
                "unknown icon `{icon}` -- pick one of the {} offered",
                career_os_core::apps::ICON_NAMES.len()
            ),
            state.environment,
        ));
    }

    let created = Repo::new(state.pool.clone())
        .add_custom(state.now(), name, category, url, scheme, icon)
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(AppEntry {
            builtin: false,
            id: created.id,
            name: created.name,
            category: created.category,
            web_url: created.web_url,
            app_scheme: created.app_scheme,
            icon: created.icon,
        }),
    ))
}

pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if Repo::new(state.pool.clone())
        .delete_custom(&id)
        .await
        .map_err(ApiError::from)?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::from(career_os_core::error::Error::NotFound {
            entity: "app",
            id,
        }))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedBody {
    pub recorded: bool,
    /// What actually got recorded, resolved server-side.
    pub name: String,
    pub kind: String,
}

/// `POST /apps/{id}/open` — record that an app was opened.
///
/// The name is looked up here, not taken from the request: the log is a history
/// of what the reader opened, and a client-supplied name would let that history
/// say anything.
pub async fn record_open(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<OpenedBody>> {
    let repo = Repo::new(state.pool.clone());

    let (name, kind) = match builtin().into_iter().find(|a| a.id == id) {
        Some(a) => (a.name, "builtin"),
        None => match repo.list_custom().await.map_err(ApiError::from)? {
            a if a.iter().any(|c| c.id == id) => {
                let c = a.iter().find(|c| c.id == id).expect("checked above");
                (c.name.clone(), "custom")
            }
            _ => {
                return Err(ApiError::from(career_os_core::error::Error::NotFound {
                    entity: "app",
                    id,
                }))
            }
        },
    };

    repo.record_open(state.now(), &id, kind, &name)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(OpenedBody {
        recorded: true,
        name,
        kind: kind.to_string(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct FrequentQuery {
    #[serde(default)]
    pub window_days: Option<i64>,
}

/// `GET /apps/frequent` — the ranking on its own, for the dashboard tile.
pub async fn frequent_only(
    State(state): State<AppState>,
    Query(q): Query<FrequentQuery>,
) -> ApiResult<Json<Vec<FrequentApp>>> {
    // Clamped: an unbounded window would let one query scan the whole log.
    let days = q.window_days.unwrap_or(FREQUENT_WINDOW_DAYS).clamp(1, 365);
    let rows = Repo::new(state.pool.clone())
        .frequent(state.now(), days, FREQUENT_LIMIT)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(
        rows.into_iter()
            .map(|u| FrequentApp {
                app_id: u.app_id,
                kind: u.kind,
                name: u.name,
                opens: u.opens,
                last_opened: u.last_opened,
            })
            .collect(),
    ))
}

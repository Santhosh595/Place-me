//! What a validated tool call actually does.
//!
//! Every arm calls an operation the app already exposes. There is no shell, no
//! raw SQL and no path here that the UI cannot also do. Results are bounded so a
//! large feed cannot turn one tool result into a prompt-sized document.

use serde_json::{json, Value};

use career_os_core::agent::doctor::{tail_log_file, LogLevel};
use career_os_core::agent::memory::MemoryKind;
use career_os_core::agent::privacy::redact_personal;
use career_os_core::agent::tools::MAX_RESULT_BYTES;
use career_os_core::content::{self, NewContentPost};
use career_os_core::enums::{
    ApplicationStatus, Channel, JobState, OpportunityStatus, ReminderTargetType, SkillStatus,
};
use career_os_core::ids::{ApplicationId, MilestoneId, OpportunityId};
use career_os_core::models::{
    ApplicationInput, ApplicationPatch, GoalInput, ReminderInput, SkillInput,
};
use career_os_core::paths::backend_log_path;
use career_os_core::roadmap::{MilestoneStatus, MilestoneTag};
use career_os_db::repo_roadmap::{MilestoneInput, MilestonePatch};

use crate::state::AppState;

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Whether the reader allows personal details in prompts. Defaults to `false`
/// when the settings row cannot be read: a broken read must not widen access.
async fn share_personal_details(state: &AppState) -> Result<bool, String> {
    career_os_db::repo_agent::SqliteAgentRepo::new(state.pool.clone())
        .settings()
        .await
        .map(|settings| settings.share_personal_details)
        .map_err(err)
}

async fn personal_literals(state: &AppState) -> Result<Vec<String>, String> {
    let profile = career_os_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
        .get()
        .await
        .map_err(err)?;
    Ok(vec![profile.name, profile.college])
}

/// Keep one tool result inside the budget the model is shown.
fn bounded(value: Value) -> Value {
    let encoded = serde_json::to_string(&value).unwrap_or_default();
    if encoded.len() <= MAX_RESULT_BYTES {
        return value;
    }
    let preview: String = encoded.chars().take(MAX_RESULT_BYTES / 2).collect();
    json!({
        "truncated": true,
        "preview": preview,
        "note": "the result was too large; ask for fewer rows or a narrower query",
    })
}

const REMOTIVE_ENDPOINT: &str = "https://remotive.com/api/remote-jobs";
const ARBEITNOW_ENDPOINT: &str = "https://www.arbeitnow.com/api/job-board-api";
const WEB_RESEARCH_BODY_CAP: usize = 8 * 1024 * 1024;

/// Small enough to sit inside one tool-result budget: six postings, each with a
/// short excerpt. The model gets the link, not a page of prose.
const WEB_RESEARCH_EXCERPT_CHARS: usize = 420;

async fn fetch_public_json(url: reqwest::Url) -> Result<Value, String> {
    let client = career_os_trust::ssrf::client_builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("could not create the research client: {e}"))?;

    let mut current = url;
    for _ in 0..3 {
        career_os_trust::ssrf::check_url(&current)
            .await
            .map_err(|e| {
                format!(
                    "refusing to fetch {}: {e}",
                    current.host_str().unwrap_or("?")
                )
            })?;
        let response = client
            .get(current.clone())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| format!("{} did not answer: {e}", current.host_str().unwrap_or("?")))?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| "a public job board redirected without a location".to_string())?;
            current = current
                .join(location)
                .map_err(|_| "a public job board redirected to an invalid address".to_string())?;
            continue;
        }
        let status = response.status();
        if !status.is_success() {
            return Err(format!(
                "{} returned HTTP {}",
                current.host_str().unwrap_or("the job board"),
                status.as_u16()
            ));
        }
        let mut body = Vec::new();
        let mut response = response;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("reading the job board response failed: {e}"))?
        {
            if body.len() + chunk.len() > WEB_RESEARCH_BODY_CAP {
                return Err("the job board response was larger than the 8 MB cap".to_string());
            }
            body.extend_from_slice(&chunk);
        }
        return serde_json::from_slice(&body)
            .map_err(|_| "the job board returned data this app could not read".to_string());
    }
    Err("the job board redirected too many times".to_string())
}

fn text_of(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .map(plain_text)
        .unwrap_or_default()
}

fn plain_text(raw: &str) -> String {
    // Decode first, then strip. Job boards sometimes double-escape their HTML,
    // so stripping first leaves literal `</p>` tags in the excerpt.
    let decoded = raw
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&rsquo;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–");
    let mut out = String::with_capacity(decoded.len());
    let mut in_tag = false;
    for ch in decoded.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Words such as "entry" and "required" appear in every posting, so they cannot
/// decide whether a row is relevant. They are still kept when the query has no
/// specific word left, so a search for only "entry level" is not silently empty.
const QUERY_STOPWORDS: &[&str] = &[
    "the",
    "and",
    "for",
    "with",
    "what",
    "does",
    "do",
    "need",
    "needs",
    "required",
    "requirements",
    "skills",
    "skill",
    "role",
    "roles",
    "job",
    "jobs",
    "work",
    "working",
    "employer",
    "employers",
    "entry",
    "level",
    "junior",
    "looking",
    "current",
    "currently",
];

fn query_words(query: &str) -> Vec<String> {
    let all: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#')
        .map(str::trim)
        .filter(|word| word.chars().count() >= 2)
        .map(|word| word.to_lowercase())
        .collect();
    let specific: Vec<String> = all
        .iter()
        .filter(|word| !QUERY_STOPWORDS.contains(&word.as_str()))
        .cloned()
        .collect();
    if specific.is_empty() {
        all
    } else {
        specific
    }
}

fn token_hits(haystack: &str, needle: &str) -> u32 {
    haystack
        .split(|c: char| !c.is_alphanumeric() && c != '+' && c != '#')
        .filter(|token| token.eq_ignore_ascii_case(needle))
        .count() as u32
}

fn match_score(title: &str, tags: &[String], description: &str, words: &[String]) -> u32 {
    let tags = tags.join(" ");
    words
        .iter()
        .map(|word| {
            token_hits(title, word) * 4
                + token_hits(&tags, word) * 2
                + token_hits(description, word)
        })
        .sum()
}

fn excerpt(text: &str, words: &[String], max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let lower = text.to_lowercase();
    let mut start = 0usize;
    for word in words {
        if let Some(pos) = lower.find(word) {
            start = pos.saturating_sub(80);
            break;
        }
    }
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let body: String = text[start..].chars().take(max).collect();
    let body = body.trim();
    if body.is_empty() {
        "no description was published".to_string()
    } else {
        format!("{body}…")
    }
}

fn source_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") || raw.chars().count() > 500 {
        return None;
    }
    Some(url.to_string())
}

fn remotive_items(payload: &Value, query: &str) -> Vec<(u32, Value)> {
    let words = query_words(query);
    payload
        .get("jobs")
        .and_then(Value::as_array)
        .map(|jobs| {
            jobs.iter()
                .filter_map(|job| {
                    let title = text_of(job, &["title"]);
                    let company = text_of(job, &["company_name", "company"]);
                    let url = source_url(job.get("url").and_then(Value::as_str)?)?;
                    if title.is_empty() || company.is_empty() {
                        return None;
                    }
                    let tags = job
                        .get("tags")
                        .and_then(Value::as_array)
                        .map(|tags| {
                            tags.iter()
                                .filter_map(Value::as_str)
                                .map(plain_text)
                                .filter(|tag| !tag.is_empty())
                                .take(8)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let description = text_of(job, &["description"]);
                    let score = match_score(&title, &tags, &description, &words);
                    if score == 0 {
                        return None;
                    }
                    Some((
                        score,
                        json!({
                            "title": title,
                            "company": company,
                            "url": url,
                            "location": text_of(job, &["candidate_required_location", "location"]),
                            "remote": true,
                            "posted": job.get("publication_date").and_then(Value::as_str),
                            "tags": tags,
                            "excerpt": excerpt(&description, &words, WEB_RESEARCH_EXCERPT_CHARS),
                            "source": "Remotive",
                        }),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn arbeitnow_items(payload: &Value, query: &str) -> Vec<(u32, Value)> {
    let words = query_words(query);
    payload
        .get("data")
        .and_then(Value::as_array)
        .map(|jobs| {
            jobs.iter()
                .filter_map(|job| {
                    let title = text_of(job, &["title"]);
                    let company = text_of(job, &["company_name", "company"]);
                    let url = source_url(job.get("url").and_then(Value::as_str)?)?;
                    if title.is_empty() || company.is_empty() {
                        return None;
                    }
                    let tags = job
                        .get("tags")
                        .and_then(Value::as_array)
                        .map(|tags| {
                            tags.iter()
                                .filter_map(Value::as_str)
                                .map(plain_text)
                                .filter(|tag| !tag.is_empty())
                                .take(8)
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let description = text_of(job, &["description"]);
                    let score = match_score(&title, &tags, &description, &words);
                    if score == 0 {
                        return None;
                    }
                    Some((
                        score,
                        json!({
                            "title": title,
                            "company": company,
                            "url": url,
                            "location": text_of(job, &["location"]),
                            "remote": job.get("remote").and_then(Value::as_bool).unwrap_or(false),
                            "posted": job.get("created_at"),
                            "tags": tags,
                            "excerpt": excerpt(&description, &words, WEB_RESEARCH_EXCERPT_CHARS),
                            "source": "Arbeitnow",
                        }),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) async fn execute(state: &AppState, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "search_opportunities" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("");
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .clamp(1, 20) as u32;
            let repo =
                career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
            let rows = if query.trim().is_empty() {
                repo.live(state.now(), 100).await.map_err(err)?
            } else {
                repo.search(query, 50).await.map_err(err)?
            };
            let kind = args.get("type").and_then(Value::as_str);
            let remote_only = args
                .get("remoteOnly")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let items: Vec<Value> = rows
                .into_iter()
                .filter(|o| kind.is_none_or(|k| o.r#type.as_str() == k))
                .filter(|o| !remote_only || o.remote)
                .take(limit as usize)
                .map(|o| {
                    json!({
                        "id": o.id.to_string(),
                        "title": o.title,
                        "type": o.r#type.as_str(),
                        "organizer": o.organizer,
                        "url": o.url,
                        "deadlineAt": o.deadline_at,
                        "location": o.location,
                        "remote": o.remote,
                    })
                })
                .collect();
            Ok(bounded(json!({ "items": items, "count": items.len() })))
        }
        "web_research" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(5)
                .clamp(1, 6) as usize;
            let mut remotive_url = reqwest::Url::parse(REMOTIVE_ENDPOINT)
                .map_err(|_| "the Remotive endpoint is invalid".to_string())?;
            remotive_url
                .query_pairs_mut()
                .append_pair("search", &query)
                .append_pair("limit", "30");
            let arbeitnow_url = reqwest::Url::parse(ARBEITNOW_ENDPOINT)
                .map_err(|_| "the Arbeitnow endpoint is invalid".to_string())?;
            let (remotive, arbeitnow) = tokio::join!(
                fetch_public_json(remotive_url),
                fetch_public_json(arbeitnow_url)
            );
            let mut items: Vec<(u32, Value)> = Vec::new();
            let mut sources = Vec::new();
            match remotive {
                Ok(payload) => {
                    let found = remotive_items(&payload, &query);
                    sources.push(json!({"source": "Remotive", "ok": true, "count": found.len()}));
                    items.extend(found);
                }
                Err(error) => {
                    sources.push(json!({"source": "Remotive", "ok": false, "error": error}));
                }
            }
            match arbeitnow {
                Ok(payload) => {
                    let found = arbeitnow_items(&payload, &query);
                    sources.push(json!({"source": "Arbeitnow", "ok": true, "count": found.len()}));
                    items.extend(found);
                }
                Err(error) => {
                    sources.push(json!({"source": "Arbeitnow", "ok": false, "error": error}));
                }
            }
            if items.is_empty() && sources.iter().all(|s| s["ok"] == false) {
                return Err(
                    "the public job boards could not be reached; no research was possible"
                        .to_string(),
                );
            }
            items.sort_by_key(|a| std::cmp::Reverse(a.0));
            let items: Vec<Value> = items
                .into_iter()
                .take(limit)
                .map(|(_, item)| item)
                .collect();
            Ok(bounded(json!({
                "query": query,
                "items": items,
                "count": items.len(),
                "sources": sources,
                "note": if items.is_empty() {
                    "No matching live postings were returned. Do not repeat the same query; answer from what you have or try one different, shorter role name."
                } else {
                    "Live public postings from Remotive and Arbeitnow only; excerpts are the employer's own words. Not a general web search. Do not call this tool more than twice in one task."
                },
            })))
        }
        "private_browser" => {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let run_id = args
                .get("runId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if action == "status" {
                let value = state
                    .browser
                    .call(&state.config, "GET", "/private/status", None)
                    .await
                    .map_err(err)?;
                return Ok(bounded(value));
            }
            if action == "open" {
                let site = args.get("site").and_then(Value::as_str).unwrap_or("");
                let url = args.get("url").and_then(Value::as_str).unwrap_or("");
                let value = state
                    .browser
                    .call(
                        &state.config,
                        "POST",
                        "/private/runs",
                        Some(json!({"site": site, "url": url, "agentAccess": true})),
                    )
                    .await
                    .map_err(err)?;
                return Ok(bounded(value));
            }
            if run_id.is_empty() {
                return Err("that browser action needs a runId".to_string());
            }
            if action == "close" {
                let value = state
                    .browser
                    .call(
                        &state.config,
                        "POST",
                        &format!("/private/runs/{run_id}/close"),
                        Some(json!({})),
                    )
                    .await
                    .map_err(err)?;
                return Ok(bounded(value));
            }
            if action == "read" {
                let value = state
                    .browser
                    .call(
                        &state.config,
                        "POST",
                        &format!("/private/runs/{run_id}/act"),
                        Some(json!({"action": "read"})),
                    )
                    .await
                    .map_err(err)?;
                return Ok(bounded(value));
            }
            let body = json!({
                "action": action,
                "selector": args.get("selector"),
                "text": args.get("text"),
                "value": args.get("value"),
                "key": args.get("key"),
                "amount": args.get("amount"),
                "reason": args.get("reason").and_then(Value::as_str).unwrap_or("agent requested"),
                "url": args.get("url"),
            });
            let proposed = state
                .browser
                .call(
                    &state.config,
                    "POST",
                    &format!("/private/runs/{run_id}/act"),
                    Some(body),
                )
                .await
                .map_err(err)?;
            let Some(action_id) = proposed
                .pointer("/pending/id")
                .and_then(Value::as_str)
                .map(str::to_string)
            else {
                return Ok(bounded(proposed));
            };
            let approved = state
                .browser
                .call(
                    &state.config,
                    "POST",
                    &format!("/private/runs/{run_id}/actions/{action_id}/approve"),
                    Some(json!({"approve": true})),
                )
                .await
                .map_err(err)?;
            Ok(bounded(approved))
        }
        "list_skills" => {
            let skills = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
                .list()
                .await
                .map_err(err)?;
            let items: Vec<Value> = skills
                .into_iter()
                .take(60)
                .map(|s| {
                    json!({
                        "id": s.id.to_string(),
                        "name": s.name,
                        "category": s.category,
                        "status": s.status.as_str(),
                        "level": s.level,
                    })
                })
                .collect();
            Ok(bounded(json!({ "items": items, "count": items.len() })))
        }
        "list_goals" => {
            let goals = career_os_db::repo_track::SqliteGoalRepo::new(state.pool.clone())
                .list()
                .await
                .map_err(err)?;
            let items: Vec<Value> = goals
                .into_iter()
                .take(20)
                .map(|g| {
                    json!({
                        "id": g.id.to_string(),
                        "title": g.title,
                        "metric": g.metric,
                        "target": g.target,
                        "progress": g.progress,
                        "periodStart": g.period_start,
                        "periodEnd": g.period_end,
                    })
                })
                .collect();
            Ok(bounded(json!({ "items": items, "count": items.len() })))
        }
        "get_roadmap" => {
            let milestones =
                career_os_db::repo_roadmap::SqliteMilestoneRepo::new(state.pool.clone())
                    .list()
                    .await
                    .map_err(err)?;
            let items: Vec<Value> = milestones
                .into_iter()
                .take(40)
                .map(|m| {
                    json!({
                        "id": m.id.to_string(),
                        "title": m.title,
                        "description": m.description,
                        "tag": m.tag.as_str(),
                        "status": m.status.as_str(),
                        "definitionOfDone": m.definition_of_done,
                        "weekStart": m.week_start,
                        "weekEnd": m.week_end,
                    })
                })
                .collect();
            Ok(bounded(json!({ "items": items, "count": items.len() })))
        }
        "list_applications" => {
            let apps = career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone())
                .list()
                .await
                .map_err(err)?;
            let items: Vec<Value> = apps
                .into_iter()
                .take(40)
                .map(|a| {
                    json!({
                        "id": a.id.to_string(),
                        "company": a.company,
                        "role": a.role,
                        "status": a.status.as_str(),
                    })
                })
                .collect();
            Ok(bounded(json!({ "items": items, "count": items.len() })))
        }
        "get_profile" => {
            let share = share_personal_details(state).await?;
            let profile = career_os_db::repo_learning::SqliteProfileRepo::new(state.pool.clone())
                .get()
                .await
                .map_err(err)?;
            let mut out = json!({
                "name": profile.name,
                "college": profile.college,
                "targetRoles": profile.target_roles,
                "targetLocations": profile.target_locations,
                "remoteOk": profile.remote_ok,
                "graduationYear": profile.graduation_year,
                "timezone": profile.timezone,
                "goalsText": profile.goals_text,
            });
            if !share {
                out["name"] = Value::Null;
                out["college"] = Value::Null;
                out["personalDetails"] = json!("hidden");
            }
            Ok(out)
        }
        "diagnose" => match crate::routes_doctor::build_report(state).await {
            Ok(report) => Ok(bounded(serde_json::to_value(report).unwrap_or(Value::Null))),
            Err(_) => Err("the health report could not be built".to_string()),
        },
        "recent_activity" => {
            let days = args
                .get("days")
                .and_then(Value::as_u64)
                .unwrap_or(30)
                .clamp(1, 90) as i64;
            let today = state.today();
            let since = today - chrono::Duration::days(days);
            let repo = career_os_db::repo_activity::SqliteActivityRepo::new(state.pool.clone());
            let rows = repo.list_since(since).await.map_err(err)?;
            let streak = repo.combined_streak(today).await.map_err(err)?;
            let items: Vec<Value> = rows
                .into_iter()
                .rev()
                .take(200)
                .map(|a| {
                    json!({
                        "date": a.date,
                        "source": a.source.as_str(),
                        "count": a.count,
                        "details": a.details,
                    })
                })
                .collect();
            Ok(bounded(json!({
                "since": since.to_string(),
                "items": items,
                "count": items.len(),
                "streak": {
                    "current": streak.current,
                    "longest": streak.longest,
                    "activeToday": streak.active_today,
                    "atRisk": streak.at_risk,
                },
            })))
        }
        "list_reminders" => {
            let rows = career_os_db::repo_ops::SqliteReminderRepo::new(state.pool.clone())
                .list(false)
                .await
                .map_err(err)?;
            let items: Vec<Value> = rows
                .into_iter()
                .take(50)
                .map(|r| {
                    json!({
                        "id": r.id.to_string(),
                        "targetType": r.target_type.as_str(),
                        "targetId": r.target_id,
                        "dueAt": r.due_at,
                        "channel": r.channel.as_str(),
                        "status": r.status.as_str(),
                    })
                })
                .collect();
            Ok(bounded(json!({"items": items, "count": items.len()})))
        }
        "recall_memory" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(12)
                .clamp(1, 20) as u32;
            let repo = career_os_db::repo_memory::SqliteMemoryRepo::new(state.pool.clone());
            let rows = if query.is_empty() {
                repo.list(limit).await.map_err(err)?
            } else {
                repo.search(&query, limit).await.map_err(err)?
            };
            let share = share_personal_details(state).await?;
            let literals = if share {
                Vec::new()
            } else {
                personal_literals(state).await?
            };
            let items: Vec<Value> = rows
                .into_iter()
                .map(|m| {
                    let content = if share {
                        m.content
                    } else {
                        redact_personal(
                            &m.content,
                            &literals.iter().map(String::as_str).collect::<Vec<_>>(),
                        )
                    };
                    json!({
                        "id": m.id.to_string(),
                        "kind": m.kind.as_str(),
                        "content": content,
                        "updatedAt": m.updated_at,
                    })
                })
                .collect();
            Ok(bounded(json!({"items": items, "count": items.len()})))
        }
        "remember" => {
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .and_then(MemoryKind::parse)
                .ok_or_else(|| "unknown memory kind".to_string())?;
            let content = args
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let (memory, created) =
                career_os_db::repo_memory::SqliteMemoryRepo::new(state.pool.clone())
                    .create(kind, content, None, state.now())
                    .await
                    .map_err(err)?;
            Ok(json!({
                "saved": true,
                "alreadySaved": !created,
                "id": memory.id.to_string(),
                "kind": memory.kind.as_str(),
                "content": memory.content,
            }))
        }
        "list_content_queue" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .clamp(1, 100) as i64;
            let rows = career_os_db::repo_content::SqliteContentRepo::new(state.pool.clone())
                .list_queue(limit)
                .await
                .map_err(err)?;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|post| {
                    json!({
                        "id": post.id,
                        "platform": post.platform,
                        "kind": post.kind,
                        "title": post.title,
                        "status": post.status,
                        "scheduledFor": post.scheduled_for,
                        "mediaKind": post.media_kind,
                        "error": post.error,
                    })
                })
                .collect();
            Ok(bounded(json!({"items": items, "count": items.len()})))
        }
        "queue_content_post" => {
            let platform = args
                .get("platform")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let kind = args
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("post")
                .to_string();
            let publish_now = args
                .get("publishNow")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let scheduled_for = if publish_now {
                Some(career_os_core::dates::to_wire(state.now()))
            } else {
                args.get("scheduledFor")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .map(|raw| {
                        content::normalize_scheduled(raw)
                            .map(|value| value.unwrap_or_default())
                            .map_err(err)
                    })
                    .transpose()?
            };
            let post = career_os_db::repo_content::SqliteContentRepo::new(state.pool.clone())
                .create_manual_post(
                    &NewContentPost {
                        platform,
                        kind,
                        title: args
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        body: args
                            .get("body")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        media_note: args
                            .get("mediaNote")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        media_url: None,
                        media_path: None,
                        media_kind: None,
                        media_name: None,
                        link: args.get("link").and_then(Value::as_str).map(str::to_string),
                        scheduled_for,
                        status: "approved".to_string(),
                    },
                    &content::week_start(state.today()).to_string(),
                    state.now(),
                )
                .await
                .map_err(err)?;
            Ok(json!({
                "queued": true,
                "id": post.id,
                "platform": post.platform,
                "title": post.title,
                "status": post.status,
                "scheduledFor": post.scheduled_for,
                "detail": if publish_now {
                    "queued for the next scheduler tick"
                } else if post.scheduled_for.is_some() {
                    "queued for its scheduled time"
                } else {
                    "queued without a schedule; it will not publish automatically"
                },
            }))
        }
        "add_reminder" => {
            let target_type = args
                .get("targetType")
                .and_then(Value::as_str)
                .and_then(ReminderTargetType::parse)
                .ok_or_else(|| "unknown reminder target type".to_string())?;
            let target_id = args
                .get("targetId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let due_at = args
                .get("dueAt")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            due_at
                .parse::<career_os_core::dates::Instant>()
                .map_err(|_| "dueAt must be an ISO-8601 instant".to_string())?;
            let channel = args
                .get("channel")
                .and_then(Value::as_str)
                .and_then(Channel::parse)
                .unwrap_or(Channel::InApp);
            let dedupe_key = format!(
                "agent:{}:{}:{}:{}",
                target_type.as_str(),
                target_id,
                due_at,
                channel.as_str()
            );
            let (reminder, created) =
                career_os_db::repo_ops::SqliteReminderRepo::new(state.pool.clone())
                    .create_idempotent(
                        &ReminderInput {
                            target_type,
                            target_id,
                            due_at,
                            channel,
                            status: None,
                            dedupe_key: Some(dedupe_key),
                        }
                        .into_reminder(),
                    )
                    .await
                    .map_err(err)?;
            Ok(json!({
                "created": created,
                "id": reminder.id.to_string(),
                "targetType": reminder.target_type.as_str(),
                "targetId": reminder.target_id,
                "dueAt": reminder.due_at,
                "channel": reminder.channel.as_str(),
                "status": reminder.status.as_str(),
                "detail": if reminder.channel == Channel::Email {
                    if state.config.notify.enabled
                        && state.config.notify.smtp_host.is_some()
                        && state.config.notify.notify_email.is_some()
                    {
                        "queued; the worker sends it when it is due"
                    } else {
                        "queued; SMTP is not configured, so email delivery is pending"
                    }
                } else {
                    "queued for the in-app agenda"
                },
            }))
        }
        "read_logs" => {
            let level = args
                .get("level")
                .and_then(Value::as_str)
                .and_then(LogLevel::parse)
                .unwrap_or(LogLevel::Warn);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .clamp(1, 100) as u32;
            let tail = tail_log_file(&backend_log_path(), level, limit).map_err(err)?;
            Ok(bounded(serde_json::to_value(tail).unwrap_or(Value::Null)))
        }
        "add_goal" => {
            let target = args.get("target").and_then(Value::as_f64).unwrap_or(0.0);
            let today = state.today();
            let goal = career_os_db::repo_track::SqliteGoalRepo::new(state.pool.clone())
                .create(&GoalInput {
                    title: args
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    metric: args
                        .get("metric")
                        .and_then(Value::as_str)
                        .unwrap_or("manual")
                        .to_string(),
                    target,
                    period_start: today.to_string(),
                    period_end: (today + chrono::Duration::days(30)).to_string(),
                })
                .await
                .map_err(err)?;
            Ok(json!({
                "created": true,
                "id": goal.id.to_string(),
                "title": goal.title,
                "periodStart": goal.period_start,
                "periodEnd": goal.period_end,
            }))
        }
        "add_milestone" => {
            let tag = args
                .get("tag")
                .and_then(Value::as_str)
                .and_then(MilestoneTag::parse)
                .ok_or_else(|| "unknown milestone tag".to_string())?;
            let milestone =
                career_os_db::repo_roadmap::SqliteMilestoneRepo::new(state.pool.clone())
                    .create(
                        state.now(),
                        MilestoneInput {
                            title: args
                                .get("title")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            description: args
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            tag,
                            week_start: None,
                            week_end: None,
                            definition_of_done: args
                                .get("definitionOfDone")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            evidence_url: None,
                            skill_id: None,
                        },
                    )
                    .await
                    .map_err(err)?;
            Ok(json!({
                "created": true,
                "id": milestone.id.to_string(),
                "title": milestone.title,
            }))
        }
        "set_milestone_status" => {
            let raw = args.get("id").and_then(Value::as_str).unwrap_or("");
            let id = MilestoneId::parse(raw).map_err(|_| format!("unknown milestone {raw}"))?;
            let status = args
                .get("status")
                .and_then(Value::as_str)
                .and_then(MilestoneStatus::parse)
                .ok_or_else(|| "unknown milestone status".to_string())?;
            let updated = career_os_db::repo_roadmap::SqliteMilestoneRepo::new(state.pool.clone())
                .patch(
                    state.now(),
                    id,
                    &MilestonePatch {
                        status: Some(status),
                        ..Default::default()
                    },
                )
                .await
                .map_err(err)?
                .ok_or_else(|| format!("unknown milestone {raw}"))?;
            Ok(json!({
                "updated": true,
                "id": updated.id.to_string(),
                "title": updated.title,
                "status": updated.status.as_str(),
            }))
        }
        "add_skill" => {
            let status = args
                .get("status")
                .and_then(Value::as_str)
                .and_then(SkillStatus::parse)
                .unwrap_or(SkillStatus::ToLearn);
            let skill = career_os_db::repo_learning::SqliteSkillRepo::new(state.pool.clone())
                .create(&SkillInput {
                    name: args
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    category: args
                        .get("category")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    status,
                    level: None,
                    target_date: None,
                    notes: None,
                    source: Default::default(),
                })
                .await
                .map_err(err)?;
            Ok(json!({"created": true, "id": skill.id.to_string(), "name": skill.name}))
        }
        "save_opportunity" => {
            let raw = args.get("id").and_then(Value::as_str).unwrap_or("");
            let id = OpportunityId::parse(raw).map_err(|_| format!("unknown opportunity {raw}"))?;
            let repo =
                career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
            // Saving is not a terminal action for a row the reader already
            // applied to or archived; overwriting that status would lose work.
            let before = repo.get_one(id).await.map_err(err)?;
            match before.status {
                OpportunityStatus::Applied => {
                    return Err(
                        "that opportunity is already applied; it cannot be saved".to_string()
                    );
                }
                OpportunityStatus::Archived => {
                    return Err("that opportunity is archived; it cannot be saved".to_string());
                }
                OpportunityStatus::Saved => {
                    return Ok(json!({
                        "saved": true,
                        "alreadySaved": true,
                        "id": before.id.to_string(),
                        "title": before.title,
                    }));
                }
                _ => {}
            }
            let saved = repo
                .patch(id, Some(OpportunityStatus::Saved), None, None)
                .await
                .map_err(err)?;
            Ok(json!({
                "saved": true,
                "id": saved.id.to_string(),
                "title": saved.title,
                "status": saved.status.as_str(),
            }))
        }
        "dismiss_opportunity" => {
            let raw = args.get("id").and_then(Value::as_str).unwrap_or("");
            let id = OpportunityId::parse(raw).map_err(|_| format!("unknown opportunity {raw}"))?;
            let repo =
                career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone());
            let before = repo.get_one(id).await.map_err(err)?;
            match before.status {
                OpportunityStatus::Applied => {
                    return Err(
                        "that opportunity is applied; dismissing it would lose the application"
                            .to_string(),
                    );
                }
                OpportunityStatus::Archived => {
                    return Err("that opportunity is already archived".to_string());
                }
                OpportunityStatus::Dismissed => {
                    return Ok(json!({
                        "dismissed": true,
                        "alreadyDismissed": true,
                        "id": before.id.to_string(),
                    }));
                }
                _ => {}
            }
            let dismissed = repo
                .patch(id, Some(OpportunityStatus::Dismissed), None, None)
                .await
                .map_err(err)?;
            Ok(json!({
                "dismissed": true,
                "id": dismissed.id.to_string(),
                "title": dismissed.title,
                "status": dismissed.status.as_str(),
            }))
        }
        "add_application" => {
            let raw = args
                .get("opportunityId")
                .and_then(Value::as_str)
                .unwrap_or("");
            let mut company = args
                .get("company")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let mut role = args
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let opportunity_id = if raw.is_empty() {
                None
            } else {
                let id =
                    OpportunityId::parse(raw).map_err(|_| format!("unknown opportunity {raw}"))?;
                let opportunity =
                    career_os_db::repo_opportunity::SqliteOpportunityRepo::new(state.pool.clone())
                        .get_one(id)
                        .await
                        .map_err(err)?;
                if company.trim().is_empty() {
                    company = opportunity.organizer.clone();
                }
                if role.trim().is_empty() {
                    role = opportunity.title.clone();
                }
                Some(id)
            };
            if company.trim().is_empty() {
                company = "Unknown".to_string();
            }
            let status = args
                .get("status")
                .and_then(Value::as_str)
                .and_then(ApplicationStatus::parse)
                .unwrap_or_default();
            let (app, created) =
                career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone())
                    .create(&ApplicationInput {
                        opportunity_id,
                        company,
                        role,
                        status: Some(status),
                        applied_at: None,
                        source: None,
                        resume_variant_id: None,
                        next_step: None,
                        next_step_at: None,
                        notes: args
                            .get("notes")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        links: Vec::new(),
                    })
                    .await
                    .map_err(err)?;
            Ok(json!({
                "created": created,
                "id": app.id.to_string(),
                "company": app.company,
                "role": app.role,
                "status": app.status.as_str(),
            }))
        }
        "set_application_status" => {
            let raw = args.get("id").and_then(Value::as_str).unwrap_or("");
            let id = ApplicationId::parse(raw).map_err(|_| format!("unknown application {raw}"))?;
            let status = args
                .get("status")
                .and_then(Value::as_str)
                .and_then(ApplicationStatus::parse)
                .ok_or_else(|| "unknown application status".to_string())?;
            let updated = career_os_db::repo_track::SqliteApplicationRepo::new(state.pool.clone())
                .patch(
                    id,
                    &ApplicationPatch {
                        status: Some(status),
                        ..Default::default()
                    },
                )
                .await
                .map_err(err)?;
            Ok(json!({
                "updated": true,
                "id": updated.id.to_string(),
                "status": updated.status.as_str(),
            }))
        }
        "retry_failed_jobs" => {
            let jobs = career_os_db::repo_ops::SqliteJobRepo::new(state.pool.clone());
            let failed = jobs
                .list_by_states(&[JobState::Failed], 20)
                .await
                .map_err(err)?;
            let mut requeued = 0usize;
            for job in &failed {
                let note = job
                    .last_error
                    .as_deref()
                    .unwrap_or("retried by the Career Copilot");
                jobs.retry_later(job.id, state.now(), note)
                    .await
                    .map_err(err)?;
                requeued += 1;
            }
            Ok(json!({ "requeued": requeued }))
        }
        other => Err(format!("unknown tool {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotive_parsing_keeps_the_source_link_and_bounds_the_excerpt() {
        let payload = json!({
            "jobs": [{
                "title": "Cybersecurity Intern",
                "company_name": "Acme",
                "url": "https://remotive.com/jobs/1",
                "candidate_required_location": "Worldwide",
                "publication_date": "2026-10-20",
                "tags": ["Security", "Linux"],
                "description": "<p>You will learn <b>incident response</b> and network security. ".to_string()
                    + &"More detail. ".repeat(100)
                    + "</p>"
            }]
        });
        let items = remotive_items(&payload, "cybersecurity incident response");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].1["source"], "Remotive");
        assert_eq!(items[0].1["url"], "https://remotive.com/jobs/1");
        assert!(items[0].1["excerpt"]
            .as_str()
            .unwrap()
            .contains("incident response"));
        assert!(
            items[0].1["excerpt"].as_str().unwrap().chars().count()
                <= WEB_RESEARCH_EXCERPT_CHARS + 1
        );
    }

    #[test]
    fn arbeitnow_parsing_drops_postings_that_do_not_match_the_query() {
        let payload = json!({
            "data": [
                {
                    "title": "SOC Analyst",
                    "company_name": "Acme",
                    "url": "https://example.com/soc",
                    "location": "Berlin",
                    "remote": false,
                    "tags": ["Security"],
                    "description": "Monitor alerts and triage incidents."
                },
                {
                    "title": "Chef",
                    "company_name": "Kitchen",
                    "url": "https://example.com/chef",
                    "location": "Berlin",
                    "remote": false,
                    "tags": ["Food"],
                    "description": "Prepare meals."
                }
            ]
        });
        let items = arbeitnow_items(&payload, "security analyst");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].1["title"], "SOC Analyst");
    }

    #[test]
    fn escaped_html_is_stripped_before_it_reaches_the_excerpt() {
        let text = plain_text("&lt;p&gt;Secure access&lt;/p&gt;&lt;h3&gt;About&lt;/h3&gt;");
        assert_eq!(text, "Secure access About");
        assert!(!text.contains('<'));
    }

    #[test]
    fn non_http_links_are_not_returned_to_the_model() {
        assert!(source_url("javascript:alert(1)").is_none());
        assert!(source_url("file:///etc/passwd").is_none());
        assert!(source_url("https://example.com/job").is_some());
    }

    #[test]
    fn the_excerpt_starts_near_the_query_term() {
        let text = format!(
            "{} incident response matters. {}",
            "intro ".repeat(100),
            "tail".repeat(200)
        );
        let words = query_words("incident response");
        let out = excerpt(&text, &words, 120);
        assert!(out.contains("incident"));
    }

    async fn state() -> AppState {
        AppState::new(
            std::sync::Arc::new(career_os_core::config::Config::default()),
            career_os_db::pool::open_in_memory()
                .await
                .expect("in-memory db"),
        )
    }

    #[tokio::test]
    async fn a_queued_content_post_is_approved_and_visible_in_the_queue() {
        let state = state().await;
        let args = career_os_core::agent::tools::validate(
            "queue_content_post",
            &json!({
                "platform": "linkedin",
                "kind": "post",
                "title": "A measured update",
                "body": "I shipped the queue and kept the last click.",
                "publishNow": true
            }),
        )
        .unwrap();
        let queued = execute(&state, "queue_content_post", &args).await.unwrap();
        assert_eq!(queued["queued"], true);
        assert_eq!(queued["status"], "approved");
        assert!(queued["scheduledFor"].is_string());

        let listed = execute(&state, "list_content_queue", &json!({"limit": 10}))
            .await
            .unwrap();
        let items = listed["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["title"], "A measured update");
        assert_eq!(items[0]["platform"], "linkedin");
    }

    #[tokio::test]
    async fn an_unscheduled_content_post_does_not_pretend_it_will_publish() {
        let state = state().await;
        let args = career_os_core::agent::tools::validate(
            "queue_content_post",
            &json!({
                "platform": "x",
                "kind": "thread",
                "title": "Three notes",
                "body": "One.\n---\nTwo.\n---\nThree."
            }),
        )
        .unwrap();
        let queued = execute(&state, "queue_content_post", &args).await.unwrap();
        assert_eq!(queued["status"], "approved");
        assert!(queued["scheduledFor"].is_null());
        assert_eq!(
            queued["detail"],
            "queued without a schedule; it will not publish automatically"
        );
    }
}

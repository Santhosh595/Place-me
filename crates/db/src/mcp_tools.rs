//! MCP tool dispatch shared by the stdio server (`place-me mcp`) and the HTTP
//! endpoint (`POST /mcp`). One implementation, two transports: a privacy rule
//! fixed here holds on both, which is why this lives in the db crate (both
//! transports already depend on it) rather than in either binary.
//!
//! Privacy is an allowlist, not a denylist. Each tool builds its output field
//! by field; name, college, email, phone, photo, marks, profile links and
//! free-text notes are never copied out. Text that does leave additionally
//! passes `redact_personal` with the profile's own name/college as literals,
//! so personal data typed into a field we do expose (a project detail, a
//! company name) still cannot leak.

use std::path::Path;

use chrono::Utc;
use serde_json::{json, Value};
use sqlx::SqlitePool;

use place_me_core::agent::privacy::redact_personal;
use place_me_core::eligibility::{check, EligibilityFacts, EligibilityRequest};
use place_me_core::enums::SkillStatus;
use place_me_core::gap::{analyze, next_actions, Claim};
use place_me_core::ids::OpportunityId;

pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// The tool schemas advertised by `tools/list`. Read-only by construction:
/// there is no write tool, so a connected model can read this install but
/// cannot change it.
pub fn tools() -> Value {
    json!([
        {
            "name": "search_opportunities",
            "description": "Search tracked opportunities by title, organiser or skill. Empty query returns live items with the nearest deadlines.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Optional search text." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 }
                }
            }
        },
        {
            "name": "get_opportunity",
            "description": "Read one opportunity by its id, including deadline and eligibility text.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            }
        },
        {
            "name": "list_applications",
            "description": "List application pipeline rows (company, role, status, next step), optionally filtered by status (wishlist, applied, oa, interview, offer, rejected, withdrawn). Notes are never included.",
            "inputSchema": {
                "type": "object",
                "properties": { "status": { "type": "string" } }
            }
        },
        {
            "name": "list_roadmap",
            "description": "Read the ordered roadmap milestones, their status, week label and linked evidence.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "evidence_ledger",
            "description": "Read the evidence ledger: proof items, per-skill coverage, and which done skills are still unsupported.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "check_eligibility",
            "description": "Read a posting's eligibility text against supplied facts. Missing facts are returned as unknown, never assumed eligible.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "facts": {
                        "type": "object",
                        "properties": {
                            "graduationYear": { "type": "integer" },
                            "degree": { "type": "string" },
                            "branch": { "type": "string" },
                            "needsSponsorship": { "type": "boolean" },
                            "availableMonths": { "type": "integer" }
                        }
                    }
                },
                "required": ["text"]
            }
        },
        {
            "name": "get_profile_summary",
            "description": "Read the non-personal profile summary: target roles and locations, remote preference, timezone, graduation year and goals. Name and college are never included.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_skills",
            "description": "List tracked skills with category, status (to-learn, learning, done) and level 0-5. Notes are never included.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_resume_data",
            "description": "Read the resume content sections marked for inclusion (education, experience, projects, achievements, hackathons, certificates) plus the about text. Contact details and marks are never included.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_hackathons",
            "description": "List hackathon participation: name, role, project, tech stack, outcome and highlights. Team lists and profile links are never included.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "analyze_skill_gap",
            "description": "Analyse a pasted job description against tracked skills: each required skill is demonstrated, claimed or missing, with coverage and evidence percentages and next actions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "jobDescription": { "type": "string", "description": "The full job description text." }
                },
                "required": ["jobDescription"]
            }
        },
        {
            "name": "get_insights",
            "description": "Computed counts only: skills by status, roadmap progress, applications by status, and evidence totals. All derived from stored rows; zeros on an empty install.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

/// Handle one JSON-RPC line. `None` means the message was a notification and
/// must not be answered. Shared verbatim by stdio and HTTP so both transports
/// enforce identical privacy and error behaviour.
pub async fn handle_line(pool: &SqlitePool, data_dir: &Path, line: &str) -> Option<String> {
    if line.trim().is_empty() {
        return None;
    }
    let request: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return Some(
                json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {error}") }
                })
                .to_string(),
            )
        }
    };
    let id = request.get("id").cloned()?;
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": {
                "name": "place-me",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call_tool(pool, data_dir, &params).await,
        other => Err((-32601, format!("unknown method `{other}`"))),
    };

    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }).to_string(),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        })
        .to_string(),
    })
}

async fn call_tool(
    pool: &SqlitePool,
    data_dir: &Path,
    params: &Value,
) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let result = run_tool(pool, data_dir, name, &args).await;
    Ok(match result {
        Ok(value) => tool_content(&value, false),
        Err(message) => tool_content(&json!({ "error": message }), true),
    })
}

fn tool_content(value: &Value, is_error: bool) -> Value {
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

/// The profile's identifying literals, for `redact_personal`. Built once per
/// tool call from the stored profile; empty strings are skipped there.
struct Scrubber {
    known: Vec<String>,
}

impl Scrubber {
    fn text(&self, value: &str) -> String {
        let refs: Vec<&str> = self.known.iter().map(String::as_str).collect();
        redact_personal(value, &refs)
    }
    fn opt(&self, value: &Option<String>) -> Option<String> {
        value.as_deref().map(|v| self.text(v))
    }
}

async fn scrubber(pool: &SqlitePool) -> Result<Scrubber, String> {
    let profile = crate::repo_learning::SqliteProfileRepo::new(pool.clone())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    Ok(Scrubber {
        known: vec![profile.name, profile.college],
    })
}

pub async fn run_tool(
    pool: &SqlitePool,
    data_dir: &Path,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    match name {
        "search_opportunities" => search_opportunities(pool, args).await,
        "get_opportunity" => get_opportunity(pool, args).await,
        "list_applications" => list_applications(pool, args).await,
        "list_roadmap" => list_roadmap(pool).await,
        "evidence_ledger" => evidence_ledger(pool).await,
        "check_eligibility" => check_eligibility(args),
        "get_profile_summary" => get_profile_summary(pool).await,
        "list_skills" => list_skills(pool).await,
        "get_resume_data" => get_resume_data(pool, data_dir).await,
        "list_hackathons" => list_hackathons(pool).await,
        "analyze_skill_gap" => analyze_skill_gap(pool, args).await,
        "get_insights" => get_insights(pool).await,
        other => Err(format!("unknown tool `{other}`")),
    }
}

fn limit_of(args: &Value) -> u32 {
    args.get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(10)
        .clamp(1, 50) as u32
}

async fn search_opportunities(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let repo = crate::repo_opportunity::SqliteOpportunityRepo::new(pool.clone());
    let limit = limit_of(args);
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let items = if query.is_empty() {
        repo.live(Utc::now(), limit).await
    } else {
        repo.search_page(query, limit).await
    }
    .map_err(|e| e.to_string())?;
    // Public feed rows, field-picked so a feed payload can never smuggle its
    // verbatim `raw` blob (and anything in it) out through this tool.
    let items: Vec<Value> = items
        .iter()
        .map(|item| {
            json!({
                "id": item.id,
                "type": item.r#type,
                "title": scrub.text(&item.title),
                "organizer": scrub.text(&item.organizer),
                "url": item.url,
                "deadlineAt": item.deadline_at,
                "location": scrub.opt(&item.location),
                "remote": item.remote,
                "eligibility": scrub.opt(&item.eligibility),
                "skills": item.skills,
                "status": item.status,
                "verified": item.verified
            })
        })
        .collect();
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn get_opportunity(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let raw = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or("get_opportunity needs an id")?;
    let id = OpportunityId::parse(raw).map_err(|_| format!("`{raw}` is not an opportunity id"))?;
    let repo = crate::repo_opportunity::SqliteOpportunityRepo::new(pool.clone());
    let item = repo.get_one(id).await.map_err(|e| e.to_string())?;
    Ok(json!({
        "id": item.id,
        "type": item.r#type,
        "title": scrub.text(&item.title),
        "organizer": scrub.text(&item.organizer),
        "url": item.url,
        "deadlineAt": item.deadline_at,
        "startsAt": item.starts_at,
        "endsAt": item.ends_at,
        "location": scrub.opt(&item.location),
        "remote": item.remote,
        "prize": scrub.opt(&item.prize),
        "eligibility": scrub.opt(&item.eligibility),
        "skills": item.skills,
        "status": item.status,
        "verified": item.verified
    }))
}

async fn list_applications(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let repo = crate::repo_track::SqliteApplicationRepo::new(pool.clone());
    let items = repo.list().await.map_err(|e| e.to_string())?;
    let filter = args.get("status").and_then(Value::as_str);
    let items: Vec<Value> = items
        .iter()
        .filter(|item| filter.is_none_or(|s| item.status.as_str() == s))
        .map(|item| {
            json!({
                "company": scrub.text(&item.company),
                "role": scrub.text(&item.role),
                "status": item.status,
                "appliedAt": item.applied_at,
                "nextStep": scrub.opt(&item.next_step),
                "nextStepAt": item.next_step_at
            })
        })
        .collect();
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn list_roadmap(pool: &SqlitePool) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let repo = crate::repo_roadmap::SqliteMilestoneRepo::new(pool.clone());
    let items = repo.list().await.map_err(|e| e.to_string())?;
    Ok(json!({
        "count": items.len(),
        "items": items.iter().map(|item| json!({
            "id": item.id,
            "title": scrub.text(&item.title),
            "description": scrub.text(&item.description),
            "status": item.status,
            "week": place_me_core::roadmap::week_label(item),
            "definitionOfDone": scrub.text(&item.definition_of_done),
            "evidenceUrl": scrub.opt(&item.evidence_url),
            "completedAt": item.completed_at
        })).collect::<Vec<_>>()
    }))
}

async fn evidence_ledger(pool: &SqlitePool) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let growth = crate::repo_growth::SqliteGrowthRepo::new(pool.clone())
        .list(None, None)
        .await
        .map_err(|e| e.to_string())?;
    let resources = crate::repo_learning::SqliteResourceRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let skills = crate::repo_learning::SqliteSkillRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let ledger = place_me_core::evidence::build(&growth, &resources, &skills);
    // The ledger is a projection over the reader's own rows, so free text in
    // it gets the same scrub as every other tool before it leaves.
    let mut value = serde_json::to_value(&ledger).unwrap_or(Value::Null);
    scrub_value(&scrub, &mut value);
    Ok(value)
}

/// Recursively scrub every string in a JSON value. Used for the ledger, whose
/// shape is owned by `core::evidence` and should not be re-picked field by
/// field here — scrubbing is the privacy step, picking is the shape step.
fn scrub_value(scrub: &Scrubber, value: &mut Value) {
    match value {
        Value::String(s) => *s = scrub.text(s),
        Value::Array(items) => items.iter_mut().for_each(|v| scrub_value(scrub, v)),
        Value::Object(map) => map.values_mut().for_each(|v| scrub_value(scrub, v)),
        _ => {}
    }
}

fn check_eligibility(args: &Value) -> Result<Value, String> {
    let text = args
        .get("text")
        .and_then(Value::as_str)
        .ok_or("check_eligibility needs text")?;
    let facts: EligibilityFacts = args
        .get("facts")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("facts are not valid: {e}"))?
        .unwrap_or_default();
    Ok(serde_json::to_value(check(&EligibilityRequest {
        text: text.to_string(),
        facts,
    }))
    .unwrap_or(Value::Null))
}

async fn get_profile_summary(pool: &SqlitePool) -> Result<Value, String> {
    let profile = crate::repo_learning::SqliteProfileRepo::new(pool.clone())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    // Allowlist: target roles/locations, remote flag, timezone, graduation
    // year, goals. Name and college are deliberately absent — an external
    // model does not need them to plan a roadmap or draft a resume.
    let scrub = Scrubber {
        known: vec![profile.name.clone(), profile.college.clone()],
    };
    Ok(json!({
        "targetRoles": profile.target_roles.iter().map(|r| scrub.text(r)).collect::<Vec<_>>(),
        "targetLocations": profile.target_locations.iter().map(|r| scrub.text(r)).collect::<Vec<_>>(),
        "remoteOk": profile.remote_ok,
        "timezone": profile.timezone,
        "graduationYear": profile.graduation_year,
        "goalsText": scrub.opt(&profile.goals_text)
    }))
}

async fn list_skills(pool: &SqlitePool) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let skills = crate::repo_learning::SqliteSkillRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let items: Vec<Value> = skills
        .iter()
        .map(|s| {
            json!({
                "name": scrub.text(&s.name),
                "category": s.category,
                "status": s.status,
                "level": s.level
            })
        })
        .collect();
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn get_resume_data(pool: &SqlitePool, data_dir: &Path) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let doc = crate::repo_profile::SqliteProfileRepo::new(pool.clone(), data_dir)
        .get()
        .await
        .map_err(|e| e.to_string())?;
    // Only sections the reader marked for inclusion reach a resume, so only
    // those reach this tool either. Contact (name/email/phone/links/photo)
    // and per-entry marks are never copied out.
    let mut sections = serde_json::Map::new();
    for name in [
        "education",
        "experience",
        "projects",
        "achievements",
        "hackathons",
        "certificates",
    ] {
        let entries: Vec<Value> = doc
            .included(name)
            .iter()
            .map(|e| {
                json!({
                    "title": scrub.text(&e.title),
                    "subtitle": scrub.text(&e.subtitle),
                    "detail": scrub.text(&e.detail),
                    "start": e.start,
                    "end": e.end,
                    "ongoing": e.ongoing
                })
            })
            .collect();
        sections.insert(name.to_string(), Value::Array(entries));
    }
    Ok(json!({
        "about": scrub.text(&doc.about),
        "sections": Value::Object(sections)
    }))
}

async fn list_hackathons(pool: &SqlitePool) -> Result<Value, String> {
    let scrub = scrubber(pool).await?;
    let items = crate::repo_hackathons::SqliteHackathonRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let items: Vec<Value> = items
        .iter()
        .map(|h| {
            json!({
                "name": scrub.text(&h.name),
                "status": h.status,
                "role": scrub.opt(&h.role),
                "projectName": scrub.opt(&h.project_name),
                "techStack": scrub.opt(&h.tech_stack),
                "outcome": scrub.opt(&h.outcome),
                "highlights": scrub.opt(&h.highlights),
                "startDate": h.start_date,
                "endDate": h.end_date
            })
        })
        .collect();
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn analyze_skill_gap(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let job_text = args
        .get("jobDescription")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or("analyze_skill_gap needs a non-empty jobDescription")?;
    let scrub = scrubber(pool).await;

    // Claims built exactly as the Gap page builds them (routes_gap.rs):
    // a skill is demonstrated only when a saved resource is tagged with it.
    let taxonomy = crate::repo_skills::SqliteCustomSkillRepo::new(pool.clone())
        .merged_taxonomy()
        .await;
    let skills = crate::repo_learning::SqliteSkillRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let resources = crate::repo_learning::SqliteResourceRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let mut evidence: std::collections::BTreeMap<String, String> = Default::default();
    for r in &resources {
        for tag in &r.skill_tags {
            evidence
                .entry(tag.to_lowercase())
                .or_insert_with(|| r.url.clone());
        }
    }
    let claims: Vec<Claim> = skills
        .iter()
        .map(|s| {
            let name = s.name.to_lowercase();
            Claim {
                skill: name.clone(),
                done: s.status == SkillStatus::Done,
                evidence: evidence.get(&name).cloned(),
            }
        })
        .collect();

    let analysis = analyze(&taxonomy, job_text, &claims);
    let actions = next_actions(&analysis, &claims);
    let mut value = json!({
        "analysis": serde_json::to_value(&analysis).unwrap_or(Value::Null),
        "nextActions": actions
    });
    // Evidence URLs echoed back are the reader's own saved links; scrub them
    // like any other text so a profile link saved as evidence cannot leak.
    if let Ok(scrub) = &scrub {
        scrub_value(scrub, &mut value);
    }
    Ok(value)
}

async fn get_insights(pool: &SqlitePool) -> Result<Value, String> {
    // Counts only, all computed from stored rows in this call. An empty
    // install therefore reports honest zeros, never a seeded-looking number.
    let skills = crate::repo_learning::SqliteSkillRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let milestones = crate::repo_roadmap::SqliteMilestoneRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let applications = crate::repo_track::SqliteApplicationRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let growth = crate::repo_growth::SqliteGrowthRepo::new(pool.clone())
        .list(None, None)
        .await
        .map_err(|e| e.to_string())?;
    let resources = crate::repo_learning::SqliteResourceRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;

    let mut skills_by_status = serde_json::Map::new();
    for s in &skills {
        let key = s.status.as_str().to_string();
        let entry = skills_by_status.entry(key).or_insert_with(|| json!(0));
        *entry = json!(entry.as_i64().unwrap_or(0) + 1);
    }
    let mut applications_by_status = serde_json::Map::new();
    for a in &applications {
        let key = a.status.as_str().to_string();
        let entry = applications_by_status
            .entry(key)
            .or_insert_with(|| json!(0));
        *entry = json!(entry.as_i64().unwrap_or(0) + 1);
    }

    let ledger = place_me_core::evidence::build(&growth, &resources, &skills);
    let demonstrated_skills = ledger
        .skills
        .iter()
        .filter(|c| c.state == "demonstrated")
        .count();

    Ok(json!({
        "skillsByStatus": Value::Object(skills_by_status),
        "roadmapDone": milestones.iter().filter(|m| m.status.as_str() == "done").count(),
        "roadmapTotal": milestones.len(),
        "applicationsByStatus": Value::Object(applications_by_status),
        "evidenceItems": ledger.items.len(),
        "evidenceDemonstratedSkills": demonstrated_skills
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use place_me_core::hackathons::HackathonInput;
    use place_me_core::models::{ProfilePatch, ResourceInput, SkillInput};
    use place_me_core::profile_doc::{Entry, ProfileDoc};

    async fn pool() -> SqlitePool {
        let pool = crate::pool::open_in_memory().await.expect("in-memory db");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations apply");
        pool
    }

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("place-me-mcp-tools-test-{}", std::process::id()))
    }

    #[test]
    fn tools_list_has_twelve_read_only_tools() {
        let list = tools();
        let arr = list.as_array().expect("tools array");
        assert_eq!(arr.len(), 12);
        let names: Vec<&str> = arr.iter().filter_map(|t| t["name"].as_str()).collect();
        for expected in [
            "search_opportunities",
            "get_opportunity",
            "list_applications",
            "list_roadmap",
            "evidence_ledger",
            "check_eligibility",
            "get_profile_summary",
            "list_skills",
            "get_resume_data",
            "list_hackathons",
            "analyze_skill_gap",
            "get_insights",
        ] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
        assert!(!names.contains(&"get_profile"), "leaky tool must be gone");
        for name in &names {
            for forbidden in ["create", "update", "delete", "apply", "send", "patch"] {
                assert!(
                    !name.contains(forbidden),
                    "tool {name} looks like a write tool"
                );
            }
        }
    }

    #[tokio::test]
    async fn no_tool_output_leaks_personal_data() {
        let pool = pool().await;
        let dir = temp_dir();
        // Seed the identifiers the privacy promise exists to protect.
        crate::repo_learning::SqliteProfileRepo::new(pool.clone())
            .patch(&ProfilePatch {
                name: Some("Test User".into()),
                college: Some("Example Institute".into()),
                target_roles: Some(vec!["Backend Engineer".into()]),
                graduation_year: Some(Some(2027)),
                ..Default::default()
            })
            .await
            .expect("seed profile");

        let skills = crate::repo_learning::SqliteSkillRepo::new(pool.clone());
        skills
            .create(&SkillInput {
                name: "Rust".into(),
                category: String::new(),
                status: SkillStatus::Done,
                level: Some(4),
                target_date: None,
                notes: Some("ask Test User at test.user@example.com".into()),
                source: Default::default(),
            })
            .await
            .expect("seed skill");

        let mut doc = ProfileDoc::default();
        doc.contact.email = "test.user@example.com".into();
        doc.contact.phone = "+91 90000 00000".into();
        doc.contact.phone_include = true;
        doc.add_entry(
            "projects",
            Entry {
                id: String::new(),
                title: "Parser".into(),
                subtitle: String::new(),
                detail: "Built by Test User, test.user@example.com".into(),
                start: "2025".into(),
                end: String::new(),
                ongoing: true,
                marks: "9.1 CGPA".into(),
                marks_kind: Default::default(),
                upload_id: None,
                include: true,
            },
        )
        .expect("seed entry");
        crate::repo_profile::SqliteProfileRepo::new(pool.clone(), &dir)
            .save(&doc)
            .await
            .expect("seed profile doc");

        crate::repo_hackathons::SqliteHackathonRepo::new(pool.clone())
            .create(
                Utc::now(),
                &HackathonInput {
                    name: "HackFoo".into(),
                    highlights: Some("Won with help from test.user@example.com".into()),
                    ..Default::default()
                },
            )
            .await
            .expect("seed hackathon");

        for tool in [
            "get_profile_summary",
            "list_skills",
            "get_resume_data",
            "list_hackathons",
            "get_insights",
        ] {
            let out = run_tool(&pool, &dir, tool, &json!({}))
                .await
                .unwrap_or_else(|e| panic!("{tool} failed: {e}"));
            let text = serde_json::to_string(&out).expect("serialise");
            for secret in [
                "Test User",
                "Example Institute",
                "test.user@example.com",
                "90000",
            ] {
                assert!(!text.contains(secret), "{tool} leaked {secret:?}: {text}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn analyze_skill_gap_classifies_seeded_skills() {
        let pool = pool().await;
        let dir = temp_dir();
        crate::repo_learning::SqliteSkillRepo::new(pool.clone())
            .create(&SkillInput {
                name: "Rust".into(),
                category: String::new(),
                status: SkillStatus::Done,
                level: Some(3),
                target_date: None,
                notes: None,
                source: Default::default(),
            })
            .await
            .expect("seed done skill");
        crate::repo_learning::SqliteSkillRepo::new(pool.clone())
            .create(&SkillInput {
                name: "SQL".into(),
                category: String::new(),
                status: SkillStatus::Learning,
                level: Some(2),
                target_date: None,
                notes: None,
                source: Default::default(),
            })
            .await
            .expect("seed learning skill");
        crate::repo_learning::SqliteResourceRepo::new(pool.clone())
            .create(&ResourceInput {
                url: "https://example.com/rust-course".into(),
                title: Some("Rust course".into()),
                description: None,
                r#type: None,
                skill_tags: vec!["rust".into()],
                status: None,
            })
            .await
            .expect("seed resource");

        let err = run_tool(&pool, &dir, "analyze_skill_gap", &json!({}))
            .await
            .expect_err("empty JD must be refused");
        assert!(err.contains("jobDescription"), "{err}");

        let out = run_tool(
            &pool,
            &dir,
            "analyze_skill_gap",
            &json!({ "jobDescription": "We need Rust and SQL and Kubernetes deeply." }),
        )
        .await
        .expect("gap analysis");
        let required = out["analysis"]["required"]
            .as_array()
            .expect("required list");
        let state_of = |skill: &str| {
            required
                .iter()
                .find(|g| g["skill"].as_str() == Some(skill))
                .and_then(|g| g["state"].as_str())
                .map(str::to_string)
        };
        assert_eq!(state_of("Rust").as_deref(), Some("demonstrated"));
        assert_ne!(state_of("SQL").as_deref(), Some("demonstrated"));
        assert_eq!(
            out["analysis"]["coverageFormula"].as_str(),
            Some("(demonstrated + claimed) ÷ required skills × 100")
        );
    }

    #[tokio::test]
    async fn empty_install_answers_honestly() {
        let pool = pool().await;
        let dir = temp_dir();
        for tool in [
            "list_skills",
            "get_profile_summary",
            "list_hackathons",
            "list_applications",
            "list_roadmap",
            "get_insights",
            "search_opportunities",
        ] {
            let out = run_tool(&pool, &dir, tool, &json!({}))
                .await
                .unwrap_or_else(|e| panic!("{tool} on empty install failed: {e}"));
            let text = serde_json::to_string(&out).expect("serialise");
            assert!(!text.contains("Sunny"), "{tool} invented data: {text}");
        }
        let insights = run_tool(&pool, &dir, "get_insights", &json!({}))
            .await
            .expect("insights");
        assert_eq!(insights["roadmapTotal"], 0);
        assert_eq!(insights["evidenceItems"], 0);
    }

    #[tokio::test]
    async fn handle_line_initialize_and_notification_rules() {
        let pool = pool().await;
        let dir = temp_dir();
        let response = handle_line(
            &pool,
            &dir,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["serverInfo"]["name"], "place-me");
        assert_eq!(value["result"]["protocolVersion"], PROTOCOL_VERSION);

        let notification = handle_line(
            &pool,
            &dir,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .await;
        assert!(notification.is_none());
    }
}

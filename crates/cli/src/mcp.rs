//! A read-only MCP server over stdio.
//!
//! The protocol is JSON-RPC 2.0, one message per line. It is deliberately small:
//! seven tools that read the same rows the app reads, no write tool, and no
//! network access. A local model can therefore answer questions about this
//! install without being handed the ability to change it.
//!
//! Launch it from an MCP client as `place-me mcp`. The client owns the process
//! and the database is the one `place-me start` uses. Responses go to stdout;
//! diagnostics never do, because a stray log line would corrupt the stream.

use chrono::Utc;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use place_me_core::eligibility::{check, EligibilityFacts};
use place_me_core::error::Error;
use place_me_core::ids::OpportunityId;

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Serve MCP until stdin closes.
pub async fn serve(pool: &SqlitePool) -> Result<(), Error> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| Error::Internal(format!("could not read MCP input: {e}")))?
    {
        let Some(response) = handle_line(pool, &line).await else {
            continue;
        };
        // A client that closes the pipe has finished. That is a normal end, not
        // an error worth printing to the stderr the client is also reading.
        for bytes in [response.as_bytes(), b"\n".as_slice()] {
            if let Err(error) = out.write_all(bytes).await {
                if error.kind() == std::io::ErrorKind::BrokenPipe {
                    return Ok(());
                }
                return Err(Error::Internal(format!(
                    "could not write MCP output: {error}"
                )));
            }
        }
        if let Err(error) = out.flush().await {
            if error.kind() == std::io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(Error::Internal(format!(
                "could not flush MCP output: {error}"
            )));
        }
    }
    Ok(())
}

/// Handle one JSON-RPC line. `None` means the message was a notification and
/// must not be answered.
pub async fn handle_line(pool: &SqlitePool, line: &str) -> Option<String> {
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
        "tools/call" => call_tool(pool, &params).await,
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

fn tools() -> Value {
    json!([
        {
            "name": "search_opportunities",
            "description": "Search this install's tracked opportunities by title, organiser or skill. Empty query returns live items with the nearest deadlines.",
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
            "description": "Read one opportunity by its id, including deadline, eligibility text and stored facts.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            }
        },
        {
            "name": "list_applications",
            "description": "List application pipeline rows, optionally filtered by status (wishlist, applied, oa, interview, offer, rejected, withdrawn).",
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
            "name": "get_profile",
            "description": "Read the local profile: college, target roles and locations, remote preference, timezone and graduation year.",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}

async fn call_tool(pool: &SqlitePool, params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let result = run_tool(pool, name, &args).await;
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

async fn run_tool(pool: &SqlitePool, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "search_opportunities" => search_opportunities(pool, args).await,
        "get_opportunity" => get_opportunity(pool, args).await,
        "list_applications" => list_applications(pool, args).await,
        "list_roadmap" => list_roadmap(pool).await,
        "evidence_ledger" => evidence_ledger(pool).await,
        "check_eligibility" => check_eligibility(args),
        "get_profile" => get_profile(pool).await,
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
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(pool.clone());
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
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn get_opportunity(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let raw = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or("get_opportunity needs an id")?;
    let id = OpportunityId::parse(raw).map_err(|_| format!("`{raw}` is not an opportunity id"))?;
    let repo = place_me_db::repo_opportunity::SqliteOpportunityRepo::new(pool.clone());
    let item = repo.get_one(id).await.map_err(|e| e.to_string())?;
    Ok(serde_json::to_value(item).unwrap_or(Value::Null))
}

async fn list_applications(pool: &SqlitePool, args: &Value) -> Result<Value, String> {
    let repo = place_me_db::repo_track::SqliteApplicationRepo::new(pool.clone());
    let items = repo.list().await.map_err(|e| e.to_string())?;
    let filter = args.get("status").and_then(Value::as_str);
    let items: Vec<_> = match filter {
        Some(status) => items
            .into_iter()
            .filter(|item| item.status.as_str() == status)
            .collect(),
        None => items,
    };
    Ok(json!({ "count": items.len(), "items": items }))
}

async fn list_roadmap(pool: &SqlitePool) -> Result<Value, String> {
    let repo = place_me_db::repo_roadmap::SqliteMilestoneRepo::new(pool.clone());
    let items = repo.list().await.map_err(|e| e.to_string())?;
    Ok(json!({
        "count": items.len(),
        "items": items.iter().map(|item| json!({
            "id": item.id,
            "title": item.title,
            "description": item.description,
            "status": item.status,
            "week": place_me_core::roadmap::week_label(item),
            "definitionOfDone": item.definition_of_done,
            "evidenceUrl": item.evidence_url,
            "completedAt": item.completed_at
        })).collect::<Vec<_>>()
    }))
}

async fn evidence_ledger(pool: &SqlitePool) -> Result<Value, String> {
    let growth = place_me_db::repo_growth::SqliteGrowthRepo::new(pool.clone())
        .list(None, None)
        .await
        .map_err(|e| e.to_string())?;
    let resources = place_me_db::repo_learning::SqliteResourceRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    let skills = place_me_db::repo_learning::SqliteSkillRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    Ok(
        serde_json::to_value(place_me_core::evidence::build(&growth, &resources, &skills))
            .unwrap_or(Value::Null),
    )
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
    Ok(
        serde_json::to_value(check(&place_me_core::eligibility::EligibilityRequest {
            text: text.to_string(),
            facts,
        }))
        .unwrap_or(Value::Null),
    )
}

async fn get_profile(pool: &SqlitePool) -> Result<Value, String> {
    let profile = place_me_db::repo_learning::SqliteProfileRepo::new(pool.clone())
        .get()
        .await
        .map_err(|e| e.to_string())?;
    Ok(serde_json::to_value(profile).unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        let pool = place_me_db::pool::open_in_memory()
            .await
            .expect("in-memory db");
        sqlx::migrate!("../db/migrations")
            .run(&pool)
            .await
            .expect("migrations apply");
        pool
    }

    #[tokio::test]
    async fn initialize_advertises_tools_and_never_answers_notifications() {
        let pool = pool().await;
        let response = handle_line(
            &pool,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["serverInfo"]["name"], "place-me");
        assert_eq!(value["result"]["protocolVersion"], PROTOCOL_VERSION);

        let notification = handle_line(
            &pool,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .await;
        assert!(notification.is_none());
    }

    #[tokio::test]
    async fn tools_list_is_read_only_and_names_the_seven_tools() {
        let pool = pool().await;
        let response = handle_line(&pool, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .await
            .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        let tools = value["result"]["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 7);
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"search_opportunities"));
        assert!(names.contains(&"evidence_ledger"));
        assert!(!names
            .iter()
            .any(|name| name.contains("create") || name.contains("apply")));
    }

    #[tokio::test]
    async fn an_empty_install_answers_a_tool_call_without_writing() {
        let pool = pool().await;
        let response = handle_line(
            &pool,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_opportunities","arguments":{}}}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["isError"], false);
        let text = value["result"]["content"][0]["text"]
            .as_str()
            .expect("text");
        let body: Value = serde_json::from_str(text).unwrap();
        assert_eq!(body["count"], 0);
    }

    #[tokio::test]
    async fn an_unknown_method_is_a_json_rpc_error() {
        let pool = pool().await;
        let response = handle_line(
            &pool,
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["error"]["code"], -32601);
    }
}

//! A read-only MCP server over stdio.
//!
//! The protocol is JSON-RPC 2.0, one message per line. Tool dispatch lives in
//! `place_me_db::mcp_tools` so the HTTP endpoint (`POST /mcp`) enforces exactly
//! the same privacy allowlist; this module is only the stdio framing.
//!
//! Launch it from an MCP client as `place-me mcp`. The client owns the process
//! and the database is the one `place-me start` uses. Responses go to stdout;
//! diagnostics never do, because a stray log line would corrupt the stream.

use std::path::Path;

use place_me_core::error::Error;
use sqlx::SqlitePool;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Serve MCP until stdin closes.
pub async fn serve(pool: &SqlitePool, data_dir: &Path) -> Result<(), Error> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| Error::Internal(format!("could not read MCP input: {e}")))?
    {
        let Some(response) = place_me_db::mcp_tools::handle_line(pool, data_dir, &line).await
        else {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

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

    fn data_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("place-me-mcp-stdio-test-{}", std::process::id()))
    }

    #[tokio::test]
    async fn initialize_advertises_tools_and_never_answers_notifications() {
        let pool = pool().await;
        let response = place_me_db::mcp_tools::handle_line(
            &pool,
            &data_dir(),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["result"]["serverInfo"]["name"], "place-me");

        let notification = place_me_db::mcp_tools::handle_line(
            &pool,
            &data_dir(),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        )
        .await;
        assert!(notification.is_none());
    }

    #[tokio::test]
    async fn tools_list_is_read_only_with_twelve_tools() {
        let pool = pool().await;
        let response = place_me_db::mcp_tools::handle_line(
            &pool,
            &data_dir(),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        let tools = value["result"]["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 12);
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"list_skills"));
        assert!(names.contains(&"get_resume_data"));
        assert!(!names.contains(&"get_profile"), "leaky tool must be gone");
        assert!(!names
            .iter()
            .any(|name| name.contains("create") || name.contains("apply")));
    }

    #[tokio::test]
    async fn an_empty_install_answers_a_tool_call_without_writing() {
        let pool = pool().await;
        let response = place_me_db::mcp_tools::handle_line(
            &pool,
            &data_dir(),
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
        let response = place_me_db::mcp_tools::handle_line(
            &pool,
            &data_dir(),
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#,
        )
        .await
        .expect("response");
        let value: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(value["error"]["code"], -32601);
        let _ = json!({});
    }
}

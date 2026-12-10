//! Settings → MCP status: is the MCP endpoint on, where is it, and
//! what does a connector need to reach it?
//!
//! The endpoint itself (`POST /mcp`, see `routes_mcp`) and its
//! `PLACE_ME_MCP_TOKEN` gate already exist; what was missing is any
//! surface telling the user the server is there at all. This module
//! answers only derived facts: enabled or not, the public URL when
//! one is configured, the tool count, and ready-to-paste client
//! configs. The token value is never returned — it stays in `.env`
//! like every other secret in this app, and the config snippets say
//! `<your PLACE_ME_MCP_TOKEN>` where a bearer header belongs.

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::error::ApiResult;
use crate::state::AppState;

/// `GET /settings/mcp` — derived MCP connection facts for the panel.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    /// Whether `PLACE_ME_MCP_TOKEN` is configured. False = `/mcp`
    /// answers 503 (disabled), which the panel must say plainly.
    pub enabled: bool,
    /// Public origin browsers/connectors reach this install through
    /// (`PLACE_ME_PUBLIC_ORIGIN` or the phone-setup wizard's publish),
    /// or loopback when none is configured. Cloud connectors
    /// (Claude.ai, ChatGPT) can only reach the public form.
    pub public_origin: Option<String>,
    /// The full MCP endpoint URL at that origin.
    pub endpoint_url: String,
    /// Loopback endpoint, for local clients (Claude Code, Cursor).
    pub local_endpoint_url: String,
    /// Number of read-only tools advertised (`tools/list`).
    pub tool_count: usize,
    /// Tool names, for the panel's "what can it do" list.
    pub tools: Vec<String>,
    /// Ready-to-paste config for a local stdio client.
    pub stdio_config: serde_json::Value,
    /// Ready-to-paste config for a remote HTTP client, token redacted.
    pub http_config: serde_json::Value,
    /// One-line bearer header example, token redacted.
    pub auth_header_example: String,
}

pub async fn mcp_status(State(state): State<AppState>) -> ApiResult<Json<McpStatus>> {
    let enabled = !state
        .config
        .secrets
        .mcp_token
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty();

    let public_origin = state.effective_public_origin();
    let endpoint_url = match &public_origin {
        Some(origin) => format!("{}/mcp", origin.trim_end_matches('/')),
        None => loopback_mcp_url(&state),
    };

    let tools_value = place_me_db::mcp_tools::tools();
    let tools: Vec<String> = tools_value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|tool| tool.get("name").and_then(serde_json::Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "place-me".to_string());

    Ok(Json(McpStatus {
        enabled,
        public_origin: public_origin.clone(),
        endpoint_url: endpoint_url.clone(),
        local_endpoint_url: loopback_mcp_url(&state),
        tool_count: tools.len(),
        tools,
        stdio_config: serde_json::json!({
            "mcpServers": {
                "place-me": { "command": exe, "args": ["mcp"] }
            }
        }),
        http_config: serde_json::json!({
            "mcpServers": {
                "place-me": {
                    "url": endpoint_url,
                    "headers": { "Authorization": "Bearer <your PLACE_ME_MCP_TOKEN>" }
                }
            }
        }),
        auth_header_example: "Authorization: Bearer <your PLACE_ME_MCP_TOKEN>".to_string(),
    }))
}

fn loopback_mcp_url(state: &AppState) -> String {
    format!("http://127.0.0.1:{}/mcp", state.config.bind.port())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use place_me_core::config::{Config, Secrets};

    #[tokio::test]
    async fn status_reports_disabled_without_a_token_and_never_leaks_one() {
        let config = Config::default();
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        sqlx::migrate!("../db/migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let state = AppState::new(Arc::new(config), pool);
        let Json(status) = mcp_status(State(state)).await.expect("status");
        assert!(!status.enabled);
        assert_eq!(status.public_origin, None);
        assert!(status.endpoint_url.ends_with("/mcp"));
        assert!(status.tool_count > 0, "tools are advertised regardless");
        let rendered = serde_json::to_string(&status).expect("render");
        assert!(
            !rendered.contains("Bearer sk-"),
            "no token material: {rendered}"
        );
    }

    #[tokio::test]
    async fn status_uses_the_public_origin_for_cloud_connectors() {
        let config = Config {
            public_origin: Some("https://pc.example.ts.net".into()),
            secrets: Secrets {
                mcp_token: Some("super-secret-token-value".into()),
                ..Default::default()
            },
            ..Config::default()
        };
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        sqlx::migrate!("../db/migrations")
            .run(&pool)
            .await
            .expect("migrations");
        let state = AppState::new(Arc::new(config), pool);
        let Json(status) = mcp_status(State(state)).await.expect("status");
        assert!(status.enabled);
        assert_eq!(status.endpoint_url, "https://pc.example.ts.net/mcp");
        assert_eq!(status.local_endpoint_url, "http://127.0.0.1:4000/mcp");
        let rendered = serde_json::to_string(&status).expect("render");
        assert!(
            !rendered.contains("super-secret-token-value"),
            "the token value must never be returned: {rendered}"
        );
        assert!(rendered.contains("<your PLACE_ME_MCP_TOKEN>"));
    }
}

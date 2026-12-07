//! The OpenAI-compatible client shared by both agents.
//!
//! Every provider in the picker speaks the same two routes -- `GET /models` and
//! `POST /chat/completions` -- so there is one client here rather than one per
//! family. The client knows nothing about doctors or copilots; it takes a
//! resolved provider configuration and text, and returns text or an error.
//!
//! Three properties are enforced here rather than by asking callers to be
//! careful, because these are the places a new call site would get them wrong:
//!
//! 1. **A key is either sent or absent, never empty.** A local server with no
//!    key must not receive `Authorization: Bearer `.
//! 2. **The key is redacted out of every error this crate can return.** The
//!    provider's own error body is shown to the reader, so it is scrubbed on the
//!    way out with the same helper the run storage uses.
//! 3. **Every call is bounded.** `timeout_secs` from the settings row wins; the
//!    general HTTP client's 30s default is too short for a hosted model and too
//!    long for a dead local one to be indistinguishable from a hang.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use place_me_core::agent::types::{redact, ProviderConfig};

/// How long a model list request may take. Listing is a cheap GET, but a hosted
/// provider can still be slow to answer it, so it gets its own ceiling rather
/// than the chat timeout.
const MODELS_TIMEOUT_SECS: u64 = 20;

/// Every failure a call can produce, in the terms the reader sees.
///
/// Deliberately not a wrapper around `reqwest::Error`: the HTTP status and the
/// provider's message are the parts worth showing, and a transport error's
/// `Display` is an OS-level sentence that reads as a bug in this app rather than
/// a fact about the provider.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentError {
    /// No provider is selected, or the selected one was deleted.
    #[error("no AI provider is configured")]
    NotConfigured,

    /// A hosted provider is selected and the reader has not allowed outbound
    /// calls yet.
    #[error("this provider is not on this machine; allow sending data to it first")]
    ConsentRequired,

    /// The request never reached the provider, or never came back.
    #[error("could not reach {host}: {reason}")]
    Transport { host: String, reason: String },

    /// The provider answered with a non-2xx status.
    #[error("{host} returned HTTP {status}: {message}")]
    Http {
        host: String,
        status: u16,
        message: String,
    },

    /// A 2xx response whose body was not the shape the API promises.
    #[error("{host} returned a response that could not be read")]
    BadResponse { host: String },
}

impl AgentError {
    /// A stable code for the API envelope, so a client can branch on the reason
    /// rather than matching on a sentence.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "agent_not_configured",
            Self::ConsentRequired => "agent_consent_required",
            Self::Transport { .. } => "agent_provider_unreachable",
            Self::Http {
                status: 401 | 403, ..
            } => "agent_provider_rejected_key",
            Self::Http { status: 429, .. } => "agent_provider_rate_limited",
            Self::Http { .. } => "agent_provider_error",
            Self::BadResponse { .. } => "agent_provider_bad_response",
        }
    }
}

/// One model the provider offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    /// The provider's display name, when it gives one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A reply from `/chat/completions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatReply {
    pub content: String,
    pub model: String,
    /// OpenAI's `finish_reason` (`stop`, `length`, ...), when supplied.
    pub finish_reason: Option<String>,
}

/// One function call the model asked for.
///
/// `arguments` stays a `Value`: a provider may send an object or a JSON string,
/// and neither is trusted until the tool registry validates it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// One assistant turn that may contain tool calls instead of (or as well as)
/// text.
#[derive(Debug, Clone)]
pub struct ToolReply {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub model: String,
    /// OpenAI's `finish_reason` (`stop`, `length`, ...), when supplied.
    pub finish_reason: Option<String>,
}

/// The result of a connection test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestOutcome {
    pub ok: bool,
    pub latency_ms: u64,
    /// The model that answered the test prompt, when one did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The redacted reason it failed, when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Walk a transport error's source chain instead of returning only the top
/// sentence. Reqwest's top level is often the unhelpful "error sending request";
/// the cause (connection reset, TLS failure, malformed URL) is one level down.
fn transport_reason(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        let detail = cause.to_string();
        if !detail.is_empty() && !text.contains(&detail) {
            text.push_str(": ");
            text.push_str(&detail);
        }
        source = cause.source();
    }
    text
}

/// The one client. Holds a `reqwest::Client` so connections are pooled across
/// calls; the provider and timeout come in per call because they are editable
/// rows, not process configuration.
pub struct Client {
    http: reqwest::Client,
}

impl Client {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }

    /// Builds a client with sensible connection bounds. Used by the app and by
    /// tests that do not need the shared API client.
    pub fn standalone() -> Self {
        Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                // Total bound too: without it a provider that accepts the
                // connection then stalls holds the call (and the run row)
                // open indefinitely. Per-call timeouts still tighten this.
                .timeout(Duration::from_secs(120))
                .build()
                .unwrap_or_default(),
        }
    }

    fn endpoint(cfg: &ProviderConfig, path: &str) -> String {
        format!("{}/{}", cfg.base_url.trim_end_matches('/'), path)
    }

    fn apply_auth(
        &self,
        request: reqwest::RequestBuilder,
        cfg: &ProviderConfig,
    ) -> reqwest::RequestBuilder {
        // An absent key must mean an absent header. Sending an empty bearer
        // token makes some servers reject the request as malformed and others
        // treat it as an anonymous caller, and the two failures look identical
        // from here.
        match cfg
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            Some(key) => request.header("authorization", format!("Bearer {key}")),
            None => request,
        }
    }

    /// Redact the configured key from an error message before it is shown.
    fn scrub(cfg: &ProviderConfig, text: impl Into<String>) -> String {
        let secrets: Vec<&str> = cfg
            .api_key
            .as_deref()
            .filter(|k| !k.trim().is_empty())
            .into_iter()
            .collect();
        redact(&text.into(), &secrets)
    }

    fn host(base_url: &str) -> String {
        base_url
            .split("://")
            .nth(1)
            .unwrap_or(base_url)
            .split('/')
            .next()
            .unwrap_or(base_url)
            .to_string()
    }

    /// `GET /models`. Returns the provider's list, or an error the reader can
    /// act on.
    pub async fn list_models(&self, cfg: &ProviderConfig) -> Result<Vec<ModelInfo>, AgentError> {
        let url = Self::endpoint(cfg, "models");
        let host = Self::host(&cfg.base_url);
        let request = self
            .http
            .get(&url)
            .timeout(Duration::from_secs(MODELS_TIMEOUT_SECS));
        let resp =
            self.apply_auth(request, cfg)
                .send()
                .await
                .map_err(|e| AgentError::Transport {
                    host: host.clone(),
                    reason: transport_reason(&e),
                })?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AgentError::Http {
                host,
                status: status.as_u16(),
                message: Self::scrub(cfg, shorten(&text)),
            });
        }

        parse_models(&text, &host)
    }

    /// `POST /chat/completions`, non-streaming.
    pub async fn chat(
        &self,
        cfg: &ProviderConfig,
        timeout: Duration,
        model: &str,
        system: &str,
        user: &str,
        max_tokens: u32,
    ) -> Result<ChatReply, AgentError> {
        let url = Self::endpoint(cfg, "chat/completions");
        let host = Self::host(&cfg.base_url);
        let body = serde_json::json!({
            "model": model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
            // Zero for the same reason the trust layer uses zero: this is not a
            // creative task, and a deterministic answer is the one that can be
            // compared to its inputs when something looks wrong.
            "temperature": 0,
            "max_tokens": max_tokens,
            "stream": false,
        });

        let request = self.http.post(&url).timeout(timeout).json(&body);
        let resp =
            self.apply_auth(request, cfg)
                .send()
                .await
                .map_err(|e| AgentError::Transport {
                    host: host.clone(),
                    reason: transport_reason(&e),
                })?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AgentError::Http {
                host,
                status: status.as_u16(),
                message: Self::scrub(cfg, shorten(&text)),
            });
        }

        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| AgentError::BadResponse { host: host.clone() })?;
        let content = parsed
            .pointer("/choices/0/message/content")
            .and_then(|c| c.as_str())
            .ok_or(AgentError::BadResponse { host: host.clone() })?;
        let model = parsed
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or(model)
            .to_string();
        let finish_reason = parsed
            .pointer("/choices/0/finish_reason")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        Ok(ChatReply {
            content: content.to_string(),
            model,
            finish_reason,
        })
    }

    /// `POST /chat/completions` with tools, for the agent loop.
    ///
    /// `messages` and `tools` are already in OpenAI's wire shape: the loop owns
    /// the transcript, and this method owns only the request and the parse. A
    /// tool call's arguments are decoded here when they are a JSON string, so
    /// the caller never has to guess which form a provider used.
    pub async fn chat_tools(
        &self,
        cfg: &ProviderConfig,
        timeout: Duration,
        model: &str,
        messages: &[serde_json::Value],
        tools: &[serde_json::Value],
        max_tokens: u32,
    ) -> Result<ToolReply, AgentError> {
        let url = Self::endpoint(cfg, "chat/completions");
        let host = Self::host(&cfg.base_url);
        let body = serde_json::json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto",
            "temperature": 0,
            "max_tokens": max_tokens,
            "stream": false,
        });

        let request = self.http.post(&url).timeout(timeout).json(&body);
        let resp =
            self.apply_auth(request, cfg)
                .send()
                .await
                .map_err(|e| AgentError::Transport {
                    host: host.clone(),
                    reason: transport_reason(&e),
                })?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AgentError::Http {
                host,
                status: status.as_u16(),
                message: Self::scrub(cfg, shorten(&text)),
            });
        }

        let parsed: serde_json::Value = serde_json::from_str(&text)
            .map_err(|_| AgentError::BadResponse { host: host.clone() })?;
        let message = parsed
            .pointer("/choices/0/message")
            .ok_or(AgentError::BadResponse { host: host.clone() })?;
        let content = message
            .get("content")
            .and_then(|c| c.as_str())
            .map(str::to_string)
            .filter(|c| !c.trim().is_empty());
        let tool_calls = message
            .get("tool_calls")
            .and_then(|c| c.as_array())
            .map(|calls| {
                calls
                    .iter()
                    .enumerate()
                    .filter_map(|(index, call)| {
                        let function = call.get("function")?;
                        let name = function.get("name")?.as_str()?.to_string();
                        let raw = function.get("arguments").cloned().unwrap_or_default();
                        let arguments = match raw {
                            serde_json::Value::String(text) => {
                                serde_json::from_str(&text).unwrap_or(serde_json::Value::Null)
                            }
                            other => other,
                        };
                        let id = call
                            .get("id")
                            .and_then(|i| i.as_str())
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("call_{index}"));
                        Some(ToolCall {
                            id,
                            name,
                            arguments,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let model = parsed
            .get("model")
            .and_then(|m| m.as_str())
            .unwrap_or(model)
            .to_string();
        let finish_reason = parsed
            .pointer("/choices/0/finish_reason")
            .and_then(|reason| reason.as_str())
            .map(str::to_string);

        Ok(ToolReply {
            content,
            tool_calls,
            model,
            finish_reason,
        })
    }

    /// A connection test for the setup card.
    ///
    /// One fixed, tiny prompt: the card wants to know that this key, model and
    /// URL can complete a request. Listing `/models` is not the test, because
    /// some gateways implement chat and not that route.
    pub async fn test(&self, cfg: &ProviderConfig, timeout: Duration) -> TestOutcome {
        let started = Instant::now();
        match self
            .chat(
                cfg,
                timeout,
                &cfg.model,
                "You are a connection test.",
                "Reply with the single word ok.",
                8,
            )
            .await
        {
            Ok(reply) => TestOutcome {
                ok: true,
                latency_ms: started.elapsed().as_millis() as u64,
                model: Some(reply.model),
                error: None,
            },
            Err(err) => TestOutcome {
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                model: None,
                error: Some(err.to_string()),
            },
        }
    }
}

/// Parse an OpenAI-style model list, tolerating the several shapes providers
/// actually return: `{data:[{id}]}`, `{models:[{name}]}`, or a bare array.
fn parse_models(text: &str, host: &str) -> Result<Vec<ModelInfo>, AgentError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| AgentError::BadResponse {
            host: host.to_string(),
        })?;

    let entries = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(|v| v.as_array())
        .or_else(|| value.as_array());

    let Some(entries) = entries else {
        return Err(AgentError::BadResponse {
            host: host.to_string(),
        });
    };

    let mut models: Vec<ModelInfo> = entries
        .iter()
        .filter_map(|entry| {
            if let Some(id) = entry.as_str() {
                return Some(ModelInfo {
                    id: id.to_string(),
                    label: None,
                });
            }
            let id = entry
                .get("id")
                .or_else(|| entry.get("name"))
                .or_else(|| entry.get("model"))
                .and_then(|v| v.as_str())?;
            let label = entry
                .get("name")
                .and_then(|v| v.as_str())
                .filter(|l| *l != id)
                .map(str::to_string);
            Some(ModelInfo {
                id: id.to_string(),
                label,
            })
        })
        .collect();

    // Stable order so the picker does not reshuffle between two identical
    // responses, and so a test can assert an exact list.
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    Ok(models)
}

/// A short, single-line excerpt of an error body. Providers sometimes return an
/// HTML page; showing the reader 40 KB of markup is not an error message.
fn shorten(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = collapsed.chars().take(300).collect();
    if collapsed.chars().count() > 300 {
        out.push('…');
    }
    if out.is_empty() {
        out.push_str("no message");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(base_url: &str, key: Option<&str>) -> ProviderConfig {
        ProviderConfig {
            preset: "custom".to_string(),
            label: "test".to_string(),
            base_url: base_url.to_string(),
            model: "test-model".to_string(),
            api_key: key.map(str::to_string),
            is_local: key.is_none(),
            enabled: true,
            fallback_models: Vec::new(),
        }
    }

    #[test]
    fn models_parse_from_every_shape_providers_use() {
        let openai = r#"{"data":[{"id":"b","name":"B"},{"id":"a"}]}"#;
        let listed = parse_models(openai, "h").unwrap();
        assert_eq!(
            listed,
            vec![
                ModelInfo {
                    id: "a".to_string(),
                    label: None
                },
                ModelInfo {
                    id: "b".to_string(),
                    label: Some("B".to_string())
                },
            ]
        );

        let ollama = r#"{"models":[{"name":"llama3.2"}]}"#;
        assert_eq!(
            parse_models(ollama, "h").unwrap(),
            vec![ModelInfo {
                id: "llama3.2".to_string(),
                label: None
            }]
        );

        let bare = r#"["m1","m2"]"#;
        assert_eq!(parse_models(bare, "h").unwrap().len(), 2);

        assert!(parse_models("not json", "h").is_err());
        assert!(parse_models("{}", "h").is_err());
    }

    #[test]
    fn shorten_collapses_and_caps_a_body() {
        assert_eq!(shorten(""), "no message");
        assert_eq!(shorten("a\n\n  b\tc"), "a b c");
        assert_eq!(shorten(&"x".repeat(400)).chars().count(), 301);
    }

    #[tokio::test]
    async fn a_no_key_provider_sends_no_authorization_header() {
        use axum::{extract::State, routing::get, Router};
        use std::sync::{Arc, Mutex};

        let seen: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let app = Router::new()
            .route(
                "/v1/models",
                get(
                    |State(seen): State<Arc<Mutex<Option<String>>>>,
                     req: axum::http::Request<axum::body::Body>| async move {
                        *seen.lock().unwrap() = req
                            .headers()
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        axum::Json(serde_json::json!({"data":[{"id":"m"}]}))
                    },
                ),
            )
            .with_state(seen.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = Client::standalone();
        let models = client
            .list_models(&cfg(&format!("http://{addr}/v1"), None))
            .await
            .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            None,
            "a keyless provider must get no auth header"
        );

        server.abort();
    }

    #[test]
    fn a_key_never_appears_in_an_error() {
        let c = cfg("https://api.example.com/v1", Some("sk-super-secret"));
        let scrubbed = Client::scrub(&c, "bad key sk-super-secret in body");
        assert!(!scrubbed.contains("sk-super-secret"));
        assert!(scrubbed.contains("***"));
    }

    #[test]
    fn error_codes_say_what_the_reader_can_do() {
        assert_eq!(AgentError::NotConfigured.code(), "agent_not_configured");
        assert_eq!(AgentError::ConsentRequired.code(), "agent_consent_required");
        assert_eq!(
            AgentError::Http {
                host: "h".into(),
                status: 401,
                message: "x".into()
            }
            .code(),
            "agent_provider_rejected_key"
        );
        assert_eq!(
            AgentError::Http {
                host: "h".into(),
                status: 500,
                message: "x".into()
            }
            .code(),
            "agent_provider_error"
        );
    }
}

//! The agents' configuration and run types.
//!
//! Pure data plus the rules that decide whether a value is usable. No database,
//! no network: the repository layer stores these and the API layer serves them,
//! and both get their validation from one place rather than each inventing a
//! version.
//!
//! The key rule runs through all of it: a provider's key is an *input*. The
//! stored row holds it so a request can use it; every type that leaves the
//! server reports `has_key` instead, and the one helper that echoes text
//! ([`redact`]) is how a key cannot end up in a run's error or a log line.

use serde::{Deserialize, Serialize};

use crate::agent::presets;
use crate::error::{Error, Result};
use crate::ids::ProviderId;

pub const MAX_LABEL_CHARS: usize = 80;
pub const MAX_MODEL_CHARS: usize = 200;
pub const MAX_BASE_URL_CHARS: usize = 300;
pub const MIN_TIMEOUT_SECS: u32 = 5;
pub const MAX_TIMEOUT_SECS: u32 = 600;
pub const DEFAULT_TIMEOUT_SECS: u32 = 60;
pub const DEFAULT_DAILY_CALL_CAP: u32 = 50;
pub const MAX_DAILY_CALL_CAP: u32 = 10_000;
pub const MAX_FALLBACK_MODELS: usize = 5;
pub const MAX_SESSION_TITLE_CHARS: usize = 120;

/// A provider as stored, without the key.
///
/// `has_key` rather than the value is the whole point of this type: it is what
/// the API returns, so the secret has no field to travel in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: ProviderId,
    pub preset: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub is_local: bool,
    pub enabled: bool,
    /// True when a key is stored. Never the key itself.
    pub has_key: bool,
    /// The last four characters, for "key saved ····1234". Never more.
    pub key_hint: Option<String>,
    /// Ordered models to try when `model` fails.
    pub fallback_models: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// A provider with its key, as the repository reads it for an outbound call.
///
/// Deliberately not `Serialize`: this is the only shape that carries the
/// secret, and keeping it out of serde means it cannot be accidentally returned
/// by a handler that forgets which type it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSecret {
    pub provider: Provider,
    /// `None` for an endpoint that needs no key, such as a local server.
    pub api_key: Option<String>,
}

/// What a create request may send.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderInput {
    pub preset: String,
    pub label: String,
    /// Omitted for a known preset: the preset's URL is used. Required for
    /// `custom`.
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub is_local: Option<bool>,
    #[serde(default)]
    pub enabled: Option<bool>,
    /// Ordered fallbacks; omitted means none.
    #[serde(default)]
    pub fallback_models: Option<Vec<String>>,
}

/// What an update may change. Every field optional; absent means "leave it".
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderPatch {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// A new key. An empty string is refused rather than silently stored, so
    /// clearing is spelled with `clearKey` and a typo cannot wipe a working key.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Removes the stored key. Separate from `apiKey` for the reason above.
    #[serde(default)]
    pub clear_key: Option<bool>,
    #[serde(default)]
    pub is_local: Option<bool>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub fallback_models: Option<Vec<String>>,
}

/// The resolved values a create or update writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    pub preset: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub is_local: bool,
    pub enabled: bool,
    pub fallback_models: Vec<String>,
}

fn validate_label(raw: &str) -> Result<String> {
    let label = raw.trim();
    if label.is_empty() {
        return Err(Error::validation(
            "agent_provider",
            "label",
            "a name is required",
        ));
    }
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(Error::validation(
            "agent_provider",
            "label",
            format!("a name is limited to {MAX_LABEL_CHARS} characters"),
        ));
    }
    Ok(label.to_string())
}

/// Validate and normalise a base URL.
///
/// Not a full URL parser: the value is a prefix that `/chat/completions` is
/// appended to, so the checks that matter are that it is http(s), that it has a
/// host, and that it carries no credentials -- a key in the URL would end up in
/// every log line and in the provider's own access log.
pub fn validate_base_url(raw: &str) -> Result<String> {
    let url = raw.trim();
    if url.is_empty() {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "a base URL is required",
        ));
    }
    if url.chars().count() > MAX_BASE_URL_CHARS {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            format!("a base URL is limited to {MAX_BASE_URL_CHARS} characters"),
        ));
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "must start with http:// or https://",
        ));
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "must start with http:// or https://",
        ));
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "has no host",
        ));
    }
    if authority.contains('@') {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "must not contain credentials",
        ));
    }
    if url.chars().any(char::is_whitespace) {
        return Err(Error::validation(
            "agent_provider",
            "baseUrl",
            "contains whitespace",
        ));
    }
    Ok(url.trim_end_matches('/').to_string())
}

fn validate_model(raw: &str) -> Result<String> {
    let model = raw.trim();
    if model.is_empty() {
        return Err(Error::validation(
            "agent_provider",
            "model",
            "a model name is required; use Test connection to list what the provider serves",
        ));
    }
    if model.chars().count() > MAX_MODEL_CHARS {
        return Err(Error::validation(
            "agent_provider",
            "model",
            format!("a model name is limited to {MAX_MODEL_CHARS} characters"),
        ));
    }
    Ok(model.to_string())
}

/// Turn a create request into the values to store.
pub fn resolve_create(input: &ProviderInput) -> Result<ProviderConfig> {
    let preset = presets::preset(input.preset.trim()).ok_or_else(|| {
        Error::validation(
            "agent_provider",
            "preset",
            format!("`{}` is not a known provider", input.preset),
        )
    })?;

    let label = validate_label(&input.label)?;

    let base_url = match input
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(url) => validate_base_url(url)?,
        None => {
            if preset.base_url.is_empty() {
                return Err(Error::validation(
                    "agent_provider",
                    "baseUrl",
                    "a custom provider needs a base URL",
                ));
            }
            preset.base_url.to_string()
        }
    };

    let model = match input
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(m) => validate_model(m)?,
        // Validated too, not assumed: a preset with no suggestion (custom) must
        // fail here rather than store a row whose model is the empty string.
        None => validate_model(preset.default_model)?,
    };

    let api_key = input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(ProviderConfig {
        preset: preset.id.to_string(),
        label,
        base_url,
        model,
        api_key,
        // The reader's explicit choice wins; otherwise the preset decides.
        is_local: input.is_local.unwrap_or(preset.is_local),
        enabled: input.enabled.unwrap_or(true),
        fallback_models: validate_fallbacks(input.fallback_models.as_deref())?,
    })
}

/// Apply a patch to a stored configuration.
pub fn apply_patch(current: &ProviderConfig, patch: &ProviderPatch) -> Result<ProviderConfig> {
    let mut next = current.clone();

    if let Some(label) = &patch.label {
        next.label = validate_label(label)?;
    }
    if let Some(url) = &patch.base_url {
        next.base_url = validate_base_url(url)?;
    }
    if let Some(model) = &patch.model {
        next.model = validate_model(model)?;
    }
    if let Some(key) = &patch.api_key {
        let key = key.trim();
        if key.is_empty() {
            return Err(Error::validation(
                "agent_provider",
                "apiKey",
                "send clearKey to remove a key; an empty apiKey is refused so a typo cannot wipe one",
            ));
        }
        next.api_key = Some(key.to_string());
    }
    if patch.clear_key == Some(true) {
        next.api_key = None;
    }
    if let Some(local) = patch.is_local {
        next.is_local = local;
    }
    if let Some(enabled) = patch.enabled {
        next.enabled = enabled;
    }
    if let Some(models) = &patch.fallback_models {
        next.fallback_models = validate_fallbacks(Some(models))?;
    }

    Ok(next)
}

fn validate_fallbacks(models: Option<&[String]>) -> Result<Vec<String>> {
    let Some(models) = models else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for raw in models {
        let model = raw.trim();
        if model.is_empty() {
            continue;
        }
        if out.iter().any(|existing: &String| existing == model) {
            continue;
        }
        if out.len() == MAX_FALLBACK_MODELS {
            return Err(Error::validation(
                "agent_provider",
                "fallbackModels",
                format!("at most {MAX_FALLBACK_MODELS} fallback models"),
            ));
        }
        if model.chars().count() > MAX_MODEL_CHARS {
            return Err(Error::validation(
                "agent_provider",
                "fallbackModels",
                format!("a model name is limited to {MAX_MODEL_CHARS} characters"),
            ));
        }
        out.push(model.to_string());
    }
    Ok(out)
}

/// The last four characters of a key, for display only.
pub fn key_hint(api_key: Option<&str>) -> Option<String> {
    let key = api_key?.trim();
    if key.is_empty() {
        return None;
    }
    let chars: Vec<char> = key.chars().collect();
    let start = chars.len().saturating_sub(4);
    Some(chars[start..].iter().collect())
}

/// The single settings row, as served.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSettings {
    pub active_provider_id: Option<ProviderId>,
    pub external_consent: bool,
    /// Whether prompts may contain the reader's name, college, contact details
    /// and raw resume text. Off by default: skills, goals and counts are enough
    /// for most answers.
    pub share_personal_details: bool,
    pub timeout_secs: u32,
    pub daily_call_cap: u32,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            active_provider_id: None,
            external_consent: false,
            share_personal_details: false,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            daily_call_cap: DEFAULT_DAILY_CALL_CAP,
        }
    }
}

/// A full settings write. `activeProviderId` is nullable on purpose: `null`
/// clears the selection, which is different from omitting the field.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentSettingsInput {
    #[serde(default)]
    pub active_provider_id: Option<String>,
    pub external_consent: bool,
    /// Missing means "keep personal details private", so an older client that
    /// does not send this field cannot silently widen what the agent sees.
    #[serde(default)]
    pub share_personal_details: bool,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u32,
    #[serde(default = "default_cap")]
    pub daily_call_cap: u32,
}

fn default_timeout() -> u32 {
    DEFAULT_TIMEOUT_SECS
}

fn default_cap() -> u32 {
    DEFAULT_DAILY_CALL_CAP
}

impl AgentSettingsInput {
    /// The provider id parsed, with `None` for an empty string or explicit null.
    pub fn provider_id(&self) -> Result<Option<ProviderId>> {
        match self.active_provider_id.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some(raw) => ProviderId::parse(raw).map(Some).map_err(|e| {
                Error::validation("agent_settings", "activeProviderId", e.to_string())
            }),
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.provider_id()?;
        if !(MIN_TIMEOUT_SECS..=MAX_TIMEOUT_SECS).contains(&self.timeout_secs) {
            return Err(Error::validation(
                "agent_settings",
                "timeoutSecs",
                format!("must be between {MIN_TIMEOUT_SECS} and {MAX_TIMEOUT_SECS} seconds"),
            ));
        }
        if !(1..=MAX_DAILY_CALL_CAP).contains(&self.daily_call_cap) {
            return Err(Error::validation(
                "agent_settings",
                "dailyCallCap",
                format!("must be between 1 and {MAX_DAILY_CALL_CAP}"),
            ));
        }
        Ok(())
    }
}

/// Which agent a run or message belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    /// Diagnoses the running installation. Reads; never writes code.
    Doctor,
    /// Produces career output. Suggests; the reader applies.
    Copilot,
}

impl AgentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Doctor => "doctor",
            Self::Copilot => "copilot",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "doctor" => Some(Self::Doctor),
            "copilot" => Some(Self::Copilot),
            _ => None,
        }
    }
}

/// The lifecycle of one run.
///
/// `Running` is written before the provider is called, so a process that dies
/// mid-call leaves a visible `running` row rather than no evidence at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Running,
    /// Paused on tool calls that need the reader's approval. Not finished, and
    /// no `finished_at` is written: a waiting run can still do work.
    Waiting,
    Done,
    /// Stopped by the reader while waiting. No proposed change ran.
    Cancelled,
    Error,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "running" => Some(Self::Running),
            "waiting" => Some(Self::Waiting),
            "done" => Some(Self::Done),
            "cancelled" => Some(Self::Cancelled),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

/// One generation, as served. The raw input json is not returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRun {
    pub id: crate::ids::AgentRunId,
    pub agent: AgentKind,
    /// The saved conversation this run belongs to. Doctor runs are not sessions.
    pub session_id: Option<crate::ids::AgentSessionId>,
    pub kind: String,
    pub status: RunStatus,
    pub provider_id: Option<ProviderId>,
    pub model: Option<String>,
    pub output: Option<serde_json::Value>,
    pub error: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

/// A saved Copilot conversation, as listed in the console.
///
/// The transcript lives in its runs; this is the durable thread around them so
/// a reader can come back to "Resume review" weeks later instead of scrolling
/// one flat run history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSession {
    pub id: crate::ids::AgentSessionId,
    pub agent: AgentKind,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub run_count: i64,
    pub last_run_id: Option<crate::ids::AgentRunId>,
    pub last_status: Option<RunStatus>,
}

/// A stored chat turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessage {
    pub id: crate::ids::AgentMessageId,
    pub agent: AgentKind,
    pub role: String,
    pub content: String,
    pub created_at: String,
}

/// Today's model-call usage against the configured ceiling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsage {
    pub day: String,
    pub calls: i64,
    pub cap: u32,
}

/// Remove every occurrence of any secret from text that is about to be stored
/// or logged.
///
/// Runs on the way out, not on the way in: the request builder needs the real
/// key, and redaction at the boundary is the only place that cannot be skipped
/// by a new caller.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if secret.trim().is_empty() {
            continue;
        }
        if out.contains(secret) {
            out = out.replace(secret, "***");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(preset: &str, label: &str) -> ProviderInput {
        ProviderInput {
            preset: preset.to_string(),
            label: label.to_string(),
            base_url: None,
            model: None,
            api_key: None,
            is_local: None,
            enabled: None,
            fallback_models: None,
        }
    }

    #[test]
    fn a_known_preset_fills_in_the_base_url_and_model() {
        let cfg = resolve_create(&input("groq", "Groq")).unwrap();
        assert_eq!(cfg.base_url, "https://api.groq.com/openai/v1");
        assert_eq!(cfg.model, "llama-3.3-70b-versatile");
        assert!(!cfg.is_local);
        assert!(cfg.api_key.is_none());
    }

    #[test]
    fn a_local_preset_is_local_and_needs_no_key() {
        let cfg = resolve_create(&input("ollama", "Ollama")).unwrap();
        assert!(cfg.is_local);
        assert!(cfg.api_key.is_none());
    }

    #[test]
    fn a_custom_provider_needs_a_base_url_but_accepts_one() {
        assert!(resolve_create(&input("custom", "Mine")).is_err());
        let mut i = input("custom", "Mine");
        i.base_url = Some("http://192.168.1.10:1234/v1/".to_string());
        i.model = Some("llama3".to_string());
        let cfg = resolve_create(&i).unwrap();
        // The trailing slash is normalised away so appending the path is a
        // single join rather than a special case.
        assert_eq!(cfg.base_url, "http://192.168.1.10:1234/v1");
    }

    #[test]
    fn an_unknown_preset_is_refused() {
        assert!(resolve_create(&input("not-a-provider", "X")).is_err());
    }

    #[test]
    fn a_base_url_with_credentials_is_refused() {
        // A key in the URL would be logged by the provider and by this app.
        assert!(validate_base_url("https://user:sk-123@api.example.com/v1").is_err());
    }

    #[test]
    fn a_non_http_scheme_is_refused() {
        assert!(validate_base_url("file:///etc/passwd").is_err());
        assert!(validate_base_url("api.example.com/v1").is_err());
    }

    #[test]
    fn a_blank_label_is_refused_and_a_blank_model_falls_back_to_the_preset() {
        let blank_label = input("groq", "   ");
        assert!(resolve_create(&blank_label).is_err());

        // Whitespace in the model field is "not filled in", not "a model named
        // spaces", so the preset's suggestion is used. On a custom provider
        // there is no suggestion, and the empty result is refused below.
        let mut i = input("groq", "Groq");
        i.model = Some("   ".to_string());
        assert_eq!(resolve_create(&i).unwrap().model, "llama-3.3-70b-versatile");

        let mut custom = input("custom", "Mine");
        custom.base_url = Some("http://127.0.0.1:1234/v1".to_string());
        assert!(resolve_create(&custom).is_err());
    }

    #[test]
    fn a_patch_of_an_empty_key_is_refused_and_clear_key_removes_it() {
        let mut cfg = resolve_create(&input("groq", "Groq")).unwrap();
        cfg.api_key = Some("sk-live".to_string());

        let blank = ProviderPatch {
            api_key: Some("  ".to_string()),
            ..ProviderPatch::default()
        };
        assert!(apply_patch(&cfg, &blank).is_err());

        let clearing = ProviderPatch {
            clear_key: Some(true),
            ..ProviderPatch::default()
        };
        assert!(apply_patch(&cfg, &clearing).unwrap().api_key.is_none());
    }

    #[test]
    fn settings_timeout_is_bounded() {
        let ok = AgentSettingsInput {
            active_provider_id: None,
            external_consent: false,
            share_personal_details: false,
            timeout_secs: 60,
            daily_call_cap: 50,
        };
        assert!(ok.validate().is_ok());

        let too_short = AgentSettingsInput {
            timeout_secs: 1,
            ..ok.clone()
        };
        assert!(too_short.validate().is_err());
        let too_long = AgentSettingsInput {
            timeout_secs: 10_000,
            ..ok
        };
        assert!(too_long.validate().is_err());
    }

    #[test]
    fn a_blank_active_provider_id_means_none() {
        let blank = AgentSettingsInput {
            active_provider_id: Some("   ".to_string()),
            external_consent: false,
            share_personal_details: false,
            timeout_secs: 60,
            daily_call_cap: 50,
        };
        assert_eq!(blank.provider_id().unwrap(), None);
    }

    #[test]
    fn redact_removes_every_secret_it_is_given() {
        let text = "call failed with key sk-abc and sk-def";
        assert_eq!(
            redact(text, &["sk-abc", "sk-def"]),
            "call failed with key *** and ***"
        );
        // An empty secret must not turn every character into `***`.
        assert_eq!(redact("hello", &[""]), "hello");
    }
}

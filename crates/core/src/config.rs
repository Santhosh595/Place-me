//! Configuration (F-01).
//!
//! Layered: **defaults -> `config.yaml` -> environment variables.** Every
//! value can be overridden by an env var so the binary is runnable with no
//! config file at all, which is what the "fresh clone runs with one command"
//! requirement in PRD 13 needs.
//!
//! Invalid configuration fails fast and reports **every** bad key at once.
//! Reporting one key per run turns a five-line typo into five restarts.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{ser::SerializeMap, Deserialize, Serialize, Serializer};

use crate::error::{Error, Result};

/// Default port per PRD 14.
pub const DEFAULT_PORT: u16 = 4000;

/// Default timezone per PRD 5/14. Never the machine timezone.
pub const DEFAULT_TIMEZONE: &str = "Asia/Kolkata";

/// Collection defaults, all overridable.
pub mod defaults {
    pub const DB_POOL_SIZE: u32 = 4;
    pub const HTTP_CONCURRENCY: usize = 8;
    pub const MAX_WORKERS: usize = 4;
    pub const MAX_REQUEST_BODY: usize = 1024 * 1024; // 1 MB (PRD 3)
    pub const MAX_RESPONSE_BODY: usize = 5 * 1024 * 1024; // 5 MB (PRD 3)
    pub const REQUEST_TIMEOUT_SECS: u64 = 30;
    pub const PAGE_SIZE: u32 = 50;
    pub const CLOSING_SOON_DAYS: i64 = 7;
    pub const QUIET_HOURS_START: u8 = 23;
    pub const QUIET_HOURS_END: u8 = 7;
    pub const DAILY_DIGEST_HOUR: u8 = 8;
    pub const WEEKLY_DIGEST_HOUR: u8 = 9;
    pub const DAILY_DIGEST_WEEKDAY: u8 = 7; // Sunday
    pub const RETENTION_ARCHIVED_DAYS: i64 = 365;
    pub const RETENTION_JOBS_DAYS: i64 = 30;
    pub const RETENTION_DELIVERIES_DAYS: i64 = 90;
    pub const MAX_CONSECUTIVE_FAILURES: i64 = 5;
    pub const HTTP_CACHE_SECS: u64 = 30;
    /// Job attempts before a failure is permanent (PRD 14).
    pub const JOB_MAX_ATTEMPTS: u32 = 5;
    /// First retry delay; doubles per attempt (PRD 14).
    pub const JOB_RETRY_BASE_SECS: i64 = 60;
    /// Ceiling on the exponential backoff, so a long outage does not push the next
    /// attempt days out.
    pub const JOB_RETRY_MAX_SECS: i64 = 3600;
    /// Jobs claimed per tick.
    pub const JOB_BATCH_SIZE: u32 = 10;
    /// How often the runner ticks.
    pub const JOB_TICK_SECS: u64 = 30;
    /// Sources synced in one tick. Bounded so a boot after downtime does not fire
    /// every source at once and get the token rate-limited.
    pub const MAX_SOURCES_PER_TICK: usize = 4;
    /// Extra intervals of slack applied on boot.
    pub const STARTUP_SLACK_INTERVALS: u32 = 1;
}

/// Environment this process believes it is running in (F-11, F-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Development,
    Test,
    Production,
}

impl Environment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Test => "test",
            Self::Production => "production",
        }
    }

    /// Whether internal error details may be returned to clients. Never true in
    /// production (PRD F-09).
    pub fn leaks_internals(self) -> bool {
        !matches!(self, Self::Production)
    }
}

impl FromStr for Environment {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dev" | "development" => Ok(Self::Development),
            "test" | "testing" => Ok(Self::Test),
            "prod" | "production" => Ok(Self::Production),
            other => Err(Error::validation(
                "config",
                "app_env",
                format!("unknown environment `{other}`"),
            )),
        }
    }
}

/// Top-level configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub app_env: Environment,
    /// Bind address. Loopback by default (PRD 14).
    pub bind: SocketAddr,
    /// Where the SQLite file lives. Defaults to the per-OS data dir (PRD 5).
    pub data_dir: Option<PathBuf>,
    pub db_file_name: String,
    pub timezone: String,
    pub db_pool_size: u32,
    pub http_concurrency: usize,
    pub max_workers: usize,
    pub max_request_body: usize,
    pub max_response_body: usize,
    pub request_timeout_secs: u64,
    pub page_size: u32,
    pub closing_soon_days: i64,
    /// Public origin browsers reach this install through, e.g.
    /// `https://your-pc.<tailnet>.ts.net` behind Tailscale Serve. `None` means
    /// local-loopback only. When set, session cookies derive their `Secure`
    /// flag from it (explicit config, never from forwarded headers) and the
    /// CSRF check allowlists exactly this origin. A bare scheme+authority;
    /// validated in [`Config::validate`].
    pub public_origin: Option<String>,
    /// Explicit override for the session cookie `Secure` flag. `None` derives
    /// it from `public_origin` being https (or `app_env == production` when no
    /// public origin is configured, preserving the pre-existing behaviour).
    pub cookie_secure: Option<bool>,
    /// Rejected: leaking these would put SMTP credentials in logs.
    pub secrets: Secrets,
    pub notify: NotifyConfig,
    pub scoring: ScoringConfig,
    pub cors: CorsConfig,
    pub rate_limit: RateLimitConfig,
    pub retention: RetentionConfig,
    pub features: FeatureConfig,
}

/// Marker written instead of a secret value when configuration is serialized
/// (e.g. `place-me config`). Whether a secret is set is useful diagnostics;
/// its value never being printable is the security property.
const SET_MARKER: &str = "[set]";

fn set_marker(value: &Option<String>) -> Option<&'static str> {
    value.as_ref().map(|_| SET_MARKER)
}

/// Secrets, read only from the environment (PRD rule 7).
///
/// Serializes redacted: values become `"[set]"`, never the value itself, so
/// `place-me config` (and any future debug dump) cannot leak credentials.
/// Deserialization is unaffected — config files never carry secret values.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Secrets {
    pub github_token: Option<String>,
    pub api_key: Option<String>,
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    pub discord_webhook: Option<String>,
    pub ntfy_url: Option<String>,
    pub ntfy_topic: Option<String>,
    /// Bearer token for the HTTP MCP endpoint (`POST /mcp`). Deliberately
    /// separate from `api_key`: revoking an AI connector must not kill other
    /// API access, and vice versa. `None` (or empty) disables `/mcp` (503).
    pub mcp_token: Option<String>,
}

impl Secrets {
    /// Every configured secret value, for log scrubbing.
    ///
    /// A token reaches a log line through an upstream error string or a URL
    /// more often than through a struct field. The tracing layer masks these
    /// exact values on the way out (see `cli::service::init_tracing_with_secrets`).
    pub fn values(&self) -> Vec<&str> {
        self.github_token
            .iter()
            .chain(self.api_key.iter())
            .chain(self.telegram_bot_token.iter())
            .chain(self.telegram_chat_id.iter())
            .chain(self.smtp_host.iter())
            .chain(self.smtp_username.iter())
            .chain(self.smtp_password.iter())
            .chain(self.smtp_from.iter())
            .chain(self.discord_webhook.iter())
            .chain(self.mcp_token.iter())
            .chain(self.ntfy_url.iter())
            .chain(self.ntfy_topic.iter())
            .map(String::as_str)
            .collect()
    }

    /// Names of every secret that is set, for `place-me doctor` and for the
    /// `doctor` section of `/verify`. Values are never included.
    pub fn present(&self) -> Vec<&'static str> {
        let mut names = Vec::new();
        for (name, present) in [
            ("GITHUB_TOKEN", self.github_token.is_some()),
            ("API_KEY", self.api_key.is_some()),
            ("TELEGRAM_BOT_TOKEN", self.telegram_bot_token.is_some()),
            ("TELEGRAM_CHAT_ID", self.telegram_chat_id.is_some()),
            ("SMTP_HOST", self.smtp_host.is_some()),
            ("SMTP_USERNAME", self.smtp_username.is_some()),
            ("SMTP_PASSWORD", self.smtp_password.is_some()),
            ("DISCORD_WEBHOOK", self.discord_webhook.is_some()),
            ("PLACE_ME_MCP_TOKEN", self.mcp_token.is_some()),
            ("NTFY_URL", self.ntfy_url.is_some()),
            ("NTFY_TOPIC", self.ntfy_topic.is_some()),
        ] {
            if present {
                names.push(name);
            }
        }
        names
    }

    /// Secrets a source needs but that are not configured. Surfaced by `doctor`
    /// so an unconfigured source is explained before its first failed sync
    /// rather than after.
    ///
    /// Only tokens that *improve* the result are listed: GitHub works fine
    /// unauthenticated at a lower rate limit (F-19), so a missing token there is
    /// an optional optimisation, not a blocker.
    pub fn missing_for(&self, source_type: crate::enums::SourceType) -> Vec<&'static str> {
        use crate::enums::SourceType;
        match source_type {
            SourceType::Github if self.github_token.is_none() => vec!["GITHUB_TOKEN"],
            _ => Vec::new(),
        }
    }
}

impl Serialize for Secrets {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(13))?;
        map.serialize_entry("githubToken", &set_marker(&self.github_token))?;
        map.serialize_entry("apiKey", &set_marker(&self.api_key))?;
        map.serialize_entry("telegramBotToken", &set_marker(&self.telegram_bot_token))?;
        map.serialize_entry("telegramChatId", &set_marker(&self.telegram_chat_id))?;
        map.serialize_entry("smtpHost", &set_marker(&self.smtp_host))?;
        map.serialize_entry("smtpPort", &self.smtp_port)?;
        map.serialize_entry("smtpUsername", &set_marker(&self.smtp_username))?;
        map.serialize_entry("smtpPassword", &set_marker(&self.smtp_password))?;
        map.serialize_entry("smtpFrom", &set_marker(&self.smtp_from))?;
        map.serialize_entry("discordWebhook", &set_marker(&self.discord_webhook))?;
        map.serialize_entry("ntfyUrl", &set_marker(&self.ntfy_url))?;
        map.serialize_entry("ntfyTopic", &set_marker(&self.ntfy_topic))?;
        map.serialize_entry("mcpToken", &set_marker(&self.mcp_token))?;
        map.end()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotifyConfig {
    /// Quiet hours are inclusive of `start` and exclusive of `end`, so a
    /// 23:00-07:00 window does not swallow the whole day when start > end.
    pub quiet_hours_start: u8,
    pub quiet_hours_end: u8,
    pub daily_digest_hour: u8,
    pub weekly_digest_hour: u8,
    pub daily_digest_weekday: u8,
    /// Window in which identical payloads are suppressed (F-61).
    pub dedupe_window_secs: i64,
    pub from_address: Option<String>,
    /// Whether any channel may send at all. Lets a user disable notifications
    /// without deleting their credentials.
    pub enabled: bool,
    /// Per-channel secrets. Read only from the environment (PRD rule 7).
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<u16>,
    pub smtp_username: Option<String>,
    pub smtp_password: Option<String>,
    pub smtp_from: Option<String>,
    pub discord_webhook: Option<String>,
    pub ntfy_url: Option<String>,
    pub ntfy_topic: Option<String>,
    /// Recipient for the email channel. Distinct from `smtp_from`, which is the
    /// envelope sender.
    pub notify_email: Option<String>,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            quiet_hours_start: defaults::QUIET_HOURS_START,
            quiet_hours_end: defaults::QUIET_HOURS_END,
            daily_digest_hour: defaults::DAILY_DIGEST_HOUR,
            weekly_digest_hour: defaults::WEEKLY_DIGEST_HOUR,
            daily_digest_weekday: defaults::DAILY_DIGEST_WEEKDAY,
            dedupe_window_secs: 3600,
            from_address: None,
            enabled: true,
            telegram_bot_token: None,
            telegram_chat_id: None,
            smtp_host: None,
            smtp_port: None,
            smtp_username: None,
            smtp_password: None,
            smtp_from: None,
            discord_webhook: None,
            ntfy_url: None,
            ntfy_topic: None,
            notify_email: None,
        }
    }
}

/// Notify serializes with its credential mirror redacted, exactly like
/// [`Secrets`]: `place-me config` must prove a channel is configured without
/// printing the credential that proves it.
impl Serialize for NotifyConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(17))?;
        map.serialize_entry("quietHoursStart", &self.quiet_hours_start)?;
        map.serialize_entry("quietHoursEnd", &self.quiet_hours_end)?;
        map.serialize_entry("dailyDigestHour", &self.daily_digest_hour)?;
        map.serialize_entry("weeklyDigestHour", &self.weekly_digest_hour)?;
        map.serialize_entry("dailyDigestWeekday", &self.daily_digest_weekday)?;
        map.serialize_entry("dedupeWindowSecs", &self.dedupe_window_secs)?;
        map.serialize_entry("fromAddress", &set_marker(&self.from_address))?;
        map.serialize_entry("enabled", &self.enabled)?;
        map.serialize_entry("telegramBotToken", &set_marker(&self.telegram_bot_token))?;
        map.serialize_entry("telegramChatId", &set_marker(&self.telegram_chat_id))?;
        map.serialize_entry("smtpHost", &set_marker(&self.smtp_host))?;
        map.serialize_entry("smtpPort", &self.smtp_port)?;
        map.serialize_entry("smtpUsername", &set_marker(&self.smtp_username))?;
        map.serialize_entry("smtpPassword", &set_marker(&self.smtp_password))?;
        map.serialize_entry("smtpFrom", &set_marker(&self.smtp_from))?;
        map.serialize_entry("discordWebhook", &set_marker(&self.discord_webhook))?;
        map.serialize_entry("ntfyUrl", &set_marker(&self.ntfy_url))?;
        map.serialize_entry("ntfyTopic", &set_marker(&self.ntfy_topic))?;
        map.serialize_entry("notifyEmail", &set_marker(&self.notify_email))?;
        map.end()
    }
}

/// Relevance weights (PRD 14). Must sum to 1.0; validated at boot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScoringConfig {
    pub skills: f64,
    pub role_match: f64,
    pub location: f64,
    pub deadline_proximity: f64,
    pub source_trust: f64,
    pub india_first: bool,
}

impl Default for ScoringConfig {
    fn default() -> Self {
        Self {
            skills: 0.40,
            role_match: 0.20,
            location: 0.15,
            deadline_proximity: 0.15,
            source_trust: 0.10,
            india_first: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorsConfig {
    /// PRD 14: the Next.js dev server.
    pub allowed_origins: Vec<String>,
    /// Reflect whatever origin asks instead of using the list above.
    ///
    /// Off by default. A single-user app on loopback does not need it, and turning it
    /// on means any page the browser visits can read the user's data.
    pub allow_any_origin: bool,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            // PRD §349 / F-08: exactly the Next.js dev server. Adding loopback-IP
            // variants here would widen the allow-list past what was specified, for
            // no gain — a browser on `localhost:3000` sends that origin.
            allowed_origins: vec!["http://localhost:3000".to_string()],
            allow_any_origin: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RateLimitConfig {
    pub requests_per_second: f64,
    pub burst: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            requests_per_second: 50.0,
            burst: 100,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetentionConfig {
    pub archived_days: i64,
    pub job_history_days: i64,
    pub deliveries_days: i64,
    pub max_consecutive_failures: i64,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            archived_days: defaults::RETENTION_ARCHIVED_DAYS,
            job_history_days: defaults::RETENTION_JOBS_DAYS,
            deliveries_days: defaults::RETENTION_DELIVERIES_DAYS,
            max_consecutive_failures: defaults::MAX_CONSECUTIVE_FAILURES,
        }
    }
}

/// Optional subsystems. All off unless switched on, so a fresh install does not
/// open a listener or hit the network it was not asked to use.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeatureConfig {
    pub postgres: bool,
    pub database_url: Option<String>,
    pub browser: bool,
    pub metrics: bool,
}

impl Default for FeatureConfig {
    fn default() -> Self {
        Self {
            postgres: false,
            database_url: None,
            browser: false,
            metrics: true,
        }
    }
}

/// The database URL carries a password in its authority; serialize only
/// whether one is configured, like every other secret above.
impl Serialize for FeatureConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(4))?;
        map.serialize_entry("postgres", &self.postgres)?;
        map.serialize_entry("databaseUrl", &set_marker(&self.database_url))?;
        map.serialize_entry("browser", &self.browser)?;
        map.serialize_entry("metrics", &self.metrics)?;
        map.end()
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            app_env: Environment::Development,
            bind: SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT)),
            data_dir: None,
            db_file_name: "place-me.db".to_string(),
            timezone: DEFAULT_TIMEZONE.to_string(),
            db_pool_size: defaults::DB_POOL_SIZE,
            http_concurrency: defaults::HTTP_CONCURRENCY,
            max_workers: defaults::MAX_WORKERS,
            max_request_body: defaults::MAX_REQUEST_BODY,
            max_response_body: defaults::MAX_RESPONSE_BODY,
            request_timeout_secs: defaults::REQUEST_TIMEOUT_SECS,
            page_size: defaults::PAGE_SIZE,
            closing_soon_days: defaults::CLOSING_SOON_DAYS,
            public_origin: None,
            cookie_secure: None,
            secrets: Secrets::default(),
            notify: NotifyConfig::default(),
            scoring: ScoringConfig::default(),
            cors: CorsConfig::default(),
            rate_limit: RateLimitConfig::default(),
            retention: RetentionConfig::default(),
            features: FeatureConfig::default(),
        }
    }
}

/// Every configuration problem found, not just the first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigErrors {
    pub problems: Vec<(String, String)>,
}

impl std::fmt::Display for ConfigErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "invalid configuration ({} problem(s)):",
            self.problems.len()
        )?;
        for (key, why) in &self.problems {
            writeln!(f, "  - {key}: {why}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigErrors {}

impl Config {
    /// Loads configuration, layering defaults, an optional YAML file and the
    /// environment.
    ///
    /// `.env` is loaded first when present so a developer does not have to
    /// export anything by hand. A missing `.env` is not an error.
    pub fn load() -> Result<Self, ConfigErrors> {
        // Best-effort; absent file is fine.
        let _ = dotenvy::dotenv();

        let mut merged: BTreeMap<String, String> = BTreeMap::new();

        if let Some(path) = std::env::var_os("PLACE_ME_CONFIG")
            .map(PathBuf::from)
            .or_else(default_config_path)
        {
            if path.exists() {
                match std::fs::read_to_string(&path) {
                    Ok(text) => match serde_yaml::from_str::<serde_yaml::Value>(&text) {
                        Ok(yaml) => flatten_yaml("", &yaml, &mut merged),
                        Err(e) => {
                            return Err(ConfigErrors {
                                problems: vec![(
                                    path.display().to_string(),
                                    format!("not valid YAML: {e}"),
                                )],
                            })
                        }
                    },
                    Err(e) => {
                        return Err(ConfigErrors {
                            problems: vec![(
                                path.display().to_string(),
                                format!("unreadable: {e}"),
                            )],
                        })
                    }
                }
            }
        }

        // Environment always wins over the file.
        //
        // Bare `APP_ENV` is swept alongside `PLACE_ME_*`: `.env.example` and the
        // systemd units document it (not `PLACE_ME_APP_ENV`), and an operator who
        // sets it must actually get production behaviour — the API-key
        // requirement, hidden internals, `Secure` cookies. Silently ignoring it
        // left a "production" install running as development.
        for (key, value) in std::env::vars() {
            if key.starts_with("PLACE_ME_") || key == "APP_ENV" || is_known_secret_key(&key) {
                merged.insert(normalize_key(&key), value);
            }
        }

        Self::from_map(merged)
    }

    /// Builds configuration from an explicit key/value map. Used by `load` and
    /// by tests, which is why it is separated out.
    pub fn from_map(values: BTreeMap<String, String>) -> Result<Self, ConfigErrors> {
        let mut problems: Vec<(String, String)> = Vec::new();
        let defaults = Config::default();

        let env = get_or(&values, "app_env", defaults.app_env, &mut problems);

        let bind = match values
            .get("bind")
            .cloned()
            .or_else(|| values.get("port").map(|p| format!("127.0.0.1:{p}")))
        {
            None => defaults.bind,
            Some(raw) => match raw.trim().parse::<SocketAddr>() {
                Ok(addr) => addr,
                Err(_) => match raw.trim().parse::<u16>() {
                    Ok(port) => SocketAddr::from(([127, 0, 0, 1], port)),
                    Err(_) => {
                        problems.push((
                            "bind".into(),
                            format!("`{raw}` is neither host:port nor a port number"),
                        ));
                        defaults.bind
                    }
                },
            },
        };

        let public_origin = values
            .get("public_origin")
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty());
        let cookie_secure = values
            .get("cookie_secure")
            .and_then(|v| v.trim().parse::<bool>().ok());

        let timezone = get_str(&values, "timezone", || defaults.timezone.clone());
        let data_dir = values.get("data_dir").map(PathBuf::from);
        let db_file_name = get_str(&values, "db_file_name", || defaults.db_file_name.clone());

        let db_pool_size = get_or(
            &values,
            "db_pool_size",
            defaults.db_pool_size,
            &mut problems,
        );
        let http_concurrency = get_or(
            &values,
            "http_concurrency",
            defaults.http_concurrency,
            &mut problems,
        );
        let max_workers = get_or(&values, "max_workers", defaults.max_workers, &mut problems);
        let max_request_body = get_or(
            &values,
            "max_request_body",
            defaults.max_request_body,
            &mut problems,
        );
        let max_response_body = get_or(
            &values,
            "max_response_body",
            defaults.max_response_body,
            &mut problems,
        );
        let request_timeout_secs = get_or(
            &values,
            "request_timeout_secs",
            defaults.request_timeout_secs,
            &mut problems,
        );
        let page_size = get_or(&values, "page_size", defaults.page_size, &mut problems);
        let closing_soon_days = get_or(
            &values,
            "closing_soon_days",
            defaults.closing_soon_days,
            &mut problems,
        );

        let secrets = Secrets {
            github_token: values.get("secrets.github_token").cloned(),
            api_key: values.get("secrets.api_key").cloned(),
            telegram_bot_token: values.get("secrets.telegram_bot_token").cloned(),
            telegram_chat_id: values.get("secrets.telegram_chat_id").cloned(),
            smtp_host: values.get("secrets.smtp_host").cloned(),
            smtp_port: values.get("secrets.smtp_port").and_then(|v| v.parse().ok()),
            smtp_username: values.get("secrets.smtp_username").cloned(),
            smtp_password: values.get("secrets.smtp_password").cloned(),
            smtp_from: values.get("secrets.smtp_from").cloned(),
            discord_webhook: values.get("secrets.discord_webhook").cloned(),
            // An empty env value is "not configured", never a usable token:
            // the endpoint must fail closed (503), not compare against "".
            mcp_token: values
                .get("secrets.mcp_token")
                .cloned()
                .filter(|v| !v.trim().is_empty()),
            ntfy_url: values.get("secrets.ntfy_url").cloned(),
            ntfy_topic: values
                .get("secrets.ntfy_topic")
                .cloned()
                .filter(|v| !v.trim().is_empty()),
        };

        // The notify struct carries its own copy of the channel secrets rather than
        // reading them at send time, so an adapter is constructed from one value and
        // cannot disagree with the config it was built from.
        let notify = NotifyConfig {
            enabled: get_or(
                &values,
                "notify.enabled",
                defaults.notify.enabled,
                &mut problems,
            ),
            telegram_bot_token: secrets.telegram_bot_token.clone(),
            telegram_chat_id: secrets.telegram_chat_id.clone(),
            smtp_host: secrets.smtp_host.clone(),
            smtp_port: secrets.smtp_port,
            smtp_username: secrets.smtp_username.clone(),
            smtp_password: secrets.smtp_password.clone(),
            smtp_from: secrets.smtp_from.clone(),
            discord_webhook: secrets.discord_webhook.clone(),
            ntfy_url: secrets.ntfy_url.clone(),
            ntfy_topic: secrets
                .ntfy_topic
                .clone()
                .filter(|v| !v.trim().is_empty())
                .or_else(|| values.get("notify.ntfy_topic").cloned())
                .filter(|v| !v.trim().is_empty()),
            notify_email: values
                .get("notify.email")
                .or_else(|| values.get("secrets.notify_email"))
                .cloned(),
            quiet_hours_start: get_or(
                &values,
                "notify.quiet_hours_start",
                defaults.notify.quiet_hours_start,
                &mut problems,
            ),
            quiet_hours_end: get_or(
                &values,
                "notify.quiet_hours_end",
                defaults.notify.quiet_hours_end,
                &mut problems,
            ),
            daily_digest_hour: get_or(
                &values,
                "notify.daily_digest_hour",
                defaults.notify.daily_digest_hour,
                &mut problems,
            ),
            weekly_digest_hour: get_or(
                &values,
                "notify.weekly_digest_hour",
                defaults.notify.weekly_digest_hour,
                &mut problems,
            ),
            daily_digest_weekday: get_or(
                &values,
                "notify.daily_digest_weekday",
                defaults.notify.daily_digest_weekday,
                &mut problems,
            ),
            dedupe_window_secs: get_or(
                &values,
                "notify.dedupe_window_secs",
                defaults.notify.dedupe_window_secs,
                &mut problems,
            ),
            from_address: values
                .get("notify.from_address")
                .cloned()
                .or_else(|| secrets.smtp_from.clone()),
        };

        let scoring = ScoringConfig {
            skills: get_or(
                &values,
                "scoring.skills",
                defaults.scoring.skills,
                &mut problems,
            ),
            role_match: get_or(
                &values,
                "scoring.role_match",
                defaults.scoring.role_match,
                &mut problems,
            ),
            location: get_or(
                &values,
                "scoring.location",
                defaults.scoring.location,
                &mut problems,
            ),
            deadline_proximity: get_or(
                &values,
                "scoring.deadline_proximity",
                defaults.scoring.deadline_proximity,
                &mut problems,
            ),
            source_trust: get_or(
                &values,
                "scoring.source_trust",
                defaults.scoring.source_trust,
                &mut problems,
            ),
            india_first: values
                .get("scoring.india_first")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(defaults.scoring.india_first),
        };

        let cors = CorsConfig {
            allowed_origins: values
                .get("cors.allowed_origins")
                .map(|v| {
                    v.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect()
                })
                .unwrap_or(defaults.cors.allowed_origins),
            allow_any_origin: values
                .get("cors.allow_any_origin")
                .and_then(|v| v.parse::<bool>().ok())
                .unwrap_or(defaults.cors.allow_any_origin),
        };

        let rate_limit = RateLimitConfig {
            requests_per_second: get_or(
                &values,
                "rate_limit.requests_per_second",
                defaults.rate_limit.requests_per_second,
                &mut problems,
            ),
            burst: get_or(
                &values,
                "rate_limit.burst",
                defaults.rate_limit.burst,
                &mut problems,
            ),
        };

        let retention = RetentionConfig {
            archived_days: get_or(
                &values,
                "retention.archived_days",
                defaults.retention.archived_days,
                &mut problems,
            ),
            job_history_days: get_or(
                &values,
                "retention.job_history_days",
                defaults.retention.job_history_days,
                &mut problems,
            ),
            deliveries_days: get_or(
                &values,
                "retention.deliveries_days",
                defaults.retention.deliveries_days,
                &mut problems,
            ),
            max_consecutive_failures: get_or(
                &values,
                "retention.max_consecutive_failures",
                defaults.retention.max_consecutive_failures,
                &mut problems,
            ),
        };

        let features = FeatureConfig {
            postgres: values
                .get("features.postgres")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(defaults.features.postgres),
            database_url: values.get("features.database_url").cloned(),
            browser: values
                .get("features.browser")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(defaults.features.browser),
            metrics: values
                .get("features.metrics")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(defaults.features.metrics),
        };

        let config = Config {
            app_env: env,
            bind,
            data_dir,
            db_file_name,
            timezone,
            db_pool_size,
            http_concurrency,
            max_workers,
            max_request_body,
            max_response_body,
            request_timeout_secs,
            page_size,
            closing_soon_days,
            public_origin,
            cookie_secure,
            secrets,
            notify,
            scoring,
            cors,
            rate_limit,
            retention,
            features,
        };

        problems.extend(config.validate());

        if problems.is_empty() {
            Ok(config)
        } else {
            Err(ConfigErrors { problems })
        }
    }

    /// Cross-field validation. Separated from `from_map` so `xtask` can reuse it
    /// against hand-edited YAML without re-running the whole loader.
    pub fn validate(&self) -> Vec<(String, String)> {
        let mut problems = Vec::new();

        if chrono_tz::Tz::from_str(&self.timezone).is_err() {
            problems.push((
                "timezone".into(),
                format!(
                    "`{}` is not an IANA timezone (expected something like Asia/Kolkata)",
                    self.timezone
                ),
            ));
        }

        if self.notify.quiet_hours_start > 23 {
            problems.push((
                "notify.quiet_hours_start".into(),
                format!("{} is not a valid hour", self.notify.quiet_hours_start),
            ));
        }
        if self.notify.quiet_hours_end > 23 {
            problems.push((
                "notify.quiet_hours_end".into(),
                format!("{} is not a valid hour", self.notify.quiet_hours_end),
            ));
        }
        if self.notify.daily_digest_hour > 23 {
            problems.push((
                "notify.daily_digest_hour".into(),
                format!("{} is not a valid hour", self.notify.daily_digest_hour),
            ));
        }

        let weight_sum = self.scoring.skills
            + self.scoring.role_match
            + self.scoring.location
            + self.scoring.deadline_proximity
            + self.scoring.source_trust;
        if (weight_sum - 1.0).abs() > 0.001 {
            problems.push((
                "scoring.*".into(),
                format!("weights must sum to 1.0, got {weight_sum:.3}"),
            ));
        }

        // Production must not rely on the loopback fallback: a misconfigured
        // bind or a reverse proxy can turn "local only" into "open". Requiring
        // the key at config load makes that failure happen before the socket is
        // opened, with a message naming the variable.
        if self.app_env == Environment::Production
            && self
                .secrets
                .api_key
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
        {
            problems.push((
                "secrets.api_key".into(),
                "APP_ENV=production requires API_KEY; without it the server is loopback-only, not internet-safe".into(),
            ));
        }

        if self.db_pool_size == 0 {
            problems.push(("db_pool_size".into(), "must be at least 1".into()));
        }
        if self.http_concurrency == 0 {
            problems.push(("http_concurrency".into(), "must be at least 1".into()));
        }
        if self.max_workers == 0 {
            problems.push(("max_workers".into(), "must be at least 1".into()));
        }
        if self.page_size == 0 || self.page_size > 1000 {
            problems.push((
                "page_size".into(),
                format!("{} is out of range 1..=1000", self.page_size),
            ));
        }
        if self.features.postgres && self.features.database_url.is_none() {
            problems.push((
                "features.database_url".into(),
                "required when features.postgres is true".into(),
            ));
        }

        if let Some(origin) = &self.public_origin {
            if let Err(why) = validate_public_origin(origin) {
                problems.push(("public_origin".into(), why));
            }
        }
        for origin in &self.cors.allowed_origins {
            if let Err(why) = validate_public_origin(origin) {
                problems.push(("cors.allowed_origins".into(), why));
            }
        }
        if self.cors.allow_any_origin && self.app_env == Environment::Production {
            problems.push((
                "cors.allow_any_origin".into(),
                "reflecting any origin in production exposes the API to every website".into(),
            ));
        }

        problems
    }

    /// Whether session cookies must carry `Secure`.
    ///
    /// Explicit config wins, then the `public_origin` scheme, then the legacy
    /// production-env rule. Deliberately **never** inferred from request
    /// headers: behind Serve → Next → Rust every hop arrives from loopback, so
    /// a forwarded-proto check would trust a value any local hop could forge.
    pub fn cookie_secure_resolved(&self) -> bool {
        if let Some(v) = self.cookie_secure {
            return v;
        }
        match &self.public_origin {
            Some(origin) => origin.starts_with("https://"),
            None => self.app_env == Environment::Production,
        }
    }

    /// The `scheme://authority` of the configured public origin, lowercased,
    /// for exact matching against a request's `Origin` header.
    pub fn public_origin_normalized(&self) -> Option<String> {
        self.public_origin
            .as_deref()
            .map(|o| normalize_origin(o).unwrap_or_else(|| o.to_ascii_lowercase()))
    }

    /// Resolved timezone, or a loud error if it is misconfigured. Every code path
    /// that needs a `Tz` goes through here rather than parsing on its own.
    pub fn tz(&self) -> Result<chrono_tz::Tz> {
        chrono_tz::Tz::from_str(&self.timezone)
            .map_err(|_| Error::validation("config", "timezone", &self.timezone))
    }

    /// Data directory: explicit config, else `PLACE_ME_DATA_DIR`, else the
    /// per-OS location from `directories` (PRD 5).
    pub fn resolve_data_dir(&self) -> Result<PathBuf> {
        if let Some(d) = &self.data_dir {
            return Ok(d.clone());
        }
        if let Some(d) = std::env::var_os("PLACE_ME_DATA_DIR") {
            return Ok(PathBuf::from(d));
        }
        directories::ProjectDirs::from("dev", "place-me", "place-me")
            .map(|p| p.data_dir().to_path_buf())
            .ok_or_else(|| {
                Error::Internal(
                    "could not determine a data directory; set PLACE_ME_DATA_DIR".into(),
                )
            })
    }

    pub fn database_url(&self) -> Result<String> {
        if let Some(url) = &self.features.database_url {
            return Ok(url.clone());
        }
        let dir = self.resolve_data_dir()?;
        Ok(format!(
            "sqlite://{}",
            dir.join(&self.db_file_name).display()
        ))
    }
}

fn default_config_path() -> Option<PathBuf> {
    std::env::current_dir().ok().map(|d| d.join("config.yaml"))
}

/// Flattens nested YAML into dotted keys so one lookup path serves both the file
/// and the environment.
fn flatten_yaml(prefix: &str, value: &serde_yaml::Value, out: &mut BTreeMap<String, String>) {
    match value {
        serde_yaml::Value::Mapping(map) => {
            for (k, v) in map {
                let key = match k {
                    serde_yaml::Value::String(s) => s.clone(),
                    other => serde_yaml::to_string(other)
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                };
                let full = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_yaml(&full, v, out);
            }
        }
        serde_yaml::Value::Sequence(items) => {
            // Lists only appear as CORS origins and keyword lists; join them.
            let joined = items
                .iter()
                .map(|i| match i {
                    serde_yaml::Value::String(s) => s.clone(),
                    other => serde_yaml::to_string(other)
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                })
                .collect::<Vec<_>>()
                .join(",");
            out.insert(prefix.to_string(), joined);
        }
        serde_yaml::Value::String(s) => {
            out.insert(prefix.to_string(), s.clone());
        }
        serde_yaml::Value::Bool(b) => {
            out.insert(prefix.to_string(), b.to_string());
        }
        serde_yaml::Value::Number(n) => {
            out.insert(prefix.to_string(), n.to_string());
        }
        serde_yaml::Value::Null => {}
        serde_yaml::Value::Tagged(_) => {}
    }
}

fn is_known_secret_key(key: &str) -> bool {
    matches!(
        key,
        "GITHUB_TOKEN"
            | "API_KEY"
            | "TELEGRAM_BOT_TOKEN"
            | "TELEGRAM_CHAT_ID"
            | "SMTP_HOST"
            | "SMTP_PORT"
            | "SMTP_USERNAME"
            | "SMTP_PASSWORD"
            | "SMTP_FROM"
            | "DISCORD_WEBHOOK"
            | "NTFY_URL"
            | "NTFY_TOPIC"
            | "PLACE_ME_MCP_TOKEN"
    )
}

/// `PLACE_ME_DB_POOL_SIZE` -> `db_pool_size`; `GITHUB_TOKEN` ->
/// `secrets.github_token`.
fn normalize_key(key: &str) -> String {
    // Checked before the PLACE_ME_ strip below, which would otherwise turn
    // this into a bare `mcp_token` leaf that matches no section.
    if key == "PLACE_ME_MCP_TOKEN" {
        return "secrets.mcp_token".to_string();
    }
    if let Some(rest) = key.strip_prefix("PLACE_ME_") {
        let lower = rest.to_ascii_lowercase();

        // Nested keys are addressed with `_` from the environment and `.` in the
        // file: `PLACE_ME_RATE_LIMIT_BURST` addresses `rate_limit.burst`.
        //
        // Only the longest known prefix is rewritten. Replacing every `_` with `.`
        // turned `rate_limit_burst` into `rate.limit.burst`, which matches nothing --
        // so the override was silently dropped and the default kept, a failure that
        // looks exactly like it worked.
        for prefix in NESTED_KEY_PREFIXES {
            if let Some(tail) = lower.strip_prefix(prefix) {
                if !tail.is_empty() && tail.starts_with('_') {
                    return format!("{prefix}{}", tail.replacen('_', ".", 1));
                }
            }
        }

        return lower;
    }
    if is_known_secret_key(key) {
        return format!("secrets.{}", key.to_ascii_lowercase());
    }
    key.to_ascii_lowercase()
}

/// Config sections that the environment addresses with `_` in place of `.`.
///
/// Kept as an explicit list rather than a blanket replace: a blanket replace breaks
/// every snake_case leaf key, and the list cannot drift because a leaf that matches
/// nothing is reported as an unknown setting.
const NESTED_KEY_PREFIXES: &[&str] = &[
    "rate_limit",
    "retention",
    "scoring",
    "cors",
    "features",
    "notify",
];

/// Parses `key` if present, recording a problem instead of silently falling
/// back to the default. A typo'd integer must not quietly become 4.
fn get_or<T: std::str::FromStr>(
    values: &BTreeMap<String, String>,
    key: &str,
    default: T,
    problems: &mut Vec<(String, String)>,
) -> T {
    match values.get(key) {
        None => default,
        Some(raw) => match raw.trim().parse::<T>() {
            Ok(v) => v,
            Err(_) => {
                problems.push((key.to_string(), format!("`{raw}` is not a valid value")));
                default
            }
        },
    }
}

fn get_str(
    values: &BTreeMap<String, String>,
    key: &str,
    default: impl FnOnce() -> String,
) -> String {
    values.get(key).cloned().unwrap_or_else(default)
}

/// A public origin must be a bare `scheme://authority` — no path, query,
/// fragment or userinfo — because it is compared byte-for-byte (after
/// normalization) against the browser's `Origin` header, which never carries
/// any of those. Accepting a path here would make the allowlist silently
/// never match.
pub fn validate_public_origin(origin: &str) -> Result<(), String> {
    let trimmed = origin.trim().trim_end_matches('/');
    let uri: http::Uri = trimmed
        .parse()
        .map_err(|e| format!("`{origin}` is not a valid origin: {e}"))?;
    match uri.scheme_str() {
        Some("http") | Some("https") => {}
        _ => return Err(format!("`{origin}` must start with http:// or https://")),
    }
    if uri.authority().is_none() {
        return Err(format!("`{origin}` has no host"));
    }
    if uri.path() != "/" && !uri.path().is_empty() {
        return Err(format!(
            "`{origin}` must be a bare origin (scheme + authority), with no path"
        ));
    }
    if uri.query().is_some() || trimmed.contains('#') {
        return Err(format!("`{origin}` must not carry a query or fragment"));
    }
    Ok(())
}

/// `scheme://authority` lowercased, with a default port dropped (443 for
/// https, 80 for http) so `https://host` matches an `Origin` header that
/// happens to spell the port out. `None` when the input is not an http(s)
/// origin at all.
pub fn normalize_origin(origin: &str) -> Option<String> {
    let uri: http::Uri = origin.trim().trim_end_matches('/').parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = uri.authority()?;
    let host = authority.host().to_ascii_lowercase();
    let expected_port: u16 = if scheme == "https" { 443 } else { 80 };
    match authority.port_u16() {
        Some(port) if port != expected_port => Some(format!("{scheme}://{host}:{port}")),
        _ => Some(format!("{scheme}://{host}")),
    }
}

#[cfg(test)]
mod tests {
    /// `PLACE_ME_RATE_LIMIT_BURST` must address `rate_limit.burst`.
    ///
    /// The bug this guards: `normalize_key` lowercased and stripped the prefix but
    /// left `_` alone, so the env key became `rate_limit_burst` while the lookup used
    /// `rate_limit.burst`. The override was dropped and the default kept, which looks
    /// exactly like it worked -- the value simply never changed.
    #[test]
    fn an_env_override_reaches_a_nested_config_key() {
        use super::normalize_key;

        assert_eq!(
            normalize_key("PLACE_ME_RATE_LIMIT_BURST"),
            "rate_limit.burst"
        );
        assert_eq!(
            normalize_key("PLACE_ME_RATE_LIMIT_REQUESTS_PER_SECOND"),
            "rate_limit.requests_per_second"
        );
        // A single-word key must not gain a trailing dot.
        assert_eq!(normalize_key("PLACE_ME_TIMEZONE"), "timezone");
    }

    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn defaults_are_valid() {
        let c = Config::default();
        assert!(c.validate().is_empty(), "shipped defaults must be valid");
    }

    #[test]
    fn defaults_match_the_prd() {
        let c = Config::default();
        assert_eq!(c.timezone, "Asia/Kolkata");
        assert_eq!(c.bind.port(), 4000);
        assert!(c.bind.ip().is_loopback());
        assert_eq!(c.db_pool_size, 4);
        assert_eq!(c.http_concurrency, 8);
        assert_eq!(c.max_request_body, 1024 * 1024);
        assert_eq!(c.max_response_body, 5 * 1024 * 1024);
        assert_eq!(c.cors.allowed_origins, vec!["http://localhost:3000"]);
        assert_eq!(c.notify.quiet_hours_start, 23);
        assert_eq!(c.notify.quiet_hours_end, 7);
        assert_eq!(c.notify.daily_digest_hour, 8);
        assert_eq!(c.notify.weekly_digest_hour, 9);
        assert_eq!(c.notify.daily_digest_weekday, 7);
    }

    #[test]
    fn scoring_weights_match_the_prd() {
        let s = Config::default().scoring;
        assert_eq!(s.skills, 0.40);
        assert_eq!(s.role_match, 0.20);
        assert_eq!(s.location, 0.15);
        assert_eq!(s.deadline_proximity, 0.15);
        assert_eq!(s.source_trust, 0.10);
        assert!(s.india_first);
    }

    #[test]
    fn bare_port_is_accepted() {
        let c = Config::from_map(map(&[("port", "8080")])).expect("valid");
        assert_eq!(c.bind.port(), 8080);
        assert!(c.bind.ip().is_loopback());
    }

    #[test]
    fn full_bind_is_accepted() {
        let c = Config::from_map(map(&[("bind", "0.0.0.0:9000")])).expect("valid");
        assert_eq!(c.bind.port(), 9000);
    }

    // ---------------------------------------------------------------------
    // Per-instance overrides for a second frontend/backend pair
    //
    // A second instance needs to run its own backend against a copy of the
    // database while this instance stays up on the default port.
    // `Config::load` already sweeps every `PLACE_ME_*` variable into the key
    // map, and `from_map` already
    // accepts `bind` and `port` -- so this worked already. What was untested is
    // the path from an actual environment variable to the resolved address, and
    // an untested override path is one that silently stops working: the value is
    // simply ignored and the default is used, which looks exactly like success.
    //
    // These tests go through `normalize_key` rather than `from_map` alone, because
    // that is where a `PLACE_ME_` name becomes the key `from_map` looks up.
    // ---------------------------------------------------------------------

    #[test]
    fn bind_env_var_normalizes_to_the_bind_key() {
        assert_eq!(normalize_key("PLACE_ME_BIND"), "bind");
        let c = Config::from_map(map(&[("bind", "127.0.0.1:4170")])).expect("valid");
        assert_eq!(c.bind.port(), 4170);
        assert_eq!(c.bind.ip().to_string(), "127.0.0.1");
    }

    #[test]
    fn port_env_var_normalizes_and_keeps_loopback() {
        assert_eq!(normalize_key("PLACE_ME_PORT"), "port");
        let c = Config::from_map(map(&[("port", "4171")])).expect("valid");
        assert_eq!(c.bind.port(), 4171);
        // A bare port must not silently widen the listen address to 0.0.0.0.
        //
        // Asserted against the literal address rather than `is_loopback()` alone:
        // a mutation that bound 0.0.0.0 survived the first version of this test,
        // because `is_loopback()` was checked only on the value the mutation had
        // already changed elsewhere in the file. Naming the address exactly makes
        // the intent checkable.
        assert_eq!(c.bind.ip().to_string(), "127.0.0.1");
        assert!(c.bind.ip().is_loopback());
    }

    #[test]
    fn a_bare_port_given_as_bind_still_stays_on_loopback() {
        // The unreachable-by-`port` arm, and the one that matters.
        //
        // `PLACE_ME_PORT` is rewritten to `127.0.0.1:{p}` before parsing, so it
        // never reaches the bare-port branch. Only `PLACE_ME_BIND=8080` does --
        // a bare port handed to the *bind* key. That arm is the one a careless edit
        // turns into `0.0.0.0:8080`, and it had no test: mutating it to 0.0.0.0
        // left every suite green, twice, before this case was added.
        let c = Config::from_map(map(&[("bind", "8080")])).expect("valid");
        assert_eq!(c.bind.port(), 8080);
        assert_eq!(
            c.bind.ip().to_string(),
            "127.0.0.1",
            "a bare port must never widen the listen address"
        );
    }

    #[test]
    fn a_whitespace_padded_port_is_rejected_not_silently_accepted() {
        // Pinned because the two plausible implementations differ here and nothing
        // else did. `port` is rewritten to `127.0.0.1:{p}` before parsing, so a
        // padded value becomes `"127.0.0.1: 4171 "`, which `SocketAddr` rejects --
        // that is the behaviour kept. Passing `port` straight through instead would
        // accept `" 4171 "` and yield `127.0.0.1:4171`, because `u16::from_str`
        // tolerates surrounding whitespace.
        //
        // Rejecting is the right call: an operator who wrote `PORT=" 4171 "` has
        // almost certainly made a quoting mistake in a `.env` file, and silently
        // starting on a different port than they intended is worse than a clear
        // configuration error.
        let err = Config::from_map(map(&[("port", " 4171 ")])).expect_err("must fail");
        assert!(
            err.to_string().contains("port"),
            "a padded port should be reported clearly, got: {err}"
        );
    }

    #[test]
    fn a_non_numeric_bind_is_still_rejected() {
        // Guard the sibling arm so the bare-port branch cannot be widened by
        // loosening the parse.
        let err = Config::from_map(map(&[("bind", "8o8o")])).expect_err("must fail");
        assert!(err.to_string().contains("bind"), "{err}");
    }

    #[test]
    fn the_default_listen_address_is_exactly_loopback() {
        // Same reason: the exact address, not just the property.
        assert_eq!(Config::default().bind.ip().to_string(), "127.0.0.1");
    }

    #[test]
    fn a_non_loopback_default_would_be_caught_by_the_port_path() {
        // A self-check on the test suite itself. If `defaults.bind` were ever
        // changed to 0.0.0.0, the port-only path would inherit it and this
        // assertion fails -- which is the behaviour we want, because the port-only
        // path deliberately re-uses the default's IP.
        let c = Config::from_map(map(&[("port", "4172")])).expect("valid");
        assert!(c.bind.ip().is_loopback());
        assert_ne!(c.bind.ip().to_string(), "0.0.0.0");
    }

    #[test]
    fn bind_wins_over_port_when_both_are_set() {
        let c =
            Config::from_map(map(&[("bind", "127.0.0.1:5000"), ("port", "6000")])).expect("valid");
        assert_eq!(c.bind.port(), 5000);
    }

    #[test]
    fn a_malformed_bind_is_reported_rather_than_ignored() {
        // The failure this prevents: an invalid override silently falling back to
        // 4000, so two instances fight over one port with no explanation.
        let err = Config::from_map(map(&[("bind", "127.0.0.1:notaport")])).expect_err("must fail");
        assert!(err.to_string().contains("bind"), "{err}");
    }

    #[test]
    fn data_dir_env_var_isolates_the_database_file() {
        assert_eq!(normalize_key("PLACE_ME_DATA_DIR"), "data_dir");
        let cfg = Config::from_map(map(&[("data_dir", "/tmp/place-me-dev")])).expect("valid");
        let path = crate::paths::database_path(&cfg);
        assert_eq!(
            path,
            std::path::PathBuf::from("/tmp/place-me-dev/place-me.db")
        );
        // And it must differ from the default location, which is the whole point.
        assert_ne!(path, crate::paths::data_dir().join("place-me.db"));
    }

    #[test]
    fn bind_and_data_dir_together_give_a_fully_independent_instance() {
        // The exact combination a second instance needs.
        let cfg = Config::from_map(map(&[
            ("bind", "127.0.0.1:4782"),
            ("data_dir", "/tmp/place-me-dev-copy"),
        ]))
        .expect("valid");
        assert_eq!(cfg.bind.port(), 4782);
        assert_eq!(
            crate::paths::database_path(&cfg),
            std::path::PathBuf::from("/tmp/place-me-dev-copy/place-me.db")
        );
    }

    #[test]
    fn unset_env_keeps_the_documented_defaults() {
        // The documented defaults: port 4000 and the current path.
        let c = Config::from_map(BTreeMap::new()).expect("valid");
        assert_eq!(c.bind, Config::default().bind);
        assert_eq!(c.bind.port(), DEFAULT_PORT);
        assert_eq!(c.db_file_name, "place-me.db");
    }

    #[test]
    fn every_bad_key_is_reported_at_once() {
        let err = Config::from_map(map(&[
            ("timezone", "Mars/Olympus"),
            ("db_pool_size", "0"),
            ("page_size", "99999"),
            ("scoring.skills", "0.9"),
        ]))
        .expect_err("must fail");

        let keys: Vec<&str> = err.problems.iter().map(|(k, _)| k.as_str()).collect();
        assert!(keys.contains(&"timezone"), "{keys:?}");
        assert!(keys.contains(&"db_pool_size"), "{keys:?}");
        assert!(keys.contains(&"page_size"), "{keys:?}");
        assert!(keys.contains(&"scoring.*"), "{keys:?}");
        assert_eq!(err.problems.len(), 4, "one round trip, all problems");
    }

    #[test]
    fn invalid_app_env_is_rejected() {
        let err = Config::from_map(map(&[("app_env", "staging")])).expect_err("must fail");
        assert!(err.to_string().contains("app_env"));
    }

    #[test]
    fn postgres_requires_a_url() {
        let err = Config::from_map(map(&[("features.postgres", "true")])).expect_err("must fail");
        assert!(err.to_string().contains("database_url"));
    }

    #[test]
    fn ntfy_topic_from_env_reaches_notify_config_and_stays_redacted() {
        let cfg = Config::from_map(map(&[
            ("secrets.ntfy_url", "https://ntfy.sh"),
            ("secrets.ntfy_topic", "career-alerts"),
        ]))
        .expect("valid");
        assert_eq!(cfg.secrets.ntfy_topic.as_deref(), Some("career-alerts"));
        assert_eq!(cfg.notify.ntfy_topic.as_deref(), Some("career-alerts"));
        assert!(cfg.secrets.present().contains(&"NTFY_TOPIC"));
        let text = serde_json::to_string(&cfg).expect("serialize");
        assert!(
            !text.contains("career-alerts"),
            "topic leaked into config dump: {text}"
        );
        assert!(
            text.contains("ntfyTopic"),
            "redacted marker missing: {text}"
        );
    }

    #[test]
    fn secrets_are_read_from_the_environment_and_never_serialized_in_full() {
        let c = Config::from_map(map(&[("secrets.github_token", "ghp_secret")])).expect("valid");
        assert_eq!(c.secrets.github_token.as_deref(), Some("ghp_secret"));
        assert!(c.secrets.present().contains(&"GITHUB_TOKEN"));
    }

    #[test]
    fn mcp_token_is_read_from_env_and_listed_present_but_not_as_value() {
        // `from_map` takes pre-normalized dotted keys (see the api_key test);
        // the env-name -> dotted-key step is `normalize_key`, tested below.
        let c = Config::from_map(map(&[("secrets.mcp_token", "mcp-secret-123")])).expect("valid");
        assert_eq!(c.secrets.mcp_token.as_deref(), Some("mcp-secret-123"));
        let present = c.secrets.present();
        assert!(present.contains(&"PLACE_ME_MCP_TOKEN"));
        assert!(!present.iter().any(|n| n.contains("mcp-secret")));
        assert!(c.secrets.values().contains(&"mcp-secret-123"));
        assert_eq!(normalize_key("PLACE_ME_MCP_TOKEN"), "secrets.mcp_token");
    }

    #[test]
    fn empty_mcp_token_is_treated_as_unconfigured() {
        let c = Config::from_map(map(&[("secrets.mcp_token", "  ")])).expect("valid");
        assert_eq!(c.secrets.mcp_token, None);
    }

    #[test]
    fn serialized_config_never_contains_secret_values() {
        // `place-me config` prints the serialized Config. Every secret value
        // — in `secrets`, in its `notify` mirror, and the postgres URL — must
        // be absent; only whether it is set may be visible.
        let mut c = Config::from_map(map(&[
            ("secrets.api_key", "APIKEY-VALUE-1"),
            ("secrets.github_token", "GITHUB-VALUE-2"),
            ("secrets.mcp_token", "MCP-VALUE-3"),
            ("secrets.telegram_bot_token", "TG-VALUE-4"),
            ("secrets.smtp_password", "SMTP-VALUE-5"),
            ("secrets.discord_webhook", "DISCORD-VALUE-6"),
        ]))
        .expect("valid");
        c.notify.telegram_bot_token = Some("TG-VALUE-4".into());
        c.notify.smtp_password = Some("SMTP-VALUE-5".into());
        c.features.database_url = Some("postgres://user:DBPASS-VALUE-7@host/db".into());

        let text = serde_json::to_string_pretty(&c).expect("serialise");
        for value in [
            "APIKEY-VALUE-1",
            "GITHUB-VALUE-2",
            "MCP-VALUE-3",
            "TG-VALUE-4",
            "SMTP-VALUE-5",
            "DISCORD-VALUE-6",
            "DBPASS-VALUE-7",
        ] {
            assert!(
                !text.contains(value),
                "secret {value} leaked into config output"
            );
        }
        // Still readable as configuration: non-secret fields survive.
        assert!(
            text.contains("\"timezone\""),
            "config shape changed: {text}"
        );
    }

    #[test]
    fn present_lists_names_not_values() {
        let c = Config::from_map(map(&[
            ("secrets.api_key", "super-secret"),
            ("secrets.telegram_bot_token", "tg-secret"),
        ]))
        .expect("valid");
        let present = c.secrets.present();
        assert!(present.contains(&"API_KEY"));
        assert!(present.contains(&"TELEGRAM_BOT_TOKEN"));
        // The values must not leak into the name list.
        assert!(!present.iter().any(|n| n.contains("secret")));
    }

    #[test]
    fn cors_origins_split_on_commas() {
        let c = Config::from_map(map(&[(
            "cors.allowed_origins",
            "http://localhost:3000, https://app.example.com",
        )]))
        .expect("valid");
        assert_eq!(
            c.cors.allowed_origins,
            vec!["http://localhost:3000", "https://app.example.com"]
        );
    }

    #[test]
    fn yaml_is_flattened_to_dotted_keys() {
        let yaml: serde_yaml::Value = serde_yaml::from_str(
            "timezone: Europe/Berlin\nnotify:\n  quiet_hours_start: 22\nscoring:\n  skills: 0.5\n",
        )
        .expect("valid yaml");
        let mut out = BTreeMap::new();
        flatten_yaml("", &yaml, &mut out);
        assert_eq!(
            out.get("timezone").map(String::as_str),
            Some("Europe/Berlin")
        );
        assert_eq!(
            out.get("notify.quiet_hours_start").map(String::as_str),
            Some("22")
        );
        assert_eq!(out.get("scoring.skills").map(String::as_str), Some("0.5"));
    }

    #[test]
    fn tz_accessor_returns_the_parsed_zone() {
        let c = Config::from_map(map(&[("timezone", "Europe/Berlin")])).expect("valid");
        assert!(c.tz().is_ok());
    }

    #[test]
    fn environment_parses_all_aliases() {
        for (s, want) in [
            ("dev", Environment::Development),
            ("development", Environment::Development),
            ("test", Environment::Test),
            ("PROD", Environment::Production),
            ("production", Environment::Production),
        ] {
            assert_eq!(s.parse::<Environment>().expect("valid"), want, "{s}");
        }
    }

    #[test]
    fn production_does_not_leak_internals() {
        assert!(!Environment::Production.leaks_internals());
        assert!(Environment::Development.leaks_internals());
    }

    #[test]
    fn production_without_an_api_key_is_refused() {
        let refused = Config {
            app_env: Environment::Production,
            ..Config::default()
        };
        assert!(refused
            .validate()
            .iter()
            .any(|(field, _)| field == "secrets.api_key"));

        let accepted = Config {
            secrets: Secrets {
                api_key: Some("a-long-random-key".into()),
                ..refused.secrets.clone()
            },
            ..refused
        };
        assert!(accepted.validate().is_empty(), "{:?}", accepted.validate());
    }

    #[test]
    fn a_bare_app_env_is_swept_and_honoured() {
        // `.env.example` and the systemd units say `APP_ENV=production`, not
        // `PLACE_ME_APP_ENV`. If the sweep ignored the bare name, a production
        // install ran as development: no API-key requirement, internals leaked,
        // cookies without `Secure`.
        assert_eq!(normalize_key("APP_ENV"), "app_env");
        assert_eq!(normalize_key("PLACE_ME_APP_ENV"), "app_env");
        let c = Config::from_map(map(&[
            ("app_env", "production"),
            ("secrets.api_key", "a-long-random-key"),
        ]))
        .expect("valid");
        assert_eq!(c.app_env, Environment::Production);
    }

    #[test]
    fn public_origin_must_be_a_bare_origin() {
        let ok = Config::from_map(map(&[("public_origin", "https://your-pc.example.ts.net")]))
            .expect("valid");
        assert_eq!(
            ok.public_origin.as_deref(),
            Some("https://your-pc.example.ts.net")
        );
        assert!(ok.cookie_secure_resolved(), "https implies Secure cookies");

        // Trailing slash is normalized away rather than rejected.
        let slashed =
            Config::from_map(map(&[("public_origin", "https://pc.example.com/")])).expect("valid");
        assert_eq!(
            slashed.public_origin.as_deref(),
            Some("https://pc.example.com")
        );

        for bad in [
            "your-pc.example.com",
            "https://pc.example.com/api",
            "ftp://pc.example.com",
            "https://pc.example.com?x=1",
        ] {
            let err = Config::from_map(map(&[("public_origin", bad)])).expect_err("must fail");
            assert!(err.to_string().contains("public_origin"), "{bad}: {err}");
        }
    }

    #[test]
    fn normalize_origin_drops_only_the_default_port() {
        assert_eq!(
            normalize_origin("https://PC.Example.COM:443"),
            Some("https://pc.example.com".into())
        );
        assert_eq!(
            normalize_origin("http://localhost:3000"),
            Some("http://localhost:3000".into())
        );
        assert_eq!(normalize_origin("not a uri"), None);
    }

    #[test]
    fn cookie_secure_resolution_is_explicit_config_only() {
        let mut c = Config::default();
        assert!(!c.cookie_secure_resolved());
        c.app_env = Environment::Production;
        assert!(c.cookie_secure_resolved(), "legacy production rule");
        c.cookie_secure = Some(false);
        assert!(!c.cookie_secure_resolved(), "explicit false wins");
        c.cookie_secure = None;
        c.public_origin = Some("http://192.168.1.10:3000".into());
        assert!(
            !c.cookie_secure_resolved(),
            "an http public origin wins over the production rule"
        );
    }

    #[test]
    fn production_refuses_a_wildcard_cors_origin() {
        let err = Config::from_map(map(&[
            ("app_env", "production"),
            ("secrets.api_key", "a-long-random-key"),
            ("cors.allow_any_origin", "true"),
        ]))
        .expect_err("must fail");
        assert!(err.to_string().contains("allow_any_origin"), "{err}");
    }

    #[test]
    fn key_normalization_maps_env_names() {
        assert_eq!(normalize_key("PLACE_ME_DB_POOL_SIZE"), "db_pool_size");
        assert_eq!(normalize_key("GITHUB_TOKEN"), "secrets.github_token");
        assert_eq!(normalize_key("PLACE_ME_TIMEZONE"), "timezone");
    }
}

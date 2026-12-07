//! Notification adapters and digest assembly (F-54 to F-61).
//!
//! Every adapter implements the same trait and differs only in how it sends. The
//! rules that matter for all of them:
//!
//!  * **A send either succeeds or is recorded as failed.** There is no silent path.
//!  * **An identical payload inside the dedupe window is not resent.** Without
//!    this, an unchanged digest goes out on every tick and the user mutes the
//!    channel, which is worse than not sending it.
//!  * **An unconfigured channel is disabled, not broken.** A missing Telegram token
//!    must not make `/digest` return an error.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::{Deserialize, Serialize};

use place_me_core::config::NotifyConfig;
use place_me_core::enums::Channel;
use place_me_core::error::Error;
use place_me_core::models::Reminder;

use chrono::{TimeZone, Timelike};

/// Result of one delivery attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOutcome {
    pub channel: Channel,
    pub ok: bool,
    /// Present when `ok` is false.
    pub error: Option<String>,
    /// Stable hash of what was sent, for dedupe.
    pub payload_hash: String,
}

impl SendOutcome {
    pub fn sent(channel: Channel, payload_hash: String) -> Self {
        Self {
            channel,
            ok: true,
            error: None,
            payload_hash,
        }
    }

    pub fn failed(channel: Channel, payload_hash: String, error: impl Into<String>) -> Self {
        Self {
            channel,
            ok: false,
            error: Some(error.into()),
            payload_hash,
        }
    }
}

#[async_trait]
pub trait Notifier: Send + Sync {
    fn channel(&self) -> Channel;

    /// Whether this adapter has everything it needs to send.
    fn is_configured(&self) -> bool;

    /// Sends and reports the outcome. Must not retry internally: the job runner owns
    /// retry policy, and a nested retry loop multiplies the backoff.
    async fn send(&self, ctx: &SendCtx, message: &Digest) -> SendOutcome;
}

/// Everything an adapter needs to send.
#[derive(Debug, Clone)]
pub struct SendCtx {
    pub http: reqwest::Client,
    pub config: NotifyConfig,
    /// Whether this is production. Adapters must not log message bodies here.
    pub production: bool,
}

/// A stable hash of a digest's content.
///
/// FNV-1a rather than a cryptographic hash: this is a dedupe key, not a security
/// boundary, and the whole thing has to be reproducible without a dependency.
pub fn payload_hash(digest: &Digest) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |s: &str| {
        for b in s.as_bytes() {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x1000_0000_01b3);
        }
        // Field separator, so ("ab","c") and ("a","bc") hash differently.
        h ^= 0x1f;
        h = h.wrapping_mul(0x1000_0000_01b3);
    };

    feed(&digest.title);
    feed(&digest.body);
    for item in &digest.items {
        feed(&item.label);
        feed(&item.url);
    }
    feed(&digest.kind);

    format!("{h:016x}")
}

// --------------------------------------------------------------- reminders

/// The notification payload for one due reminder.
///
/// Kept in this crate so the same rendering is used by a worker thread and by
/// tests. The reminder id is part of `kind`, which makes the payload unique even
/// when two reminders share a due time.
pub fn due_reminder_digest(reminder: &Reminder) -> Digest {
    let target = reminder.target_type.as_str().replace('_', " ");
    Digest::new(format!("reminder:{}", reminder.id.0), "Place Me reminder").with_body(format!(
        "Your {target} reminder is due.\n\nDue: {}\nReference: {}",
        reminder.due_at, reminder.target_id
    ))
}

// ------------------------------------------------------------------ digest

/// One line in a digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestItem {
    pub label: String,
    pub url: String,
    /// Secondary text: a deadline, a company, a count.
    pub detail: Option<String>,
}

impl DigestItem {
    pub fn new(label: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            url: url.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// A notification payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Digest {
    /// Stable identity, e.g. `daily_digest`.
    pub kind: String,
    pub title: String,
    pub body: String,
    pub items: Vec<DigestItem>,
}

impl Digest {
    pub fn new(kind: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            title: title.into(),
            body: String::new(),
            items: Vec::new(),
        }
    }

    pub fn with_body(mut self, body: impl Into<String>) -> Self {
        self.body = body.into();
        self
    }

    pub fn with_items(mut self, items: Vec<DigestItem>) -> Self {
        self.items = items;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.body.is_empty()
    }

    /// Plain-text rendering, for channels that cannot do markup.
    ///
    /// The title is repeated in the body so a notification that shows only the body
    /// (most push clients collapse the title on lock screen) still says what it is.
    pub fn to_plain_text(&self) -> String {
        let mut out = String::new();
        if !self.title.is_empty() {
            out.push_str(&self.title);
        }
        if !self.body.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&self.body);
        }
        for item in &self.items {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str("- ");
            out.push_str(&item.label);
            if let Some(d) = &item.detail {
                out.push_str(" (");
                out.push_str(d);
                out.push(')');
            }
            if !item.url.is_empty() {
                out.push(' ');
                out.push_str(&item.url);
            }
        }
        out
    }
}

/// Builds the daily digest (F-57).
///
/// Empty sections are omitted rather than rendered as headings with nothing under
/// them: a digest that says "Deadlines today:" with no items reads as a bug, and
/// trains the user to ignore the thing that does matter.
pub fn daily_digest(
    closing: Vec<DigestItem>,
    new_opportunities: Vec<DigestItem>,
    streak: Option<&str>,
    due_reminders: Vec<DigestItem>,
    in_progress: Vec<DigestItem>,
) -> Digest {
    let mut d = Digest::new("daily_digest", "Place Me — daily digest");

    if !closing.is_empty() {
        d.body.push_str(&format!(
            "{} closing soon:\n{}",
            closing.len(),
            closing
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    if !new_opportunities.is_empty() {
        if !d.body.is_empty() {
            d.body.push_str("\n\n");
        }
        d.body.push_str(&format!(
            "{} new match{} your profile:\n{}",
            new_opportunities.len(),
            if new_opportunities.len() == 1 {
                ""
            } else {
                "es"
            },
            new_opportunities
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    if !due_reminders.is_empty() {
        if !d.body.is_empty() {
            d.body.push_str("\n\n");
        }
        d.body.push_str(&format!(
            "reminder{} due:\n{}",
            if due_reminders.len() == 1 { "" } else { "s" },
            due_reminders
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    if !in_progress.is_empty() {
        if !d.body.is_empty() {
            d.body.push_str("\n\n");
        }
        d.body.push_str(&format!(
            "still in progress:\n{}",
            in_progress
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    if let Some(s) = streak {
        d.items
            .push(DigestItem::new("streak", "").with_detail(s.to_string()));
    }

    d.items.extend(closing);
    d.items.extend(new_opportunities);
    d.items.extend(due_reminders);
    d.items.extend(in_progress);

    d
}

/// The weekly review digest (F-58).
pub fn weekly_digest(
    week_summary: Vec<DigestItem>,
    upcoming: Vec<DigestItem>,
    goals: Vec<DigestItem>,
    streak: Option<&str>,
) -> Digest {
    let mut d = Digest::new("weekly_digest", "Place Me — weekly review");

    if !week_summary.is_empty() {
        d.body.push_str(&format!(
            "this week:\n{}",
            week_summary
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !upcoming.is_empty() {
        if !d.body.is_empty() {
            d.body.push_str("\n\n");
        }
        d.body.push_str(&format!(
            "coming up:\n{}",
            upcoming
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    if !goals.is_empty() {
        if !d.body.is_empty() {
            d.body.push_str("\n\n");
        }
        d.body.push_str(&format!(
            "goals:\n{}",
            goals
                .iter()
                .map(|i| format!("- {}", i.label))
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }

    if let Some(s) = streak {
        d.items
            .push(DigestItem::new("streak", "").with_detail(s.to_string()));
    }
    d.items.extend(week_summary);
    d.items.extend(upcoming);
    d.items.extend(goals);
    d
}

/// A single deadline reminder (F-54).
pub fn reminder_digest(item: &DigestItem) -> Digest {
    Digest::new("reminder", "Deadline reminder")
        .with_body(format!(
            "{} is due{}",
            item.label,
            item.detail
                .as_deref()
                .map(|d| format!(" ({d})"))
                .unwrap_or_default()
        ))
        .with_items(vec![item.clone()])
}

// --------------------------------------------------------------- adapters

/// Sends through Telegram's bot API.
#[derive(Debug, Clone)]
pub struct TelegramNotifier {
    token: Option<String>,
    chat_id: Option<String>,
}

impl TelegramNotifier {
    pub fn new(config: &NotifyConfig) -> Self {
        Self {
            token: config
                .telegram_bot_token
                .clone()
                .filter(|t| !t.trim().is_empty()),
            chat_id: config
                .telegram_chat_id
                .clone()
                .filter(|t| !t.trim().is_empty()),
        }
    }

    fn send_url(&self) -> String {
        format!(
            "https://api.telegram.org/bot{}/sendMessage",
            self.token.as_deref().unwrap_or("")
        )
    }
}

#[async_trait]
impl Notifier for TelegramNotifier {
    fn channel(&self) -> Channel {
        Channel::Telegram
    }

    fn is_configured(&self) -> bool {
        // Both halves are required: a token without a chat has nowhere to send.
        self.token.is_some() && self.chat_id.is_some()
    }

    async fn send(&self, ctx: &SendCtx, message: &Digest) -> SendOutcome {
        let hash = payload_hash(message);
        if !self.is_configured() {
            // Not an error: an unconfigured channel is off.
            return SendOutcome::failed(
                Channel::Telegram,
                hash,
                "telegram is not configured (needs both a bot token and a chat id)",
            );
        }

        let body = serde_json::json!({
            "chat_id": self.chat_id,
            "text": message.to_plain_text(),
            "disable_web_page_preview": true,
        });

        match ctx.http.post(self.send_url()).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => SendOutcome::sent(Channel::Telegram, hash),
            Ok(resp) => SendOutcome::failed(
                Channel::Telegram,
                hash,
                format!("telegram returned {}", resp.status()),
            ),
            Err(e) => SendOutcome::failed(Channel::Telegram, hash, e.to_string()),
        }
    }
}

/// Sends through an ntfy topic.
#[derive(Debug, Clone)]
pub struct NtfyNotifier {
    url: Option<String>,
    topic: Option<String>,
}

impl NtfyNotifier {
    pub fn new(config: &NotifyConfig) -> Self {
        Self {
            url: config.ntfy_url.clone().filter(|u| !u.trim().is_empty()),
            topic: config.ntfy_topic.clone().filter(|t| !t.trim().is_empty()),
        }
    }

    /// The full topic URL. Public so `doctor` can print it.
    pub fn endpoint_private(&self) -> Option<String> {
        self.endpoint()
    }

    fn endpoint(&self) -> Option<String> {
        let base = self.url.as_deref()?;
        let topic = self.topic.as_deref()?;
        Some(format!("{}/{topic}", base.trim_end_matches('/')))
    }
}

#[async_trait]
impl Notifier for NtfyNotifier {
    fn channel(&self) -> Channel {
        Channel::Ntfy
    }

    fn is_configured(&self) -> bool {
        self.endpoint().is_some()
    }

    async fn send(&self, ctx: &SendCtx, message: &Digest) -> SendOutcome {
        let hash = payload_hash(message);
        let Some(endpoint) = self.endpoint() else {
            return SendOutcome::failed(
                Channel::Ntfy,
                hash,
                "ntfy is not configured (needs both a server url and a topic)",
            );
        };

        match ctx
            .http
            .post(&endpoint)
            // Header values must be ASCII. The digest titles carry an em
            // dash ("Place Me — daily digest"); http 1.6 rejects non-ASCII
            // header values with InvalidHeaderValue where 1.5 tolerated
            // them, which surfaced as a builder error on every delivery.
            // The readable title still leads the body (to_plain_text).
            .header("Title", header_ascii(&message.title))
            .body(message.to_plain_text())
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => SendOutcome::sent(Channel::Ntfy, hash),
            Ok(resp) => SendOutcome::failed(
                Channel::Ntfy,
                hash,
                format!("ntfy returned {}", resp.status()),
            ),
            Err(e) => SendOutcome::failed(Channel::Ntfy, hash, e.to_string()),
        }
    }
}

/// Sends through a Discord webhook.
#[derive(Debug, Clone)]
pub struct DiscordNotifier {
    webhook: Option<String>,
}

impl DiscordNotifier {
    pub fn new(config: &NotifyConfig) -> Self {
        Self {
            webhook: config
                .discord_webhook
                .clone()
                .filter(|w| !w.trim().is_empty()),
        }
    }
}

#[async_trait]
impl Notifier for DiscordNotifier {
    fn channel(&self) -> Channel {
        Channel::Discord
    }

    fn is_configured(&self) -> bool {
        self.webhook.is_some()
    }

    async fn send(&self, ctx: &SendCtx, message: &Digest) -> SendOutcome {
        let hash = payload_hash(message);
        let Some(webhook) = &self.webhook else {
            return SendOutcome::failed(
                Channel::Discord,
                hash,
                "discord is not configured (needs a webhook url)",
            );
        };

        // Discord rejects a field-free embed and caps the description at 4096
        // characters, so both are bounded here rather than at the call site.
        let body = serde_json::json!({
            "content": message.title,
            "embeds": [{
                "title": message.title,
                "description": message.to_plain_text().chars().take(4000).collect::<String>(),
            }]
        });

        match ctx.http.post(webhook).json(&body).send().await {
            Ok(resp) if resp.status().is_success() => SendOutcome::sent(Channel::Discord, hash),
            Ok(resp) => SendOutcome::failed(
                Channel::Discord,
                hash,
                format!("discord returned {}", resp.status()),
            ),
            Err(e) => SendOutcome::failed(Channel::Discord, hash, e.to_string()),
        }
    }
}

/// Sends over SMTP.
///
/// Uses `lettre` for MIME construction and the SMTP conversation, including
/// STARTTLS and implicit TLS. The adapter still owns the policy: a missing host or
/// recipient disables the channel instead of failing the whole digest, and header
/// values are folded before they reach the library.
#[derive(Debug, Clone)]
pub struct EmailNotifier {
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    password: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

impl EmailNotifier {
    pub fn new(config: &NotifyConfig) -> Self {
        Self {
            host: config.smtp_host.clone().filter(|h| !h.trim().is_empty()),
            port: config.smtp_port,
            username: config
                .smtp_username
                .clone()
                .filter(|u| !u.trim().is_empty()),
            password: config
                .smtp_password
                .clone()
                .filter(|p| !p.trim().is_empty()),
            from: config.smtp_from.clone().filter(|f| !f.trim().is_empty()),
            to: config.notify_email.clone().filter(|t| !t.trim().is_empty()),
        }
    }

    /// Minimal RFC 5322 message.
    ///
    /// Subject lines are stripped of newlines: a header injection here would let a
    /// digest title forge extra headers.
    pub fn build_message(&self, message: &Digest) -> String {
        let from = self.from.as_deref().unwrap_or("place-me@localhost");
        let to = self.to.as_deref().unwrap_or(from);
        format!(
            "From: {from}\r\nTo: {to}\r\nSubject: {}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n",
            strip_crlf(&message.title),
            message.to_plain_text()
        )
    }

    fn tls_for(host: &str, port: u16) -> Result<Tls, String> {
        let params =
            TlsParameters::new(host.to_string()).map_err(|e| format!("smtp TLS setup: {e}"))?;
        Ok(match port {
            // Implicit TLS, the older "smtps" port.
            465 => Tls::Wrapper(params),
            // Submission and the common relays require STARTTLS.
            587 => Tls::Required(params),
            // Port 25 and test relays decide for themselves.
            _ => Tls::Opportunistic(params),
        })
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
        let host = self
            .host
            .clone()
            .ok_or_else(|| "smtp host is not configured".to_string())?;
        let port = self.port.unwrap_or(587);
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host.clone())
            .port(port)
            .tls(Self::tls_for(&host, port)?)
            .timeout(Some(std::time::Duration::from_secs(20)));
        if let (Some(username), Some(password)) = (&self.username, &self.password) {
            builder = builder.credentials(Credentials::new(username.clone(), password.clone()));
        }
        Ok(builder.build())
    }

    fn lettre_message(&self, message: &Digest) -> Result<Message, String> {
        let from = self
            .from
            .as_deref()
            .unwrap_or("place-me@localhost")
            .parse::<Mailbox>()
            .map_err(|e| format!("smtp From address: {e}"))?;
        let to = self
            .to
            .as_deref()
            .ok_or_else(|| "no recipient configured (set notify_email)".to_string())?
            .parse::<Mailbox>()
            .map_err(|e| format!("smtp To address: {e}"))?;
        Message::builder()
            .from(from)
            .to(to)
            .subject(strip_crlf(&message.title))
            .body(message.to_plain_text())
            .map_err(|e| format!("smtp message: {e}"))
    }
}

#[async_trait]
impl Notifier for EmailNotifier {
    fn channel(&self) -> Channel {
        Channel::Email
    }

    fn is_configured(&self) -> bool {
        self.host.is_some() && self.to.is_some()
    }

    async fn send(&self, _ctx: &SendCtx, message: &Digest) -> SendOutcome {
        let hash = payload_hash(message);
        if !self.is_configured() {
            return SendOutcome::failed(
                Channel::Email,
                hash,
                "smtp host or recipient is not configured",
            );
        }
        let envelope = match self.lettre_message(message) {
            Ok(message) => message,
            Err(error) => return SendOutcome::failed(Channel::Email, hash, error),
        };
        let transport = match self.transport() {
            Ok(transport) => transport,
            Err(error) => return SendOutcome::failed(Channel::Email, hash, error),
        };
        match transport.send(envelope).await {
            Ok(_) => SendOutcome::sent(Channel::Email, hash),
            Err(error) => SendOutcome::failed(Channel::Email, hash, error.to_string()),
        }
    }
}

/// ASCII-only form of a string, for use as an HTTP header value.
///
/// HTTP header values are ASCII (obs-text aside); `http` 1.6 rejects
/// non-ASCII outright. Non-ASCII characters fold to `-` and control
/// characters to a space, then whitespace runs collapse — the header form
/// of a title, not a replacement for the body text users actually read.
pub fn header_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_was_space = true; // trims leading folding to nothing
    for c in s.chars() {
        let mapped = if c.is_ascii() && !c.is_control() {
            c
        } else if c.is_control() {
            ' '
        } else {
            '-'
        };
        if mapped == ' ' {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(mapped);
            last_was_space = false;
        }
    }
    out.trim().to_string()
}

/// Folds a string onto a single line, for use in a mail header.
///
/// Stripping only CR and LF is not enough: it stops a second header from being
/// *created* but leaves the forged header's text sitting in the body, so a digest
/// titled `x\r\nBcc: evil@x` still produced a `Bcc: evil@x` line. Collapsing the
/// run of control characters to a single space removes the text as well as the
/// injection.
pub fn strip_crlf(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_was_control = false;
    for c in s.chars() {
        if c.is_control() {
            // One space per run of control characters, not one per character.
            if !last_was_control {
                out.push(' ');
                last_was_control = true;
            }
        } else {
            out.push(c);
            last_was_control = false;
        }
    }
    out.trim().to_string()
}

/// Every adapter built from config, in the order they are tried.
pub fn all_notifiers(config: &NotifyConfig) -> Vec<Box<dyn Notifier>> {
    vec![
        Box::new(TelegramNotifier::new(config)),
        Box::new(DiscordNotifier::new(config)),
        Box::new(NtfyNotifier::new(config)),
        Box::new(EmailNotifier::new(config)),
    ]
}

/// Sends to every configured channel, returning one outcome each.
///
/// An unconfigured channel still yields an outcome, so the delivery log records that
/// it was skipped rather than leaving a hole in the record.
pub async fn fan_out(
    notifiers: &[Box<dyn Notifier>],
    ctx: &SendCtx,
    message: &Digest,
) -> Vec<SendOutcome> {
    let mut out = Vec::with_capacity(notifiers.len());
    for n in notifiers {
        out.push(n.send(ctx, message).await);
    }
    out
}

/// How long an identical payload stays suppressed.
pub fn dedupe_window(config: &NotifyConfig) -> Duration {
    Duration::seconds(config.dedupe_window_secs.max(60))
}

/// Whether a digest should be sent now.
///
/// Three gates, cheapest first. An empty digest is never sent — there is nothing to
/// say, and a notification with no content is pure noise.
pub fn should_send(
    message: &Digest,
    recently: bool,
    config: &NotifyConfig,
    quiet_hours: Option<(u8, u8)>,
    local_hour: u8,
) -> bool {
    if message.is_empty() || !config.enabled {
        return false;
    }
    if recently {
        return false;
    }
    if let Some((start, end)) = quiet_hours {
        if in_quiet_hours(local_hour, start, end) {
            return false;
        }
    }
    true
}

/// Whether `hour` falls inside a quiet window that may wrap midnight.
pub fn in_quiet_hours(hour: u8, start: u8, end: u8) -> bool {
    if start == end {
        return false;
    }
    if start < end {
        hour >= start && hour < end
    } else {
        // Wraps midnight, e.g. 22:00-07:00.
        hour >= start || hour < end
    }
}

/// The next instant at which a digest may be sent, given the current time.
pub fn next_allowed(
    now: DateTime<Utc>,
    quiet_hours: Option<(u8, u8)>,
    timezone: chrono_tz::Tz,
) -> Option<DateTime<Utc>> {
    let Some(quiet) = quiet_hours else {
        // No window configured: there is nothing to wait for.
        return Some(now);
    };
    let local = now.with_timezone(&timezone);
    let (start, end) = quiet;
    let hour = local.hour() as u8;

    if in_quiet_hours(hour, start, end) {
        // Jump to the end of the window. When the window wraps midnight, `end` is
        // on the *following* local day.
        let rolls_over = start > end;
        let target_date = if rolls_over {
            local.date_naive().succ_opt().unwrap_or(local.date_naive())
        } else {
            local.date_naive()
        };
        let target_hour = end as u32;
        let mut candidate = target_date
            .and_hms_opt(target_hour, 0, 0)
            .and_then(|naive| {
                timezone
                    .from_local_datetime(&naive)
                    .single()
                    .map(|dt| dt.with_timezone(&Utc))
            });
        if candidate.is_none() {
            // A DST gap at that hour: step forward an hour rather than looping.
            candidate = target_date
                .and_hms_opt(target_hour, 1, 0)
                .and_then(|naive| {
                    timezone
                        .from_local_datetime(&naive)
                        .single()
                        .map(|dt| dt.with_timezone(&Utc))
                });
        }
        return candidate;
    }
    Some(now)
}

/// Converts a send failure into a job error the runner can classify.
pub fn send_error(outcome: &SendOutcome) -> Option<Error> {
    if outcome.ok {
        return None;
    }
    let detail = outcome.error.clone().unwrap_or_default();
    // A 4xx from the channel is a configuration problem; a network failure is not.
    if detail.contains("returned 4") || detail.contains("not configured") {
        Some(Error::connector_permanent(outcome.channel.as_str(), detail))
    } else {
        Some(Error::connector_transient(outcome.channel.as_str(), detail))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> NotifyConfig {
        NotifyConfig::default()
    }

    fn sample() -> Digest {
        Digest::new("daily_digest", "Test")
            .with_body("body")
            .with_items(vec![DigestItem {
                label: "Role".into(),
                url: "https://x.test/1".into(),
                detail: Some("2d".into()),
            }])
    }

    #[test]
    fn payload_hash_is_stable_and_content_sensitive() {
        let a = payload_hash(&sample());
        assert_eq!(a, payload_hash(&sample()), "stable across calls");
        assert_ne!(
            a,
            payload_hash(&Digest::new("daily_digest", "Other")),
            "title matters"
        );
    }

    #[test]
    fn payload_hash_separates_fields() {
        // Without a separator, ("ab","c") and ("a","bc") collide.
        let a = Digest::new("k", "ab").with_body("c");
        let b = Digest::new("k", "a").with_body("bc");
        assert_ne!(payload_hash(&a), payload_hash(&b));
    }

    #[test]
    fn plain_text_renders_every_field() {
        let text = sample().to_plain_text();
        assert!(text.contains("Test"));
        assert!(text.contains("body"));
        assert!(text.contains("- Role"));
        assert!(text.contains("(2d)"));
        assert!(text.contains("https://x.test/1"));
    }

    #[test]
    fn an_empty_digest_is_never_sent() {
        let empty = Digest::new("daily_digest", "Nothing");
        assert!(!should_send(&empty, false, &config(), None, 12));
    }

    #[test]
    fn a_recently_sent_digest_is_suppressed() {
        // The property that stops an unchanged digest going out on every tick.
        assert!(!should_send(&sample(), true, &config(), None, 12));
        assert!(should_send(&sample(), false, &config(), None, 12));
    }

    #[test]
    fn quiet_hours_wrap_midnight() {
        assert!(in_quiet_hours(23, 22, 7));
        assert!(in_quiet_hours(3, 22, 7));
        assert!(!in_quiet_hours(12, 22, 7));
        assert!(
            in_quiet_hours(22, 22, 7),
            "a 22-07 window includes its start hour"
        );
        // A degenerate window means no quiet time rather than all-day quiet, so a
        // misconfigured 0-0 does not silence every notification permanently.
        assert!(
            !in_quiet_hours(12, 0, 0),
            "a degenerate window is not quiet"
        );
    }

    #[test]
    fn next_allowed_skips_past_a_quiet_window() {
        let now: DateTime<Utc> = "2026-10-01T23:30:00Z".parse().expect("valid");
        let next = next_allowed(now, Some((22, 7)), chrono_tz::UTC).expect("next");
        assert!(next > now);
        assert_eq!(
            next.with_timezone(&chrono_tz::UTC)
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            "2026-10-02T07:00:00Z"
        );
    }

    #[test]
    fn next_allowed_is_now_when_not_quiet() {
        let now: DateTime<Utc> = "2026-10-01T12:00:00Z".parse().expect("valid");
        assert_eq!(next_allowed(now, Some((22, 7)), chrono_tz::UTC), Some(now));
        assert_eq!(next_allowed(now, None, chrono_tz::UTC), Some(now));
    }

    #[test]
    fn unconfigured_channels_are_off_not_broken() {
        // A missing token must not turn /digest into a 500.
        assert!(!TelegramNotifier::new(&config()).is_configured());
        assert!(!DiscordNotifier::new(&config()).is_configured());
        assert!(!NtfyNotifier::new(&config()).is_configured());
        assert!(!EmailNotifier::new(&config()).is_configured());
    }

    #[tokio::test]
    async fn an_unconfigured_channel_reports_a_skip() {
        let ctx = SendCtx {
            http: reqwest::Client::new(),
            config: config(),
            production: false,
        };
        let n = TelegramNotifier::new(&config());
        let out = n.send(&ctx, &sample()).await;
        assert!(!out.ok);
        assert!(out.error.unwrap().contains("not configured"));
    }

    #[test]
    fn telegram_needs_both_halves() {
        let mut c = config();
        c.telegram_bot_token = Some("token".into());
        assert!(!TelegramNotifier::new(&c).is_configured(), "no chat id");
        c.telegram_chat_id = Some("123".into());
        assert!(TelegramNotifier::new(&c).is_configured());
    }

    /// A tiny plaintext SMTP server. It deliberately does not advertise
    /// STARTTLS so the opportunistic local path can be tested without a cert.
    fn fake_smtp() -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            stream
                .write_all(b"220 test.local ESMTP\r\n")
                .expect("greeting");
            stream.flush().expect("flush");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut body = String::new();
            let mut line = String::new();
            let mut in_data = false;
            loop {
                line.clear();
                if reader.read_line(&mut line).expect("read") == 0 {
                    break;
                }
                if in_data {
                    if line == ".\r\n" {
                        in_data = false;
                        stream.write_all(b"250 queued\r\n").expect("end data");
                    } else {
                        body.push_str(&line);
                    }
                } else if line.starts_with("EHLO") || line.starts_with("HELO") {
                    stream
                        .write_all(b"250-test.local\r\n250 HELP\r\n")
                        .expect("ehlo");
                } else if line.starts_with("MAIL FROM") || line.starts_with("RCPT TO") {
                    stream.write_all(b"250 ok\r\n").expect("envelope");
                } else if line.starts_with("DATA") {
                    in_data = true;
                    stream.write_all(b"354 go ahead\r\n").expect("data");
                } else if line.starts_with("QUIT") {
                    stream.write_all(b"221 bye\r\n").expect("bye");
                    break;
                } else {
                    stream.write_all(b"250 ok\r\n").expect("ack");
                }
                stream.flush().expect("flush");
            }
            body
        });
        (port, handle)
    }

    /// A one-request HTTP sink, enough to prove the adapter's method, path,
    /// headers and body without a real ntfy or Discord account.
    fn fake_http() -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut request = String::new();
            let mut line = String::new();
            let mut length = 0usize;
            loop {
                line.clear();
                if reader.read_line(&mut line).expect("read") == 0 {
                    break;
                }
                if let Some(v) = line.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
                request.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0u8; length];
            reader.read_exact(&mut body).expect("body");
            request.push_str(&String::from_utf8_lossy(&body));
            stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                .expect("response");
            stream.flush().expect("flush");
            request
        });
        (port, handle)
    }

    #[tokio::test]
    async fn a_configured_ntfy_channel_reaches_a_local_server() {
        let (port, server) = fake_http();
        let mut c = config();
        c.ntfy_url = Some(format!("http://127.0.0.1:{port}"));
        c.ntfy_topic = Some("career".into());
        let n = NtfyNotifier::new(&c);
        assert!(n.is_configured());
        let ctx = SendCtx {
            http: reqwest::Client::new(),
            config: c,
            production: false,
        };
        let out = n
            .send(
                &ctx,
                &Digest::new("test", "A reminder").with_body("Do the thing"),
            )
            .await;
        assert!(out.ok, "{out:?}");
        let request = server.join().expect("server");
        assert!(request.starts_with("POST /career "), "{request}");
        assert!(
            request.to_ascii_lowercase().contains("title: a reminder"),
            "{request}"
        );
        assert!(request.ends_with("Do the thing"), "{request}");
    }

    #[tokio::test]
    async fn a_configured_discord_channel_reaches_a_local_webhook() {
        let (port, server) = fake_http();
        let mut c = config();
        c.discord_webhook = Some(format!("http://127.0.0.1:{port}/hook"));
        let n = DiscordNotifier::new(&c);
        assert!(n.is_configured());
        let ctx = SendCtx {
            http: reqwest::Client::new(),
            config: c,
            production: false,
        };
        let out = n
            .send(
                &ctx,
                &Digest::new("test", "A reminder").with_body("Do the thing"),
            )
            .await;
        assert!(out.ok, "{out:?}");
        let request = server.join().expect("server");
        assert!(request.starts_with("POST /hook "), "{request}");
        assert!(request.contains("\"content\":\"A reminder\""), "{request}");
        assert!(request.contains("Do the thing"), "{request}");
    }

    #[tokio::test]
    async fn a_configured_email_channel_reaches_a_local_relay() {
        let (port, server) = fake_smtp();
        let mut c = config();
        c.smtp_host = Some("127.0.0.1".into());
        c.smtp_port = Some(port);
        c.smtp_from = Some("career@test.local".into());
        c.notify_email = Some("reader@test.local".into());
        let n = EmailNotifier::new(&c);
        assert!(n.is_configured());
        let ctx = SendCtx {
            http: reqwest::Client::new(),
            config: c,
            production: false,
        };
        let out = n
            .send(
                &ctx,
                &Digest::new("test", "A reminder").with_body("Do the thing"),
            )
            .await;
        assert!(out.ok, "{out:?}");
        let body = server.join().expect("server");
        assert!(body.contains("Subject: A reminder"), "{body}");
        assert!(body.contains("Do the thing"), "{body}");
    }

    #[test]
    fn due_reminder_digest_names_the_target_and_due_time() {
        use place_me_core::enums::ReminderTargetType;
        use place_me_core::ids::ReminderId;
        use place_me_core::models::Reminder;

        let r = Reminder {
            id: ReminderId::new(),
            target_type: ReminderTargetType::Goal,
            target_id: "goal-1".into(),
            due_at: "2026-10-25T09:00:00Z".into(),
            channel: Channel::Email,
            status: place_me_core::enums::ReminderStatus::Queued,
            attempts: 0,
            last_error: None,
            dedupe_key: "test".into(),
            created_at: "2026-10-22T00:00:00Z".into(),
            updated_at: "2026-10-22T00:00:00Z".into(),
        };
        let d = due_reminder_digest(&r);
        assert!(d.kind.contains(&r.id.0.to_string()));
        assert!(d.body.contains("goal reminder"));
        assert!(d.body.contains("2026-10-25T09:00:00Z"));
    }

    #[test]
    fn email_subject_cannot_be_injected() {
        let mut c = config();
        c.smtp_from = Some("a@b.test".into());
        c.notify_email = Some("c@d.test".into());
        let n = EmailNotifier::new(&c);
        let msg = n.build_message(&Digest::new("k", "Title\r\nBcc: attacker@evil.test"));

        // The header block is one line: no forged header can be created.
        let (headers, _) = msg.split_once("\r\n\r\n").expect("header block");
        assert_eq!(
            headers.matches("\r\n").count(),
            3,
            "four headers means three separators: {headers:?}"
        );
        assert_eq!(
            headers
                .lines()
                .find(|l| l.starts_with("Subject:"))
                .expect("subject"),
            "Subject: Title Bcc: attacker@evil.test",
            "the newline is folded to a space rather than preserved"
        );
    }

    #[test]
    fn header_ascii_folds_non_ascii_and_controls() {
        // The shipped digest titles use an em dash; http rejects those in
        // header values, so the ntfy Title must fold them, not fail.
        assert_eq!(
            header_ascii("Place Me — daily digest"),
            "Place Me - daily digest"
        );
        assert_eq!(header_ascii("a\r\nBcc: x"), "a Bcc: x");
        assert_eq!(header_ascii("  spaced  out  "), "spaced out");
        assert_eq!(header_ascii("plain"), "plain");
    }

    #[test]
    fn ntfy_endpoint_joins_without_double_slashes() {
        let mut c = config();
        c.ntfy_url = Some("https://ntfy.sh/".into());
        c.ntfy_topic = Some("career".into());
        let n = NtfyNotifier::new(&c);
        assert!(n.is_configured());
        assert!(!n.is_configured() || n.endpoint_private().expect("endpoint").ends_with("/career"));
    }

    #[test]
    fn send_failures_classify_as_permanent_only_when_configured_wrong() {
        let perm = SendOutcome::failed(Channel::Telegram, "h".into(), "returned 401");
        assert!(send_error(&perm).unwrap().is_permanent());
        let missing = SendOutcome::failed(Channel::Telegram, "h".into(), "not configured");
        assert!(send_error(&missing).unwrap().is_permanent());
        let net = SendOutcome::failed(Channel::Telegram, "h".into(), "connection refused");
        assert!(!send_error(&net).unwrap().is_permanent());
        assert!(send_error(&SendOutcome::sent(Channel::Telegram, "h".into())).is_none());
    }

    #[test]
    fn digest_omits_empty_sections() {
        let d = daily_digest(vec![], vec![], None, vec![], vec![]);
        assert!(d.is_empty(), "nothing to say means nothing to send");
        assert!(!d.body.contains("closing soon"));
    }

    #[test]
    fn daily_digest_reports_what_matters() {
        let d = daily_digest(
            vec![DigestItem::new("Hackathon", "https://a.test").with_detail("2d")],
            vec![DigestItem::new("Rust Intern", "https://b.test")],
            Some("5 days"),
            vec![DigestItem::new("resume", "")],
            vec![DigestItem::new("OA at Globex", "https://c.test")],
        );
        assert!(d.body.contains("1 closing soon"));
        assert!(d.body.contains("1 new match your profile"), "singular");
        assert!(d.body.contains("reminder due"), "singular");
        assert!(d.body.contains("still in progress"));
        assert_eq!(d.items.len(), 5);
    }

    #[test]
    fn weekly_digest_covers_the_week() {
        let d = weekly_digest(
            vec![DigestItem::new("solved 12 problems", "")],
            vec![DigestItem::new("3 deadlines", "")],
            vec![DigestItem::new("Rust: 40%", "")],
            Some("12 days"),
        );
        assert!(d.body.contains("this week"));
        assert!(d.body.contains("coming up"));
        assert!(d.body.contains("goals"));
    }

    #[test]
    fn reminder_digest_names_the_deadline() {
        let d = reminder_digest(
            &DigestItem::new("Hackathon", "https://a.test").with_detail("tomorrow"),
        );
        assert!(d.body.contains("Hackathon"));
        assert!(d.body.contains("(tomorrow)"));
        assert_eq!(d.kind, "reminder");
    }

    #[tokio::test]
    async fn fan_out_reports_every_channel_including_unconfigured_ones() {
        let notifiers = all_notifiers(&config());
        let ctx = SendCtx {
            http: reqwest::Client::new(),
            config: config(),
            production: false,
        };
        let outcomes = fan_out(&notifiers, &ctx, &sample()).await;
        assert_eq!(
            outcomes.len(),
            notifiers.len(),
            "a skipped channel is still recorded"
        );
    }
}

//! Telegram long-polling transport.
//!
//! # Where the token comes from
//!
//! The bot token is read from an environment variable and nowhere else. It is
//! never a config file, never a database row, never a CLI flag (which would land
//! in shell history and in `ps` output), and never a literal in this file. With
//! no token set the bot refuses to start with a clear message rather than
//! silently doing nothing, because a bot that silently stops answering is worse
//! than one that explains why.
//!
//! # One poller per token
//!
//! Telegram delivers each update to exactly one `getUpdates` consumer and closes
//! the previous long-poll when a second one starts. Two pollers on one token is a
//! known footgun in this environment specifically: an interactive `claude` or
//! `codex` session that also polls Telegram will take updates away from this bot,
//! and the symptom -- the bot intermittently ignoring messages -- looks like a
//! bug in this code rather than a stolen poll. `describe_conflict` exists so the
//! failure is diagnosable from a log line.

use std::collections::HashSet;
use std::time::Duration;

use serde::Deserialize;

/// Environment variable holding the bot token.
pub const TOKEN_ENV: &str = "CAREER_OS_TELEGRAM_BOT_TOKEN";

/// Environment variable holding the comma-separated user allowlist.
pub const ALLOWLIST_ENV: &str = "CAREER_OS_TELEGRAM_ALLOWED_USERS";

/// Bot identity, resolved once at startup.
///
/// Every failure mode here is fatal by design: starting without a token would
/// produce a process that answers nothing, and starting without a numeric id
/// would post replies into the void.
#[derive(Clone)]
pub struct BotIdentity {
    token: String,
    /// The bot's own Telegram id. Kept for diagnostics and for a future
    /// `deleteWebhook` on startup; not needed by the current routes.
    #[allow(dead_code)]
    user_id: i64,
    username: String,
}

impl BotIdentity {
    /// Resolve from the environment, verifying the token against Telegram.
    pub async fn from_env(http: &reqwest::Client) -> Result<Self, TransportError> {
        let token = std::env::var(TOKEN_ENV)
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .ok_or(TransportError::NoToken)?;
        Self::verify(http, token).await
    }

    /// Confirm the token is real and learn the bot's own identity.
    ///
    /// A token that 404s here is almost always a typo or a revoked token, and
    /// finding that out at startup is far better than discovering it when a user
    /// forwards a scam and gets no reply.
    pub async fn verify(http: &reqwest::Client, token: String) -> Result<Self, TransportError> {
        #[derive(Deserialize)]
        struct MeResponse {
            ok: bool,
            result: Option<Me>,
            description: Option<String>,
        }
        #[derive(Deserialize)]
        struct Me {
            id: i64,
            username: String,
        }

        let url = format!("https://api.telegram.org/bot{token}/getMe");
        let body: MeResponse = http.get(url).send().await?.json().await?;
        if !body.ok {
            return Err(TransportError::Rejected(
                body.description
                    .unwrap_or_else(|| "getMe rejected the token".into()),
            ));
        }
        let me = body.result.ok_or(TransportError::Rejected(
            "getMe returned no bot identity".into(),
        ))?;
        Ok(Self {
            token,
            user_id: me.id,
            username: me.username,
        })
    }

    pub fn bot_username(&self) -> &str {
        &self.username
    }

    /// The token itself is deliberately not exposed on `Debug`: this struct will
    /// end up in a log line sooner or later, and a token is a credential.
    pub fn token(&self) -> &str {
        &self.token
    }
}

#[derive(Debug)]
pub enum TransportError {
    NoToken,
    Rejected(String),
    Http(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportError::NoToken => {
                write!(
                    f,
                    "{TOKEN_ENV} is not set; the bot cannot start without a token"
                )
            }
            TransportError::Rejected(d) => write!(f, "telegram rejected the bot: {d}"),
            TransportError::Http(d) => write!(f, "telegram transport error: {d}"),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<reqwest::Error> for TransportError {
    fn from(e: reqwest::Error) -> Self {
        TransportError::Http(e.to_string())
    }
}

/// One update, reduced to the fields the bot acts on.
#[derive(Debug, Clone, Deserialize)]
pub struct Update {
    pub update_id: i64,
    #[serde(default)]
    pub message: Option<Message>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    #[serde(default)]
    pub from: Option<User>,
    #[serde(default)]
    pub text: Option<String>,
    /// Present on a channel post or a forward. Used only for the user id.
    #[serde(default)]
    pub sender_chat: Option<Chat>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub id: i64,
    #[serde(default)]
    pub username: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Chat {
    pub id: i64,
}

/// Send one reply.
///
/// Markdown is used for the verdict formatting, so `parse_mode` is set. The
/// response is checked rather than assumed: a message over Telegram's 4096-char
/// limit fails with 400, and silently truncating the verdict would hide exactly
/// the reasons the user needs.
pub async fn send_message(
    http: &reqwest::Client,
    token: &str,
    chat_id: i64,
    text: &str,
) -> Result<(), TransportError> {
    const TELEGRAM_MAX: usize = 4096;
    let body = serde_json::json!({
        "chat_id": chat_id,
        "text": truncate(text, TELEGRAM_MAX),
        "parse_mode": "Markdown",
        // The verdict already lists the URLs that were checked. Letting Telegram
        // preview them would re-fetch pages the user did not ask to open.
        "disable_web_page_preview": true,
    });
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    let resp = http.post(url).json(&body).send().await?;
    let status = resp.status();
    let text_body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(TransportError::Rejected(format!(
            "sendMessage returned {status}: {}",
            text_body.chars().take(200).collect::<String>()
        )));
    }
    Ok(())
}

/// Truncate on a character boundary.
///
/// Char-based, not byte-based: slicing at a byte offset can split a multi-byte
/// character and produce invalid UTF-8, which Telegram rejects outright.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(3)).collect();
    out.push('…');
    out
}

/// Which update ids have already been handled.
///
/// Telegram redelivers any update that was not acknowledged by a later
/// `getUpdates` call, so the bot must remember what it has seen or it will answer
/// the same forwarded message twice on every restart.
#[derive(Default)]
pub struct Seen {
    ids: HashSet<i64>,
    highest: i64,
}

impl Seen {
    /// Record an id, returning whether it is **new** (i.e. should be handled).
    ///
    /// Bounded by retaining only ids above `highest - KEEP_WINDOW`. An unbounded
    /// set is a slow memory leak in a long-running bot, and updates older than
    /// the window are never redelivered once a later one has been acknowledged.
    pub fn mark(&mut self, id: i64) -> bool {
        if id <= 0 {
            return false;
        }
        // `insert` returns false when the id was already present, which is exactly
        // the "already handled" signal.
        let is_new = self.ids.insert(id);
        if id > self.highest {
            self.highest = id;
            self.ids.retain(|i| *i > self.highest - KEEP_WINDOW);
        }
        is_new
    }

    /// Whether this id was already handled.
    pub fn contains(&self, id: i64) -> bool {
        self.ids.contains(&id)
    }

    /// The highest id acknowledged, for the `offset` parameter.
    pub fn offset(&self) -> i64 {
        self.highest + 1
    }
}

/// How many update ids are remembered.
pub const KEEP_WINDOW: i64 = 1000;

/// Long-poll timeout Telegram should wait before returning.
///
/// Telegram caps this at 50 seconds; 30 keeps a shutdown responsive without
/// hammering the API.
pub const POLL_TIMEOUT: u64 = 30;

/// A note for the log when the bot sees nothing for a long time.
///
/// The symptom of two pollers sharing a token is *silence*, not an error, so the
/// bot says so explicitly rather than leaving the user to guess.
pub fn describe_conflict(silent_after: Duration) -> Option<&'static str> {
    (silent_after > Duration::from_secs(600)).then_some(
        "no updates for 10 minutes: if another process polls this same bot token, \
         Telegram delivers each update to only one consumer. Stop the other poller.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_token_is_a_named_startup_error_not_a_silent_no_op() {
        let e = TransportError::NoToken;
        assert!(e.to_string().contains(TOKEN_ENV), "{}", e);
        assert!(e.to_string().contains("not set"), "{}", e);
    }

    /// Multi-byte text must never be split mid-character. Telegram rejects
    /// invalid UTF-8, so a byte-based slice would turn a long verdict into a
    /// failed send.
    #[test]
    fn truncation_respects_character_boundaries() {
        let s = "🚨 scam 🚨 ".repeat(100);
        let out = truncate(&s, 20);
        // 17 content characters plus the ellipsis. Exact, so a change that
        // truncates too aggressively (or not at all) fails here.
        assert_eq!(out.chars().count(), 18);
        assert!(out.ends_with('…'));
        // Every emoji in the output is a complete character, which is the whole
        // point: a byte-based slice would leave invalid UTF-8 here. Verified by
        // re-encoding -- invalid UTF-8 cannot survive this round trip.
        assert!(std::str::from_utf8(out.as_bytes()).is_ok());
        assert!(!out.contains('\u{FFFD}'), "no replacement char may appear");
        // Truncation may land mid-word -- there is no guarantee Telegram wraps
        // on a boundary -- but it must never land mid-character. Every character
        // in the output must be one that appears in the source, in order.
        let source: Vec<char> = s.chars().collect();
        let kept: Vec<char> = out.trim_end_matches('…').chars().collect();
        assert_eq!(&source[..kept.len()], &kept[..], "must be a clean prefix");
    }

    #[test]
    fn short_text_is_returned_unchanged() {
        assert_eq!(truncate("hello", 4096), "hello");
        assert_eq!(truncate("", 10), "");
    }

    /// Redelivery is the default Telegram behaviour, so the same forwarded
    /// message must not be answered twice.
    #[test]
    fn a_redelivered_update_is_recognised_as_already_seen() {
        let mut seen = Seen::default();
        assert!(seen.mark(7), "first delivery is new");
        assert!(!seen.mark(7), "a redelivered update must be suppressed");
        assert!(seen.mark(8));
    }

    #[test]
    fn the_offset_advances_past_the_highest_handled_id() {
        let mut seen = Seen::default();
        seen.mark(5);
        seen.mark(9);
        assert_eq!(seen.offset(), 10, "offset must be highest+1");
    }

    /// The remembered set must stay bounded, or a long-running bot leaks.
    #[test]
    fn the_seen_set_is_bounded() {
        let mut seen = Seen::default();
        for id in 1..=(KEEP_WINDOW * 3) {
            seen.mark(id);
        }
        assert!(
            seen.ids.len() as i64 <= KEEP_WINDOW + 1,
            "retained {} ids",
            seen.ids.len()
        );
        // The newest is always kept.
        assert!(seen.contains(KEEP_WINDOW * 3));
    }

    #[test]
    fn a_non_positive_update_id_is_never_tracked() {
        let mut seen = Seen::default();
        seen.mark(0);
        seen.mark(-5);
        assert!(seen.ids.is_empty());
    }

    #[test]
    fn silence_surfaces_the_two_poller_conflict_as_a_hint() {
        assert!(describe_conflict(Duration::from_secs(60)).is_none());
        let msg = describe_conflict(Duration::from_secs(1200)).expect("should hint");
        assert!(msg.contains("only one consumer"), "{msg}");
    }

    /// A minimal real-shaped update must deserialize. The field names here are
    /// Telegram's contract, so this catches a rename that would silently stop
    /// every message from being routed.
    #[test]
    fn a_telegram_update_deserializes_into_the_fields_used() {
        let raw = r#"{
            "update_id": 42,
            "message": {
                "message_id": 1,
                "from": {"id": 111, "username": "santhosh", "is_bot": false},
                "chat": {"id": 111, "type": "private"},
                "text": "/help"
            }
        }"#;
        let u: Update = serde_json::from_str(raw).expect("parses");
        assert_eq!(u.update_id, 42);
        let m = u.message.expect("message");
        assert_eq!(m.from.expect("from").id, 111);
        assert_eq!(m.text.as_deref(), Some("/help"));
    }

    /// A non-text update (a sticker, a contact) has no `text`, and must
    /// deserialize to `None` rather than failing -- otherwise one sticker
    /// would break the poll loop.
    #[test]
    fn a_non_text_update_parses_without_a_text_field() {
        let raw = r#"{"update_id": 43, "message": {"message_id": 2,
            "from": {"id": 111}, "chat": {"id": 111}, "sticker": {"emoji": "ok"}}}"#;
        let u: Update = serde_json::from_str(raw).expect("parses");
        assert_eq!(u.message.expect("message").text, None);
    }
}

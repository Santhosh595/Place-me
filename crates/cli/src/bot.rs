//! `career-os bot` — the Telegram long-polling loop.
//!
//! Everything security-relevant lives in `career_os_bot` as pure functions; this
//! file is the wiring that connects them to Telegram and to the database. The split
//! is the point: the allowlist decision, the URL extraction, the verdict text, and
//! the deadline arithmetic are all testable without a bot token.
//!
//! # Storage policy
//!
//! A forwarded message is analysed and answered. It is **not** stored: no
//! opportunity row, no quarantine entry, no quarantine of the sender. The verdict
//! exists only as the reply. A user who wants something kept saves it explicitly in
//! the app, which is where consent actually is.

use std::time::{Duration, Instant};

use career_os_bot::{deadlines, route, transport, Action, Allowlist};
use career_os_db::repo_opportunity::SqliteOpportunityRepo;
use career_os_trust::{DomainCache, ReputationProviders};

use crate::service::Db;

/// Long-poll timeout requested from Telegram.
const POLL_SECONDS: u64 = transport::POLL_TIMEOUT;

/// Pause between polls after a transport error, so a Telegram outage does not
/// become a tight reconnect loop.
const ERROR_BACKOFF: Duration = Duration::from_secs(10);

/// Run the bot until the process is stopped.
pub async fn run(db: Db, timezone: chrono_tz::Tz) -> Result<(), String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(POLL_SECONDS + 15))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("career-os/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("could not build the HTTP client: {e}"))?;

    // Fail fast and loudly on a bad token. A bot that starts and then silently
    // answers nothing is the worst failure mode available.
    let me = transport::BotIdentity::from_env(&http)
        .await
        .map_err(|e| e.to_string())?;
    println!("career-os bot running as @{}", me.bot_username());

    let allow = Allowlist::from_env(std::env::var(transport::ALLOWLIST_ENV).ok().as_deref());
    if !allow.is_configured() {
        // Not an error: a closed bot is a valid deployment. But it must be said
        // out loud, because otherwise the bot appears broken.
        println!(
            "{} is not set: the bot will answer nobody. Set it to a comma-separated list of Telegram user ids.",
            transport::ALLOWLIST_ENV
        );
    } else {
        println!("allowlist is active; unknown users are ignored");
    }

    let cache = DomainCache::new();
    let reputation = ReputationProviders::from_env();
    let opportunities = SqliteOpportunityRepo::new(db.pool.clone());
    let mut seen = transport::Seen::default();
    let mut last_update = Instant::now();
    let mut offset: Option<i64> = None;

    loop {
        if let Some(hint) = transport::describe_conflict(last_update.elapsed()) {
            // Printed once per silent stretch, not per empty poll.
            println!("note: {hint}");
            last_update = Instant::now();
        }

        let url = format!(
            "https://api.telegram.org/bot{}/getUpdates?timeout={POLL_SECONDS}&offset={}",
            me.token(),
            offset.unwrap_or(0),
        );
        let batch: UpdatesResponse = match http.get(url).send().await {
            Ok(r) => match r.json().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!(error = %e, "could not read getUpdates response");
                    tokio::time::sleep(ERROR_BACKOFF).await;
                    continue;
                }
            },
            Err(e) => {
                tracing::warn!(error = %e, "getUpdates failed; retrying");
                tokio::time::sleep(ERROR_BACKOFF).await;
                continue;
            }
        };

        for update in batch.result {
            offset = Some(update.update_id + 1);
            if !seen.mark(update.update_id) {
                // Telegram redelivers unacknowledged updates; answering twice would
                // be worse than staying quiet.
                continue;
            }
            last_update = Instant::now();

            let Some(message) = update.message else {
                continue;
            };
            let Some(user_id) = message
                .from
                .as_ref()
                .map(|u| u.id)
                .or_else(|| message.sender_chat.as_ref().map(|c| c.id))
            else {
                continue;
            };

            let action = route(user_id, message.text.as_deref(), &allow);
            let reply = match action {
                Action::Ignore => None,
                Action::Denied { user_id } => {
                    // Logged, not answered. Replying "you are not allowed" turns
                    // the bot into an oracle for whether an id is on the list.
                    tracing::info!(%user_id, "ignored a message from a user outside the allowlist");
                    None
                }
                Action::Help => Some(career_os_bot::help_text()),
                Action::Deadlines { days } => {
                    match deadlines::render(&opportunities, timezone, days).await {
                        Ok(text) => Some(text),
                        Err(e) => {
                            tracing::warn!(error = %e, "could not read deadlines");
                            Some("Sorry, I could not read the deadline list.".into())
                        }
                    }
                }
                Action::Analyze { text, url } => {
                    let req = career_os_trust::AnalyzeRequest {
                        message: text,
                        url,
                        sender_email: None,
                        company: None,
                        known_companies: Vec::new(),
                    };
                    let verdict = career_os_trust::analyze(&req, &cache, &reputation).await;
                    // A forwarded message is analysed and answered, never written.
                    Some(career_os_bot::format_verdict(&verdict))
                }
            };

            if let Some(text) = reply {
                if let Err(e) = transport::send_message(&http, me.token(), user_id, &text).await {
                    tracing::warn!(error = %e, %user_id, "could not send a reply");
                }
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct UpdatesResponse {
    #[serde(default)]
    result: Vec<transport::Update>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty poll must deserialize rather than fail. Telegram omits `result`
    /// entirely when there is nothing new, so `#[serde(default)]` is load-bearing:
    /// without it every idle poll logs an error.
    #[test]
    fn an_empty_poll_deserializes() {
        let b: UpdatesResponse = serde_json::from_str(r#"{"ok":true,"result":[]}"#).unwrap();
        assert!(b.result.is_empty());
    }

    #[test]
    fn a_missing_result_field_defaults_to_empty() {
        let b: UpdatesResponse = serde_json::from_str(r#"{"ok":true}"#).unwrap();
        assert!(b.result.is_empty());
    }

    #[test]
    fn a_populated_poll_deserializes_in_order() {
        let raw = r#"{"ok":true,"result":[
            {"update_id":10,"message":{"from":{"id":1},"chat":{"id":1},"text":"/help"}},
            {"update_id":11,"message":{"from":{"id":1},"chat":{"id":1},"text":"hi"}}
        ]}"#;
        let b: UpdatesResponse = serde_json::from_str(raw).unwrap();
        assert_eq!(b.result.len(), 2);
        assert_eq!(b.result[0].update_id, 10);
        assert_eq!(
            b.result[1].message.as_ref().unwrap().text.as_deref(),
            Some("hi")
        );
    }
}

//! Sends the daily and weekly digest through the configured channels.
//!
//! Before this loop existed, `/digest` could preview a digest and `POST
//! /notify/test` could send one synthetic message, but nothing ever delivered
//! the real thing. The rules here:
//!
//!  * The preview and the sender share [`crate::routes::build_digest`], so what a
//!    reader sees is what goes out.
//!  * A digest is sent only in its configured local hour. A 30-second tick and a
//!    per-channel dedupe window mean one send per window, not one per tick.
//!  * Failures are recorded per channel. One broken channel must not suppress a
//!    healthy one or retry every tick.
//!  * Nothing is sent when the digest is empty or the reader is in quiet hours.

use std::time::Duration;

use chrono::{Datelike, Timelike};
use tokio::sync::broadcast::Receiver;

use career_os_core::config::NotifyConfig;
use career_os_core::enums::DeliveryStatus;

use crate::state::AppState;

const TICK: Duration = Duration::from_secs(30);

pub async fn run(state: AppState, mut shutdown: Receiver<()>) {
    tracing::info!("digest scheduler started");
    loop {
        tokio::select! {
            _ = shutdown.recv() => {
                tracing::info!("digest scheduler stopping");
                return;
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        if let Err(error) = tick(&state).await {
            tracing::warn!(error = %error, "digest scheduler tick failed");
        }
    }
}

/// Which digest, if either, is due at this local time.
///
/// Weekly wins when both match: a reader who sets the same hour does not need
/// two notifications, and the weekly one is the larger review.
pub(crate) fn due_kind(
    hour: u8,
    weekday_from_monday: u8,
    config: &NotifyConfig,
) -> Option<&'static str> {
    if weekday_from_monday == iso_weekday_index(config.daily_digest_weekday)
        && hour == config.weekly_digest_hour
    {
        Some("weekly")
    } else if hour == config.daily_digest_hour {
        Some("daily")
    } else {
        None
    }
}

/// The config stores ISO weekdays (1 = Monday … 7 = Sunday, the default); chrono
/// counts from Monday with Sunday as 6.
fn iso_weekday_index(iso: u8) -> u8 {
    match iso {
        0 | 7 => 6,
        1..=6 => iso - 1,
        _ => 6,
    }
}

pub(crate) async fn tick(state: &AppState) -> Result<(), String> {
    let config = state.config.notify.clone();
    if !config.enabled {
        return Ok(());
    }

    let local = state.now().with_timezone(&state.timezone);
    let weekday = local.weekday().num_days_from_monday() as u8;
    let Some(kind) = due_kind(local.hour() as u8, weekday, &config) else {
        return Ok(());
    };

    let view = crate::routes::build_digest(state, kind)
        .await
        .map_err(|error| error.text())?;
    let digest = to_notify_digest(&view);
    let quiet = Some((config.quiet_hours_start, config.quiet_hours_end));
    if !career_os_notify::should_send(&digest, false, &config, quiet, local.hour() as u8) {
        return Ok(());
    }

    let outcomes = deliver_digest(state, &digest).await?;
    let sent = outcomes.iter().filter(|outcome| outcome.ok).count();
    if sent > 0 {
        tracing::info!(kind = %digest.kind, sent, "digest delivered");
    }
    Ok(())
}

/// Sends one digest to every configured channel, recording each attempt.
///
/// Exposed to the module's tests so the dedupe and failure paths can be exercised
/// against a real local HTTP listener rather than a mock.
pub(crate) async fn deliver_digest(
    state: &AppState,
    digest: &career_os_notify::Digest,
) -> Result<Vec<career_os_notify::SendOutcome>, String> {
    let config = state.config.notify.clone();
    let repo = career_os_db::repo_ops::SqliteDeliveryRepo::new(state.pool.clone());
    let ctx = career_os_notify::SendCtx {
        http: state.http.clone(),
        config: config.clone(),
        production: !state.environment.leaks_internals(),
    };
    let hash = career_os_notify::payload_hash(digest);
    // A digest hour is a 60-minute window. Floors the dedupe window at one hour
    // so a deliberately short setting cannot turn one scheduled digest into a
    // notification every tick until the hour ends.
    let window = career_os_notify::dedupe_window(&config).max(chrono::Duration::hours(1));
    let mut outcomes = Vec::new();

    for notifier in career_os_notify::all_notifiers(&config)
        .into_iter()
        .filter(|notifier| notifier.is_configured())
    {
        let channel = notifier.channel();
        let recent = repo
            .recently_attempted_on(channel, &hash, window, state.now())
            .await
            .map_err(|error| error.to_string())?;
        if recent {
            continue;
        }
        let outcome = notifier.send(&ctx, digest).await;
        let status = if outcome.ok {
            DeliveryStatus::Sent
        } else {
            DeliveryStatus::Failed
        };
        if let Err(error) = repo
            .record(
                channel,
                &digest.kind,
                &hash,
                status,
                outcome.error.as_deref(),
            )
            .await
        {
            tracing::warn!(channel = %channel.as_str(), error = %error, "could not record digest delivery");
        }
        outcomes.push(outcome);
    }
    Ok(outcomes)
}

pub(crate) fn to_notify_digest(view: &crate::routes::DigestBody) -> career_os_notify::Digest {
    let kind = match view.kind.as_str() {
        "weekly" => "weekly_digest",
        _ => "daily_digest",
    };
    career_os_notify::Digest::new(kind, view.title.clone()).with_items(
        view.items
            .iter()
            .map(|item| career_os_notify::DigestItem {
                label: item.label.clone(),
                url: item.url.clone(),
                detail: item.detail.clone(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use axum::body::to_bytes;
    use axum::extract::Request;
    use axum::http::StatusCode;
    use axum::routing::post;
    use axum::Router;

    async fn state_with_ntfy(port: u16) -> AppState {
        let config = career_os_core::config::Config {
            notify: NotifyConfig {
                enabled: true,
                quiet_hours_start: 0,
                quiet_hours_end: 0,
                ntfy_url: Some(format!("http://127.0.0.1:{port}")),
                ntfy_topic: Some("career-os".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let pool = career_os_db::pool::open_in_memory()
            .await
            .expect("in-memory db");
        AppState::new(Arc::new(config), pool)
    }

    fn digest() -> career_os_notify::Digest {
        career_os_notify::Digest::new("daily_digest", "Career OS — daily digest").with_items(vec![
            career_os_notify::DigestItem::new("Closing soon", "https://example.invalid/role"),
        ])
    }

    #[test]
    fn the_digest_kind_is_chosen_from_the_local_clock() {
        // 7 is the documented default and means Sunday, which chrono calls 6.
        let config = NotifyConfig {
            daily_digest_hour: 8,
            weekly_digest_hour: 8,
            daily_digest_weekday: 7,
            ..Default::default()
        };
        assert_eq!(due_kind(8, 6, &config), Some("weekly"));
        assert_eq!(due_kind(8, 0, &config), Some("daily"));
        assert_eq!(due_kind(9, 0, &config), None);
    }

    #[test]
    fn a_preview_becomes_a_notification_without_losing_items() {
        let view = crate::routes::DigestBody {
            kind: "daily".into(),
            title: "Career OS — daily digest".into(),
            items: vec![crate::routes::DigestItemBody {
                label: "Closing soon".into(),
                url: "https://example.invalid/role".into(),
                detail: Some("2026-11-02".into()),
            }],
            generated_at: "2026-11-01T00:00:00Z".into(),
        };
        let digest = to_notify_digest(&view);
        assert_eq!(digest.kind, "daily_digest");
        assert_eq!(digest.title, view.title);
        assert_eq!(digest.items.len(), 1);
        assert_eq!(digest.items[0].detail.as_deref(), Some("2026-11-02"));
    }

    /// A real local HTTP listener, not a mock: the notifier performs the same
    /// POST it would against ntfy, and the test reads the body it received.
    #[tokio::test]
    async fn a_digest_is_delivered_once_per_channel_and_then_deduped() {
        let received: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = {
            let received = Arc::clone(&received);
            Router::new().route(
                "/{topic}",
                post(move |request: Request| {
                    let received = Arc::clone(&received);
                    async move {
                        let body = to_bytes(request.into_body(), 1_000_000)
                            .await
                            .unwrap_or_default();
                        received
                            .lock()
                            .expect("sink lock")
                            .push(String::from_utf8_lossy(&body).to_string());
                        StatusCode::OK
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            let _ = axum::serve(listener, sink).await;
        });

        let state = state_with_ntfy(port).await;
        let first = deliver_digest(&state, &digest()).await.expect("deliver");
        assert_eq!(first.len(), 1, "one configured channel");
        assert!(first[0].ok, "delivery failed: {:?}", first[0].error);
        assert_eq!(received.lock().expect("sink lock").len(), 1);
        assert!(received.lock().expect("sink lock")[0].contains("Closing soon"));

        // The same payload inside the dedupe window is not sent again.
        let second = deliver_digest(&state, &digest()).await.expect("deliver");
        assert!(second.is_empty(), "a duplicate digest was sent");
        assert_eq!(received.lock().expect("sink lock").len(), 1);
    }
}

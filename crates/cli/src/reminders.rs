//! Delivers due reminders from the same worker loop as source syncs.
//!
//! In-app reminders need no delivery: the agenda reads the queued row.
//! Every outward channel (email, Telegram, Discord, ntfy) is different, so
//! this module owns the retryable send and the status update. A reminder
//! whose channel is not configured stays queued rather than failing,
//! because "no credentials yet" is a configuration state, not a delivery
//! failure. Each attempt is also written to the deliveries log.

use chrono::{DateTime, Utc};

use place_me_core::config::Config;
#[cfg(test)]
use place_me_core::enums::Channel;
use place_me_core::enums::{DeliveryStatus, ReminderStatus};
use place_me_core::error::Error;
use place_me_db::repo_ops::{SqliteDeliveryRepo, SqliteReminderRepo};
use place_me_notify::{all_notifiers, due_reminder_digest, Notifier, SendCtx};

use crate::service::Db;

/// How many due reminders one tick may attempt per channel. Each send has
/// its own timeout, so this bound also bounds how long the worker can
/// spend here.
const BATCH: u32 = 10;

/// Attempts before a reminder is marked failed. The worker ticks every 30 s, so
/// this is a short outage window, not an unlimited retry loop.
const MAX_ATTEMPTS: i64 = 3;

pub async fn deliver_due(db: &Db, config: &Config, now: DateTime<Utc>) -> Result<usize, Error> {
    let notifiers = all_notifiers(&config.notify);
    deliver_due_with(db, config, now, &notifiers).await
}

async fn deliver_due_with(
    db: &Db,
    config: &Config,
    now: DateTime<Utc>,
    notifiers: &[Box<dyn Notifier>],
) -> Result<usize, Error> {
    if !config.notify.enabled {
        return Ok(0);
    }
    let repo = SqliteReminderRepo::new(db.pool.clone());
    let deliveries = SqliteDeliveryRepo::new(db.pool.clone());
    let ctx = SendCtx {
        http: reqwest::Client::new(),
        config: config.notify.clone(),
        production: matches!(
            config.app_env,
            place_me_core::config::Environment::Production
        ),
    };

    let mut delivered = 0usize;
    for notifier in notifiers.iter().filter(|n| n.is_configured()) {
        let channel = notifier.channel();
        let due = repo
            .due_channel(now, channel, BATCH)
            .await
            .map_err(|e| Error::Internal(e.to_string()))?;
        for mut reminder in due {
            let message = due_reminder_digest(&reminder);
            let outcome = notifier.send(&ctx, &message).await;
            if outcome.ok {
                reminder.status = ReminderStatus::Sent;
                reminder.attempts += 1;
                reminder.last_error = None;
                repo.update(&reminder)
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))?;
                deliveries
                    .record(
                        channel,
                        "reminder",
                        &outcome.payload_hash,
                        DeliveryStatus::Sent,
                        None,
                    )
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))?;
                delivered += 1;
            } else {
                let error = outcome
                    .error
                    .clone()
                    .unwrap_or_else(|| "send failed".to_string());
                deliveries
                    .record(
                        channel,
                        "reminder",
                        &outcome.payload_hash,
                        DeliveryStatus::Failed,
                        Some(&error),
                    )
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))?;
                repo.record_attempt(reminder.id, &error, MAX_ATTEMPTS)
                    .await
                    .map_err(|e| Error::Internal(e.to_string()))?;
                tracing::warn!(channel = %channel.as_str(), error = %error, "reminder delivery failed");
            }
        }
    }
    Ok(delivered)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use chrono::Duration;

    use place_me_core::enums::ReminderTargetType;
    use place_me_core::models::ReminderInput;
    use place_me_notify::{Digest, SendOutcome};

    use super::*;

    struct StubNotifier {
        ok: bool,
        calls: std::sync::Arc<AtomicUsize>,
        channel: Channel,
    }

    #[async_trait]
    impl Notifier for StubNotifier {
        fn channel(&self) -> Channel {
            self.channel
        }

        fn is_configured(&self) -> bool {
            true
        }

        async fn send(&self, _ctx: &SendCtx, _message: &Digest) -> SendOutcome {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.ok {
                SendOutcome::sent(self.channel, "test".into())
            } else {
                SendOutcome::failed(self.channel, "test".into(), "relay refused")
            }
        }
    }

    async fn setup() -> (Db, Config, DateTime<Utc>) {
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        let db = Db {
            pool,
            path: PathBuf::from(":memory:"),
        };
        let now = Utc::now();
        let repo = SqliteReminderRepo::new(db.pool.clone());
        for (channel, key) in [(Channel::Email, "email"), (Channel::InApp, "in-app")] {
            repo.create_idempotent(
                &ReminderInput {
                    target_type: ReminderTargetType::Goal,
                    target_id: "goal-1".into(),
                    due_at: place_me_core::dates::to_wire(now - Duration::minutes(1)),
                    channel,
                    status: None,
                    dedupe_key: Some(format!("test:{key}")),
                }
                .into_reminder(),
            )
            .await
            .expect("reminder");
        }
        (db, Config::default(), now)
    }

    #[tokio::test]
    async fn a_due_email_reminder_is_marked_sent() {
        let (db, config, now) = setup().await;
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let notifier: Box<dyn Notifier> = Box::new(StubNotifier {
            ok: true,
            calls: calls.clone(),
            channel: Channel::Email,
        });
        let delivered = deliver_due_with(&db, &config, now, &[notifier])
            .await
            .expect("deliver");
        assert_eq!(delivered, 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let rows = SqliteReminderRepo::new(db.pool.clone())
            .list(true)
            .await
            .expect("list");
        let email = rows.iter().find(|r| r.channel == Channel::Email).unwrap();
        assert_eq!(email.status, ReminderStatus::Sent);
        assert_eq!(email.attempts, 1);
        let in_app = rows.iter().find(|r| r.channel == Channel::InApp).unwrap();
        assert_eq!(in_app.status, ReminderStatus::Queued);
    }

    #[tokio::test]
    async fn a_failed_send_stays_queued_and_counts_the_attempt() {
        let (db, config, now) = setup().await;
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let notifier: Box<dyn Notifier> = Box::new(StubNotifier {
            ok: false,
            calls: calls.clone(),
            channel: Channel::Email,
        });
        let delivered = deliver_due_with(&db, &config, now, &[notifier])
            .await
            .expect("deliver");
        assert_eq!(delivered, 0);

        let rows = SqliteReminderRepo::new(db.pool.clone())
            .list(true)
            .await
            .expect("list");
        let email = rows.iter().find(|r| r.channel == Channel::Email).unwrap();
        assert_eq!(email.status, ReminderStatus::Queued);
        assert_eq!(email.attempts, 1);
        assert!(email.last_error.as_deref().unwrap_or("").contains("relay"));
    }

    #[tokio::test]
    async fn a_due_ntfy_reminder_is_delivered_not_left_queued() {
        // Regression: delivery used to be email-only, so a configured
        // ntfy/Telegram/Discord reminder stayed queued forever.
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        let db = Db {
            pool: pool.clone(),
            path: PathBuf::from(":memory:"),
        };
        let now = Utc::now();
        SqliteReminderRepo::new(pool.clone())
            .create_idempotent(
                &ReminderInput {
                    target_type: ReminderTargetType::Goal,
                    target_id: "goal-1".into(),
                    due_at: place_me_core::dates::to_wire(now - Duration::minutes(1)),
                    channel: Channel::Ntfy,
                    status: None,
                    dedupe_key: Some("test:ntfy".into()),
                }
                .into_reminder(),
            )
            .await
            .expect("reminder");
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let notifier: Box<dyn Notifier> = Box::new(StubNotifier {
            ok: true,
            calls: calls.clone(),
            channel: Channel::Ntfy,
        });
        let delivered = deliver_due_with(&db, &Config::default(), now, &[notifier])
            .await
            .expect("deliver");
        assert_eq!(delivered, 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let rows = SqliteReminderRepo::new(pool.clone())
            .list(true)
            .await
            .expect("list");
        let row = rows.iter().find(|r| r.channel == Channel::Ntfy).unwrap();
        assert_eq!(row.status, ReminderStatus::Sent);
    }

    #[tokio::test]
    async fn a_disabled_notifier_sends_nothing() {
        let (db, mut config, now) = setup().await;
        config.notify.enabled = false;
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let notifier: Box<dyn Notifier> = Box::new(StubNotifier {
            ok: true,
            calls: calls.clone(),
            channel: Channel::Email,
        });
        let delivered = deliver_due_with(&db, &config, now, &[notifier])
            .await
            .expect("deliver");
        assert_eq!(delivered, 0);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}

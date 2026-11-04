//! Delivers due email reminders from the same worker loop as source syncs.
//!
//! In-app reminders need no delivery: the agenda reads the queued row. Email is
//! different, so this module owns the retryable send and the status update. An
//! unconfigured SMTP channel leaves rows queued rather than marking them failed,
//! because "no credentials yet" is a configuration state, not a delivery failure.

use chrono::{DateTime, Utc};

use career_os_core::config::Config;
use career_os_core::enums::{Channel, ReminderStatus};
use career_os_core::error::Error;
use career_os_db::repo_ops::SqliteReminderRepo;
use career_os_notify::{due_reminder_digest, EmailNotifier, Notifier, SendCtx};

use crate::service::Db;

/// How many due reminders one tick may attempt. Each SMTP send has its own
/// timeout, so this bound also bounds how long the worker can spend here.
const BATCH: u32 = 10;

/// Attempts before a reminder is marked failed. The worker ticks every 30 s, so
/// this is a short outage window, not an unlimited retry loop.
const MAX_ATTEMPTS: i64 = 3;

pub async fn deliver_due(db: &Db, config: &Config, now: DateTime<Utc>) -> Result<usize, Error> {
    let notifier = EmailNotifier::new(&config.notify);
    deliver_due_with(db, config, now, &notifier).await
}

async fn deliver_due_with(
    db: &Db,
    config: &Config,
    now: DateTime<Utc>,
    notifier: &dyn Notifier,
) -> Result<usize, Error> {
    if !config.notify.enabled || !notifier.is_configured() {
        return Ok(0);
    }

    let repo = SqliteReminderRepo::new(db.pool.clone());
    let due = repo
        .due_channel(now, Channel::Email, BATCH)
        .await
        .map_err(|e| Error::Internal(e.to_string()))?;
    let ctx = SendCtx {
        http: reqwest::Client::new(),
        config: config.notify.clone(),
        production: matches!(
            config.app_env,
            career_os_core::config::Environment::Production
        ),
    };

    let mut delivered = 0;
    for mut reminder in due {
        let outcome = notifier.send(&ctx, &due_reminder_digest(&reminder)).await;
        if outcome.ok {
            reminder.status = ReminderStatus::Sent;
            reminder.attempts += 1;
            reminder.last_error = None;
            repo.update(&reminder)
                .await
                .map_err(|e| Error::Internal(e.to_string()))?;
            delivered += 1;
        } else {
            let error = outcome
                .error
                .unwrap_or_else(|| "smtp send failed".to_string());
            repo.record_attempt(reminder.id, &error, MAX_ATTEMPTS)
                .await
                .map_err(|e| Error::Internal(e.to_string()))?;
            tracing::warn!(error = %error, "email reminder delivery failed");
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

    use career_os_core::enums::ReminderTargetType;
    use career_os_core::models::ReminderInput;
    use career_os_notify::{Digest, SendOutcome};

    use super::*;

    struct StubNotifier {
        ok: bool,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl Notifier for StubNotifier {
        fn channel(&self) -> Channel {
            Channel::Email
        }

        fn is_configured(&self) -> bool {
            true
        }

        async fn send(&self, _ctx: &SendCtx, _message: &Digest) -> SendOutcome {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.ok {
                SendOutcome::sent(Channel::Email, "test".into())
            } else {
                SendOutcome::failed(Channel::Email, "test".into(), "relay refused")
            }
        }
    }

    async fn setup() -> (Db, Config, DateTime<Utc>) {
        let pool = career_os_db::pool::open_in_memory().await.expect("db");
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
                    due_at: career_os_core::dates::to_wire(now - Duration::minutes(1)),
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
        let notifier = StubNotifier {
            ok: true,
            calls: AtomicUsize::new(0),
        };
        let delivered = deliver_due_with(&db, &config, now, &notifier)
            .await
            .expect("deliver");
        assert_eq!(delivered, 1);
        assert_eq!(notifier.calls.load(Ordering::SeqCst), 1);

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
        let notifier = StubNotifier {
            ok: false,
            calls: AtomicUsize::new(0),
        };
        let delivered = deliver_due_with(&db, &config, now, &notifier)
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
    async fn a_disabled_notifier_sends_nothing() {
        let (db, mut config, now) = setup().await;
        config.notify.enabled = false;
        let notifier = StubNotifier {
            ok: true,
            calls: AtomicUsize::new(0),
        };
        let delivered = deliver_due_with(&db, &config, now, &notifier)
            .await
            .expect("deliver");
        assert_eq!(delivered, 0);
        assert_eq!(notifier.calls.load(Ordering::SeqCst), 0);
    }
}

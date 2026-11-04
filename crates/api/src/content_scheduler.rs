use std::time::Duration;

use tokio::sync::broadcast::Receiver;

use career_os_core::ids::ContentScheduleId;

use crate::routes_content::GenerateInput;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(20);
const MAX_PER_TICK: i64 = 1;
const MAX_PUBLISH_PER_TICK: i64 = 2;

/// The Content Studio's own clock.
///
/// Separate from the Copilot schedule loop on purpose: a failed weekly batch
/// must not consume the slot that was meant for application preparation, and
/// the two have different retry semantics. This loop only creates drafts; it
/// never approves or publishes one.
pub async fn run(state: AppState, mut shutdown: Receiver<()>) {
    tracing::info!("content scheduler started");
    loop {
        tokio::select! {
            _ = shutdown.recv() => {
                tracing::info!("content scheduler stopping");
                return;
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        if let Err(error) = tick(&state).await {
            tracing::warn!(error = %error, "content scheduler tick failed");
        }
    }
}

async fn tick(state: &AppState) -> Result<(), String> {
    let repo = career_os_db::repo_content::SqliteContentRepo::new(state.pool.clone());
    let due = repo
        .due_schedules(state.now(), MAX_PER_TICK)
        .await
        .map_err(|error| error.to_string())?;
    for schedule in due {
        let id = ContentScheduleId::parse(&schedule.id).map_err(|error| error.to_string())?;
        let now = state.now();
        let Some(expected) = schedule.next_run_at.clone() else {
            continue;
        };
        let next = career_os_core::schedule::next_run(&schedule.cron, now, state.timezone);
        let claimed = repo
            .claim_schedule(id, &expected, next, now)
            .await
            .map_err(|error| error.to_string())?;
        if !claimed {
            continue;
        }
        let input = GenerateInput {
            brief: Some(schedule.brief.clone()),
            days: Some(7),
            platforms: None,
        };
        match crate::routes_content::generate_batch(state, input).await {
            Ok(batch) => {
                if let Err(error) = repo.record_schedule_run(id, &batch.id, now).await {
                    tracing::warn!(schedule = %schedule.id, error = %error, "could not record content batch");
                }
                tracing::info!(schedule = %schedule.name, batch = %batch.id, "content batch generated");
            }
            Err(error) => {
                let message = error.text();
                if let Err(write) = repo.record_schedule_error(id, &message, now).await {
                    tracing::warn!(schedule = %schedule.id, error = %write, "could not record content schedule error");
                }
                tracing::warn!(schedule = %schedule.name, error = %message, "content batch refused");
            }
        }
    }
    publish_due(state).await?;
    Ok(())
}

async fn publish_due(state: &AppState) -> Result<(), String> {
    let repo = career_os_db::repo_content::SqliteContentRepo::new(state.pool.clone());
    let due = repo
        .due_posts(state.now(), MAX_PUBLISH_PER_TICK)
        .await
        .map_err(|error| error.to_string())?;
    for post in due {
        let id = career_os_core::ids::ContentPostId::parse(&post.id)
            .map_err(|error| error.to_string())?;
        match crate::routes_content::publish_post(state, &post).await {
            Ok(url) => {
                if let Err(error) = repo.mark_published(id, Some(&url), state.now()).await {
                    tracing::warn!(post = %post.id, error = %error, "could not record published content");
                } else {
                    tracing::info!(post = %post.id, platform = %post.platform, url = %url, "scheduled content published");
                }
            }
            Err(error) => {
                let message = error.text();
                if let Err(write) = repo.fail_post(id, &message, state.now()).await {
                    tracing::warn!(post = %post.id, error = %write, "could not record content publish failure");
                }
                tracing::warn!(post = %post.id, platform = %post.platform, error = %message, "scheduled content refused");
            }
        }
    }
    Ok(())
}

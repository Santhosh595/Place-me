use std::time::Duration;

use tokio::sync::broadcast::Receiver;

use crate::routes_copilot::AgentRunInput;
use crate::state::AppState;

const TICK: Duration = Duration::from_secs(20);
const MAX_PER_TICK: i64 = 2;

pub async fn run(state: AppState, mut shutdown: Receiver<()>) {
    tracing::info!("agent scheduler started");
    loop {
        tokio::select! {
            _ = shutdown.recv() => {
                tracing::info!("agent scheduler stopping");
                return;
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        if let Err(error) = tick(&state).await {
            tracing::warn!(error = %error, "agent scheduler tick failed");
        }
    }
}

async fn tick(state: &AppState) -> Result<(), String> {
    let repo = career_os_db::repo_schedule::SqliteScheduleRepo::new(state.pool.clone());
    let due = repo
        .due(state.now(), MAX_PER_TICK)
        .await
        .map_err(|error| error.to_string())?;
    for schedule in due {
        let now = state.now();
        let Some(expected) = schedule.next_run_at.clone() else {
            continue;
        };
        let next = career_os_core::schedule::next_run(&schedule.cron, now, state.timezone);
        let claimed = repo
            .claim(schedule.id, &expected, next, now)
            .await
            .map_err(|error| error.to_string())?;
        if !claimed {
            continue;
        }
        let input = AgentRunInput {
            message: crate::routes_schedules::background_prompt(&schedule),
            session_id: None,
            auto_approve: false,
            exclude: schedule.exclude.clone(),
            background: true,
        };
        match crate::routes_copilot::run_task(state, input).await {
            Ok(axum::Json(run)) => {
                if let Err(error) = repo.record_run(schedule.id, &run.id.to_string(), now).await {
                    tracing::warn!(schedule = %schedule.id, error = %error, "could not record scheduled run");
                }
                tracing::info!(schedule = %schedule.name, run = %run.id, "scheduled copilot run started");
            }
            Err(error) => {
                let message = error.text();
                if let Err(write) = repo.record_error(schedule.id, &message, now).await {
                    tracing::warn!(schedule = %schedule.id, error = %write, "could not record schedule error");
                }
                tracing::warn!(schedule = %schedule.name, error = %message, "scheduled copilot run refused");
            }
        }
    }
    Ok(())
}

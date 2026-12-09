//! Background auto-update: when the Updates-page toggle is on, check
//! hourly and apply through the same detached `update.sh` path as the
//! manual button. Off by default; failures are logged, never spun on.

use std::time::Duration;

use tokio::sync::broadcast::Receiver;

use crate::state::AppState;

const TICK: Duration = Duration::from_secs(60);
const CHECK_EVERY_TICKS: u64 = 60; // hourly at a 60s tick

pub async fn run(state: AppState, mut shutdown: Receiver<()>) {
    tracing::info!("update scheduler started");
    let mut ticks: u64 = 0;
    loop {
        tokio::select! {
            _ = shutdown.recv() => {
                tracing::info!("update scheduler stopping");
                return;
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        ticks += 1;
        if ticks % CHECK_EVERY_TICKS != 0 {
            continue;
        }
        if let Err(error) = tick(&state).await {
            tracing::warn!(error = %error, "update scheduler tick failed");
        }
    }
}

async fn tick(state: &AppState) -> Result<(), String> {
    let enabled = state.auto_update.load(std::sync::atomic::Ordering::Relaxed);
    if !enabled {
        return Ok(());
    }
    let status = crate::routes_updates::collect(true, state).await;
    if status.error.is_some() || !status.available || status.behind == 0 || status.dirty {
        return Ok(());
    }
    // Reuse the manual apply path exactly (progress file, detached
    // updater, restart). A concurrent manual update surfaces as an
    // error here and is logged, not spun on.
    match crate::routes_updates::apply_inner(state).await {
        Ok(run_id) => {
            tracing::info!(run_id = %run_id, behind = status.behind, "auto-update started");
            Ok(())
        }
        Err(error) => Err(error.text()),
    }
}

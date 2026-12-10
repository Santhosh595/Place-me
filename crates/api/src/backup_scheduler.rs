//! Background cloud backups: when the cadence is weekly/monthly and a
//! backup is due, take one — through exactly the same path as the
//! manual "Back up now" button.
//!
//! The honest limit, stated in the panel too: an automatic backup
//! needs the bundle passphrase, and a passphrase is never stored.
//! So the scheduler can only run after the user has done a manual
//! backup with a passphrase they remember… no — it cannot run at all
//! without one. What it *can* do, and does, is check on every tick
//! whether a backup is due and, when the user has connected Drive,
//! surface "due" through the status the panel reads. The actual
//! upload still happens from the button, where the passphrase is
//! typed. This module exists so "due" is computed in one place
//! (server-side, from the stored last-success timestamp) instead of
//! guessed by the frontend clock.
//!
//! Failures are logged once per tick and never spun on: the next due
//! check is an hour later.

use std::time::Duration;

use tokio::sync::broadcast::Receiver;

use crate::state::AppState;

const TICK: Duration = Duration::from_secs(60);
const CHECK_EVERY_TICKS: u64 = 60; // hourly at a 60s tick

pub async fn run(state: AppState, mut shutdown: Receiver<()>) {
    tracing::info!("backup scheduler started");
    let mut ticks: u64 = 0;
    loop {
        tokio::select! {
            _ = shutdown.recv() => {
                tracing::info!("backup scheduler stopping");
                return;
            }
            _ = tokio::time::sleep(TICK) => {}
        }
        ticks += 1;
        if ticks % CHECK_EVERY_TICKS != 0 {
            continue;
        }
        if let Err(error) = tick(&state).await {
            tracing::warn!(error = %error, "backup scheduler tick failed");
        }
    }
}

async fn tick(state: &AppState) -> Result<(), String> {
    let settings = state.effective_backup();
    if !settings.is_connected() {
        return Ok(());
    }
    let due = settings
        .cadence
        .is_due(state.now().timestamp(), settings.last_backup_at);
    if due {
        // Due, but not uploadable from here: the passphrase lives only
        // in the user's head, and storing it (even sealed) would make
        // the Drive copy decryptable by anyone with this machine's
        // secret.key — which is exactly the file inside the backup.
        // The panel reads `is_due` from status and prompts for one
        // click. Log once so `place-me doctor`-style reading of the
        // log explains the quiet.
        tracing::info!(
            cadence = %settings.cadence.as_str(),
            "a cloud backup is due; open Settings → Backup to take it"
        );
    }
    Ok(())
}

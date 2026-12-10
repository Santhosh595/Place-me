//! The serve loop: bind a socket, serve until told to stop, then drain.
//!
//! Kept separate from the router so the router stays a pure function of state and
//! remains testable with `tower::ServiceExt` alone, with no socket involved.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;

use place_me_db::DbError;
use tokio::net::TcpListener;

/// How long in-flight requests get to finish after a shutdown signal.
const SHUTDOWN_GRACE_SECS: u64 = 10;

/// Binds `addr` and serves until `shutdown` resolves.
///
/// Binding happens before this returns a handle, so a port clash is reported as an
/// error to the caller rather than as a silently dead process. That distinction
/// matters in a container: a failed bind that looks like success is how you get a
/// health check that passes while nothing is listening.
pub async fn serve(
    router: Router,
    addr: SocketAddr,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| ServeError::Bind { addr, source: e })?;

    let local = listener
        .local_addr()
        .map_err(|e| ServeError::Bind { addr, source: e })?;

    tracing::info!(%local, "listening");
    println!("place-me listening on http://{local}");

    // `with_connect_info` is required, not optional: the auth middleware decides
    // whether a request came from loopback by reading the peer address out of the
    // request extensions, and without this every request would look like it arrived
    // from nowhere and be refused.
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
    .map_err(|e| ServeError::Serve(e.to_string()))
}

/// A future that completes when the process is asked to stop.
///
/// SIGINT for Ctrl-C, SIGTERM for a container stop or a `systemctl restart`. Both
/// must be handled: a service that ignores SIGTERM gets SIGKILLed after the
/// platform's grace period, which kills in-flight requests mid-write.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            // Without this handler the process is killed outright rather than
            // draining, which is the same as ignoring SIGTERM.
            Err(e) => {
                tracing::warn!(error = %e, "could not install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => tracing::info!("SIGINT received"),
        () = terminate => tracing::info!("SIGTERM received"),
    }

    eprintln!("shutting down, draining in-flight requests (up to {SHUTDOWN_GRACE_SECS}s) ...");
}

/// Runs left `running` by a previous process cannot still be alive.
async fn interrupt_agent_runs(state: &crate::state::AppState) {
    let repo = state.agent_repo();
    match repo
        .interrupt_running(
            state.now(),
            "the server restarted while this task was running",
        )
        .await
    {
        Ok(0) => {}
        Ok(count) => tracing::warn!(count, "marked interrupted agent runs"),
        Err(error) => tracing::warn!(error = %error, "could not reconcile agent runs"),
    }
}

/// Attaches the data directory so the optional app lock can find its file.
///
/// A missing directory is not fatal here: the database is already open, and the
/// lock endpoints report "not configured" rather than taking the whole service
/// down.
fn with_data_dir(
    state: crate::state::AppState,
    config: &place_me_core::config::Config,
) -> crate::state::AppState {
    match config.resolve_data_dir() {
        Ok(dir) => state.with_data_dir(dir),
        Err(error) => {
            tracing::warn!(%error, "app lock is unavailable because the data directory could not be resolved");
            state
        }
    }
}

/// Remote mode must never come up open.
///
/// With a public origin configured (Tailscale Serve in front), the peer is
/// always loopback and the Host is the public name, so the loopback fallback
/// in auth would either refuse everything or — worse — the operator would
/// "fix" it by disabling the lock. Refuse at boot instead, naming both ways
/// to authenticate. Checked here, where the data dir (and therefore the lock
/// file) has been resolved, because config validation cannot see the lock.
fn refuse_open_remote(
    state: &crate::state::AppState,
    config: &place_me_core::config::Config,
) -> Result<(), ServeError> {
    if state.effective_public_origin().is_none() {
        return Ok(());
    }
    let has_key = config
        .secrets
        .api_key
        .as_deref()
        .map(str::trim)
        .is_some_and(|k| !k.is_empty());
    if has_key || crate::app_lock::is_enabled(state) {
        return Ok(());
    }
    Err(ServeError::Serve(
        "PLACE_ME_PUBLIC_ORIGIN is set but neither an app-lock password nor API_KEY \
         is configured; refusing to start exposed without authentication. \
         Set a password in Settings → Security, or set API_KEY."
            .into(),
    ))
}

/// Runs the full service: open the database, build state, serve.
///
/// This is the function `place-me start` calls. The pieces it assembles all exist
/// and are tested individually; this is the wiring that was missing.
pub async fn run(
    config: Arc<place_me_core::config::Config>,
    pool: sqlx::SqlitePool,
    addr: SocketAddr,
) -> Result<(), ServeError> {
    let state = with_data_dir(
        crate::state::AppState::new(config.clone(), pool).with_environment(config.app_env),
        &config,
    );
    refuse_open_remote(&state, &config)?;
    interrupt_agent_runs(&state).await;
    if let Some(cfg) = crate::routes_settings::load_sealed_notify(&state).await {
        state.set_notify(cfg);
    }
    if let Some(settings) = crate::routes_backup::load_sealed_backup(&state).await {
        state.set_backup(settings);
    }

    let app = crate::router::router(state).layer(
        // Applied last so it wraps the whole stack, including the fallback.
        tower_http::compression::CompressionLayer::new()
            .br(true)
            .gzip(true)
            .zstd(true),
    );

    serve(app, addr, shutdown_signal()).await
}

/// Serves with a background runner attached.
///
/// The two share one shutdown signal, so Ctrl-C drains in-flight requests and stops
/// the worker together. If they were independent, a job could be interrupted
/// mid-write while the server was already reporting itself as down.
pub async fn run_with_worker(
    config: Arc<place_me_core::config::Config>,
    pool: sqlx::SqlitePool,
    addr: SocketAddr,
    worker: Arc<dyn BackgroundRunner>,
) -> Result<(), ServeError> {
    let state = with_data_dir(
        crate::state::AppState::new(config.clone(), pool).with_environment(config.app_env),
        &config,
    );
    refuse_open_remote(&state, &config)?;
    interrupt_agent_runs(&state).await;
    if let Some(cfg) = crate::routes_settings::load_sealed_notify(&state).await {
        state.set_notify(cfg);
    }
    if let Some(settings) = crate::routes_backup::load_sealed_backup(&state).await {
        state.set_backup(settings);
    }
    if let Ok(persisted) =
        place_me_db::repo_preferences::SqlitePreferencesRepo::new(state.pool.clone())
            .auto_update()
            .await
    {
        if persisted {
            state
                .auto_update
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    let scheduler_state = state.clone();
    let digest_scheduler_state = state.clone();
    let update_scheduler_state = state.clone();
    let backup_scheduler_state = state.clone();
    let app = crate::router::router(state).layer(
        tower_http::compression::CompressionLayer::new()
            .br(true)
            .gzip(true)
            .zstd(true),
    );

    // One broadcast, two receivers: whichever stops first cancels the other.
    // `tx`/`rx` are the sender and a receiver used only to keep the channel open;
    // each task takes its own `subscribe()`.
    let (tx, _rx) = tokio::sync::broadcast::channel::<()>(4);

    let worker_task = {
        let rx = tx.subscribe();
        let worker = Arc::clone(&worker);
        tokio::spawn(async move {
            let _ = worker.run_until(Box::pin(shutdown_rx(rx))).await;
        })
    };

    let scheduler_task = {
        let rx = tx.subscribe();
        tokio::spawn(async move {
            crate::agent_scheduler::run(scheduler_state, rx).await;
        })
    };

    let digest_scheduler_task = {
        let rx = tx.subscribe();
        tokio::spawn(async move {
            crate::digest_scheduler::run(digest_scheduler_state, rx).await;
        })
    };

    let update_scheduler_task = {
        let rx = tx.subscribe();
        tokio::spawn(async move {
            crate::update_scheduler::run(update_scheduler_state, rx).await;
        })
    };

    let backup_scheduler_task = {
        let rx = tx.subscribe();
        tokio::spawn(async move {
            crate::backup_scheduler::run(backup_scheduler_state, rx).await;
        })
    };

    let server = tokio::spawn({
        let rx = tx.subscribe();
        async move { serve(app, addr, shutdown_rx(rx)).await }
    });

    let result = server.await;

    // Tell the worker to stop and wait for it, so a job is not abandoned
    // half-written while the process is exiting.
    let _ = tx.send(());
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS),
        worker_task,
    )
    .await;
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS),
        scheduler_task,
    )
    .await;
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS),
        digest_scheduler_task,
    )
    .await;
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS),
        update_scheduler_task,
    )
    .await;
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(SHUTDOWN_GRACE_SECS),
        backup_scheduler_task,
    )
    .await;

    result.map_err(|e| ServeError::Serve(e.to_string()))?
}

/// Resolves when the process is asked to stop, or when `rx` fires.
///
/// Both halves matter: on a real Ctrl-C the OS signal arrives, and on an internal
/// shutdown the broadcast arrives. Waiting on only one would hang the other.
async fn shutdown_rx(mut rx: tokio::sync::broadcast::Receiver<()>) {
    tokio::select! {
        () = shutdown_signal() => {}
        _ = rx.recv() => {}
    }
}

/// The background runner, as seen by the server.
///
/// Declared here so the server can start and stop the worker without depending on
/// the crate that implements it: `cli` depends on `api`, not the reverse.
#[async_trait::async_trait]
pub trait BackgroundRunner: Send + Sync {
    /// Runs until `shutdown` resolves.
    ///
    /// Takes a boxed future rather than `impl Future`: a method with `impl Trait` in
    /// argument position is not dyn-compatible, and this has to be usable as
    /// `dyn BackgroundRunner` so the server does not depend on the crate that
    /// implements it.
    async fn run_until(
        &self,
        shutdown: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>,
    );
}

/// A failure to start serving, as distinct from a failure to handle a request.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("could not bind {addr}: {source}")]
    Bind {
        addr: SocketAddr,
        #[source]
        source: std::io::Error,
    },
    #[error("the server stopped unexpectedly: {0}")]
    Serve(String),
    #[error(transparent)]
    Db(#[from] DbError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn binding_a_port_already_in_use_is_an_error_not_a_silent_death() {
        // A failed bind reported as success is how a health check passes while
        // nothing is listening.
        let first = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let taken = first.local_addr().expect("addr");

        let result = serve(axum::Router::new(), taken, async {
            std::future::pending::<()>().await
        })
        .await;

        assert!(matches!(result, Err(ServeError::Bind { .. })));
    }

    #[tokio::test]
    async fn port_zero_resolves_to_a_real_port() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        assert_ne!(addr.port(), 0, "the OS must assign a real port");
    }

    #[tokio::test]
    async fn a_public_origin_without_any_auth_is_refused() {
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        let config = place_me_core::config::Config {
            public_origin: Some("https://pc.example.ts.net".into()),
            ..place_me_core::config::Config::default()
        };
        let state = crate::state::AppState::new(std::sync::Arc::new(config.clone()), pool);
        let err = refuse_open_remote(&state, &config).expect_err("must refuse");
        assert!(err.to_string().contains("PUBLIC_ORIGIN"), "{err}");

        // An API key satisfies the guard on its own.
        let keyed = place_me_core::config::Config {
            secrets: place_me_core::config::Secrets {
                api_key: Some("a-long-random-key".into()),
                ..config.secrets.clone()
            },
            ..config.clone()
        };
        let state =
            crate::state::AppState::new(std::sync::Arc::new(keyed.clone()), state.pool.clone());
        assert!(refuse_open_remote(&state, &keyed).is_ok());

        // No public origin: the guard is inert (loopback install).
        let local = place_me_core::config::Config::default();
        let state =
            crate::state::AppState::new(std::sync::Arc::new(local.clone()), state.pool.clone());
        assert!(refuse_open_remote(&state, &local).is_ok());
    }

    #[tokio::test]
    async fn a_wizard_origin_without_any_auth_is_refused_at_boot() {
        // C1: the persisted wizard origin must trip the same boot refusal
        // as a config origin, even when boot config has none.
        let pool = place_me_db::pool::open_in_memory().await.expect("db");
        let config = place_me_core::config::Config::default();
        let state = crate::state::AppState::new(std::sync::Arc::new(config.clone()), pool);
        state.set_public_origin(Some("https://pc.example.ts.net".into()));
        assert!(refuse_open_remote(&state, &config).is_err());
    }

    #[tokio::test]
    async fn serving_stops_when_the_shutdown_future_resolves() {
        // The loop must exit on signal, not hang: a service that cannot drain is a
        // service that gets SIGKILLed with requests in flight.
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let app = axum::Router::new().route("/ping", axum::routing::get(|| async { "pong" }));

        let handle = tokio::spawn(serve(app, "127.0.0.1:0".parse().expect("addr"), async {
            let _ = rx.await;
        }));

        // Give the listener a moment to bind before asking it to stop.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let _ = tx.send(());

        let result = tokio::time::timeout(std::time::Duration::from_secs(5), handle)
            .await
            .expect("serve must return promptly, not hang")
            .expect("join");

        assert!(result.is_ok(), "{result:?}");
    }
}

//! Shared application state and the service layer handlers call into.
//!
//! Every handler receives `State<AppState>`. Holding repositories here rather than
//! constructing them per request keeps the pool shared and makes it impossible for
//! one route to quietly use a different database than another.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::FromRef;

use place_me_core::config::{Config, Environment};

/// What the API needs to serve a request.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub environment: Environment,
    /// The shared pool. Constructed once at boot.
    pub pool: sqlx::SqlitePool,
    /// Resolved from `config.timezone`; date maths happens in this zone.
    pub timezone: chrono_tz::Tz,
    /// Set when the background runner is attached, so `/health` can report it.
    pub runner_attached: Arc<std::sync::atomic::AtomicBool>,
    /// One client for every outbound request.
    ///
    /// Shared deliberately: a client holds a connection pool, and building one per
    /// request would discard keep-alive connections and leak sockets.
    pub http: reqwest::Client,
    /// Per-client rate-limit buckets, shared with the middleware.
    ///
    /// `Arc` because `AppState` is cloned into every router layer and a `Mutex`
    /// cannot be cloned. On the state rather than a global so tests each get a clean
    /// limiter without a process-wide reset, and so two servers in one process do not
    /// share a caller's budget.
    pub(crate) limiters: std::sync::Arc<crate::middleware::Limiters>,
    /// Per-domain trust-intelligence cache, shared process-wide.
    ///
    /// On the state rather than in a global so the 24h TTL is per server instance
    /// and tests get a clean cache without a reset.
    pub trust_cache: place_me_trust::DomainCache,
    /// Optional third-party reputation lookups, resolved once at boot from the env.
    pub trust_reputation: place_me_trust::ReputationProviders,
    /// Where this install keeps its files. `None` in unit tests that never touch
    /// the disk; the server always sets it.
    pub data_dir: Option<PathBuf>,
    /// The optional whole-app password gate. Process memory only: restarting
    /// the server locks the app again.
    pub lock: Arc<std::sync::Mutex<crate::app_lock::AppLock>>,
    /// Persisted auto-update toggle, mirrored in memory so the update
    /// scheduler never hits SQLite on every tick. Seeded from
    /// `user_preferences.auto_update` at boot (see `with_data_dir`).
    pub auto_update: Arc<std::sync::atomic::AtomicBool>,
    /// In-app Update-now permission. Env at boot, or flipped by the
    /// Updates-page button (`POST /updates/self-update`). Never persisted:
    /// a restart returns to the boot value.
    pub self_update: Arc<std::sync::atomic::AtomicBool>,
    /// Explicit tailscale binary for phone-setup probes. `None` in
    /// production (resolved from env/PATH/known paths); tests point this at
    /// a fake so CI never touches a real tunnel.
    pub tailscale_bin: Option<PathBuf>,
    /// Master key sealing provider API keys at rest (see
    /// `place_me_db::secret_box`). Loaded from `<data_dir>/secret.key`
    /// when a data dir is set; ephemeral (per-process) otherwise.
    pub secret_key: Vec<u8>,
    /// Live public-origin override written by the phone-setup wizard.
    /// Outer `None` = no override (boot config rules); `Some(None)` =
    /// explicitly cleared — distinct because a persisted origin must be
    /// able to disappear at runtime without editing boot config.
    pub public_origin_override: Arc<std::sync::RwLock<Option<Option<String>>>>,
    /// Live notification-config override written by Settings → Notifications.
    /// `None` = no override (boot config rules); `Some(cfg)` = the sealed
    /// DB settings merged over boot config. Every sender must read
    /// `effective_notify()` so saves take effect immediately.
    pub notify_override: Arc<std::sync::RwLock<Option<place_me_core::config::NotifyConfig>>>,
    /// Live phone-setup children (login/install/operator), keyed by phase.
    /// Holding the handles lets a new attempt kill/reap the old child
    /// instead of orphaning it (review I1/I6).
    pub phone_children:
        Arc<std::sync::Mutex<std::collections::HashMap<String, tokio::process::Child>>>,
    /// Login dedupe flag: set before spawn, cleared by the supervisor on
    /// reap/timeout. Separate from the child map so the second-click
    /// check never races handle registration.
    pub login_running: Arc<std::sync::atomic::AtomicBool>,
    /// Live cloud-backup settings (Settings → Backup), decoded from the
    /// sealed DB blob at boot and after every save, so the scheduler
    /// and the status endpoint never re-read SQLite. `None` = never
    /// configured (same meaning as an absent blob).
    pub backup_override: Arc<std::sync::RwLock<Option<place_me_core::backup::BackupSettings>>>,
    /// Short-lived Google access token minted from the refresh token.
    /// Memory only, with its expiry: an access token lives about an
    /// hour, so persisting it would only ever re-read an expired value.
    pub google_access: Arc<std::sync::Mutex<Option<(String, i64)>>>,
    /// Semaphore held while a cloud backup upload runs, so a manual
    /// click and the scheduler tick cannot both upload at once.
    pub backup_running: Arc<tokio::sync::Semaphore>,
    /// Single-use OAuth `state` values for an in-flight Google sign-in.
    /// A set is enough: the value is random, expires with the pool, and
    /// is consumed on the callback.
    pub oauth_states: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
}

impl AppState {
    pub fn new(config: Arc<Config>, pool: sqlx::SqlitePool) -> Self {
        let timezone: chrono_tz::Tz = config.timezone.parse().unwrap_or(chrono_tz::UTC);
        Self {
            config,
            environment: Environment::Development,
            pool,
            timezone,
            runner_attached: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            limiters: std::sync::Arc::new(crate::middleware::new_limiters()),
            trust_cache: place_me_trust::DomainCache::new(),
            trust_reputation: place_me_trust::ReputationProviders::from_env(),
            data_dir: None,
            tailscale_bin: None,
            secret_key: place_me_db::secret_box::ephemeral_key().unwrap_or_default(),
            public_origin_override: Arc::new(std::sync::RwLock::new(None)),
            notify_override: Arc::new(std::sync::RwLock::new(None)),
            phone_children: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            login_running: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            backup_override: Arc::new(std::sync::RwLock::new(None)),
            google_access: Arc::new(std::sync::Mutex::new(None)),
            backup_running: Arc::new(tokio::sync::Semaphore::new(1)),
            oauth_states: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            lock: Arc::new(std::sync::Mutex::new(crate::app_lock::AppLock::default())),
            auto_update: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            self_update: Arc::new(std::sync::atomic::AtomicBool::new(
                crate::routes_updates::env_self_update(),
            )),
            http: reqwest::Client::builder()
                // Bound the connect phase so a dead upstream fails in seconds rather
                // than holding a request open until the OS gives up.
                .connect_timeout(std::time::Duration::from_secs(10))
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .unwrap_or_default(),
        }
    }

    pub fn with_environment(mut self, env: Environment) -> Self {
        self.environment = env;
        self
    }

    /// Points the state at a data directory and loads the app-lock file, if one
    /// exists. The server calls this; tests that exercise the lock opt in.
    /// Also seeds the live origin from the wizard-persisted file when boot
    /// config has none, so a wizard-published address survives restarts.
    pub fn with_data_dir(mut self, dir: PathBuf) -> Self {
        if let Ok(key) = place_me_db::secret_box::load_or_create_key(&dir) {
            self.secret_key = key;
        }
        self.data_dir = Some(dir.clone());
        crate::app_lock::reload(&self);
        // Sealed notification settings are seeded async at boot
        // (server.rs) because with_data_dir is sync.
        if self.config.public_origin.is_none() {
            if let Some(origin) = crate::phone_setup::read_persisted_origin(&dir) {
                self.set_public_origin(Some(origin));
            }
        }
        self
    }

    /// Reads the sealed notification blob (raw stored string), if any.
    pub async fn pool_pool_sealed_notify(&self) -> Result<Option<String>, place_me_db::DbError> {
        let repo = place_me_db::repo_preferences::SqlitePreferencesRepo::new(self.pool.clone());
        Ok(repo.get().await?.notification_settings)
    }

    /// Live cloud-backup settings: the in-memory decoded copy when
    /// seeded, else the defaults (never configured). Every backup
    /// reader goes through here so a save applies immediately, in this
    /// process, without a restart.
    pub fn effective_backup(&self) -> place_me_core::backup::BackupSettings {
        match self.backup_override.read() {
            Ok(guard) => guard.clone().unwrap_or_default(),
            Err(_) => place_me_core::backup::BackupSettings::default(),
        }
    }

    pub fn set_backup(&self, settings: place_me_core::backup::BackupSettings) {
        if let Ok(mut guard) = self.backup_override.write() {
            *guard = Some(settings);
        }
    }

    /// The agent repository bound to this state's secret key. Every
    /// route must build the repo through here (never `::new` with a
    /// fresh ephemeral key), or sealed provider keys become unreadable.
    pub fn agent_repo(&self) -> place_me_db::repo_agent::SqliteAgentRepo {
        place_me_db::repo_agent::SqliteAgentRepo::with_key(
            self.pool.clone(),
            self.secret_key.clone(),
        )
    }

    /// The effective public origin: wizard override when set, else boot
    /// config. Every reader (Host trust, CSRF allowlist, HSTS, cookie
    /// `Secure`, remote-access status) goes through here so publish and
    /// unpublish take effect in the same process, immediately.
    pub fn effective_public_origin(&self) -> Option<String> {
        match self.public_origin_override.read() {
            Ok(guard) => match &*guard {
                Some(v) => v.clone(),
                None => self.config.public_origin.clone(),
            },
            Err(_) => self.config.public_origin.clone(),
        }
    }

    /// Set (or, with `None`, clear) the live public origin. Publishing
    /// flips `Secure` on for new session cookies; clearing instantly
    /// 403s browsers arriving on the old ts.net origin — both intended.
    pub fn set_public_origin(&self, origin: Option<String>) {
        if let Ok(mut guard) = self.public_origin_override.write() {
            *guard = Some(origin);
        }
    }

    /// Effective notification config: Settings override when present,
    /// else boot config. The one reader every sender must use.
    pub fn effective_notify(&self) -> place_me_core::config::NotifyConfig {
        match self.notify_override.read() {
            Ok(guard) => match &*guard {
                Some(cfg) => cfg.clone(),
                None => self.config.notify.clone(),
            },
            Err(_) => self.config.notify.clone(),
        }
    }

    pub fn set_notify(&self, cfg: place_me_core::config::NotifyConfig) {
        if let Ok(mut guard) = self.notify_override.write() {
            *guard = Some(cfg);
        }
    }

    /// Today's date in the user's zone.
    ///
    /// Every date-boundary decision goes through here rather than `Utc::now()`:
    /// an event at 02:00 IST is the previous day in UTC, and a streak that
    /// disagrees with its own heatmap is a bug the user reports as "the app is
    /// wrong".
    pub fn today(&self) -> chrono::NaiveDate {
        self.clock().today()
    }

    pub fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.clock().now()
    }

    /// The one clock every date calculation reads (A1/A2).
    ///
    /// Built from `APP_REF_DATE` when that is set and this is a debug build, so
    /// tests are deterministic without production being able to be. Everything
    /// that needs "now" or "today" goes through here rather than calling
    /// `Utc::now()` itself -- a second call site is a second answer.
    /// The one way to read activity numbers (A5).
    ///
    /// Every endpoint that reports a streak, an active-day count or a per-source
    /// total gets its numbers from here, so "the dashboard and Progress agree" is a
    /// structural property rather than a convention. Adding a method here would let
    /// a new endpoint bypass the flag filtering in `repo_activity`, so the
    /// constructor is deliberately the only way to build one.
    pub fn activity(&self) -> crate::activity_query::ActivityQuery {
        crate::activity_query::ActivityQuery::new(
            place_me_db::repo_activity::SqliteActivityRepo::new(self.pool.clone()),
            self.today(),
        )
    }

    pub fn clock(&self) -> place_me_core::clock::ReferenceClock {
        place_me_core::clock::ReferenceClock::from_env(self.timezone)
    }
}

impl FromRef<AppState> for Environment {
    fn from_ref(state: &AppState) -> Self {
        state.environment
    }
}

impl FromRef<AppState> for chrono_tz::Tz {
    fn from_ref(state: &AppState) -> Self {
        state.timezone
    }
}

/// A health check result.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
    pub database: &'static str,
    /// Present once the background runner is attached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runner: Option<&'static str>,
}

/// Serves `GET /health` and `GET /ready`.
///
/// These are deliberately cheap: no source healthchecks, no feed pings. A probe
/// that does real I/O becomes a load generator the moment anyone deploys more than
/// one instance.
pub async fn health(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Result<axum::Json<Health>, crate::error::ApiError> {
    // One trivial query proves the database is reachable and the schema applied,
    // without reading a single table's contents.
    let database = match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => "ok",
        Err(_) => "unavailable",
    };

    let ok = database == "ok";
    let health = Health {
        status: if ok { "ok" } else { "degraded" },
        version: env!("CARGO_PKG_VERSION"),
        database,
        runner: state
            .runner_attached
            .load(std::sync::atomic::Ordering::Relaxed)
            .then_some("attached"),
    };

    // A failing database is a 503 so a load balancer stops routing to this
    // instance, rather than a 200 that sends traffic to a broken backend.
    if !ok {
        return Err(
            crate::error::ApiError::from(place_me_core::error::Error::Internal(
                "database is unreachable".into(),
            ))
            .with_status(axum::http::StatusCode::SERVICE_UNAVAILABLE),
        );
    }

    Ok(axum::Json(health))
}

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use career_os_core::config::Config;
use career_os_core::ids::ApplicationId;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{0}")]
    Unavailable(String),
    #[error("{0}")]
    Message(String),
}

impl BridgeError {
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

struct Worker {
    child: Child,
    port: u16,
    token: String,
}

#[derive(Clone)]
pub struct BrowserBridge {
    worker: Arc<Mutex<Option<Worker>>>,
    http: reqwest::Client,
}

impl Default for BrowserBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserBridge {
    /// The one bridge a process uses.
    ///
    /// The background preparation handler runs inside the same server process as
    /// the HTTP routes. If it built its own bridge, dropping that temporary state
    /// would kill the Chrome worker and close the draft the reader is meant to
    /// finish. A shared bridge keeps one worker and one lifetime for both paths.
    pub fn shared() -> Self {
        static SHARED: std::sync::OnceLock<BrowserBridge> = std::sync::OnceLock::new();
        SHARED.get_or_init(Self::new).clone()
    }

    pub fn new() -> Self {
        Self {
            worker: Arc::new(Mutex::new(None)),
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(120))
                .build()
                .unwrap_or_default(),
        }
    }

    pub async fn call(
        &self,
        config: &Config,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, BridgeError> {
        let mut guard = self.worker.lock().await;
        if guard.is_none() {
            *guard = Some(spawn_worker(config).await?);
        }
        let worker = guard.as_ref().expect("worker was just created");
        let url = format!("http://127.0.0.1:{}{path}", worker.port);
        let mut request = self
            .http
            .request(method.parse().unwrap_or(reqwest::Method::GET), &url)
            .header("x-career-os-token", &worker.token);
        if let Some(value) = &body {
            request = request.json(value);
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                *guard = None;
                return Err(BridgeError::Unavailable(format!(
                    "the local browser worker is not responding: {error}"
                )));
            }
        };
        let status = response.status();
        let bytes = response.bytes().await.map_err(|error| {
            BridgeError::Unavailable(format!(
                "the browser worker response was unreadable: {error}"
            ))
        })?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            let message = value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("the browser worker refused the request")
                .to_string();
            return Err(BridgeError::Message(message));
        }
        Ok(value)
    }

    pub async fn bytes(&self, config: &Config, path: &str) -> Result<Vec<u8>, BridgeError> {
        let mut guard = self.worker.lock().await;
        if guard.is_none() {
            *guard = Some(spawn_worker(config).await?);
        }
        let worker = guard.as_ref().expect("worker was just created");
        let url = format!("http://127.0.0.1:{}{path}", worker.port);
        let response = self
            .http
            .get(url)
            .header("x-career-os-token", &worker.token)
            .send()
            .await
            .map_err(|error| {
                BridgeError::Unavailable(format!(
                    "the local browser worker is not responding: {error}"
                ))
            })?;
        if !response.status().is_success() {
            return Err(BridgeError::Message("screenshot not found".into()));
        }
        response
            .bytes()
            .await
            .map(|bytes| bytes.to_vec())
            .map_err(|error| BridgeError::Unavailable(error.to_string()))
    }
}

async fn spawn_worker(config: &Config) -> Result<Worker, BridgeError> {
    let data_dir = config
        .resolve_data_dir()
        .map_err(|error| BridgeError::Unavailable(format!("data directory: {error}")))?;
    let script = worker_script();
    let node = std::env::var("CAREER_OS_NODE").unwrap_or_else(|_| "node".to_string());
    let token = format!("{}{}", ApplicationId::new(), ApplicationId::new());
    let mut command = Command::new(node);
    command
        .arg(&script)
        .env("CAREER_OS_DATA_DIR", &data_dir)
        .env("CAREER_OS_BROWSER_TOKEN", &token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|error| {
        BridgeError::Unavailable(format!(
            "could not start the local browser worker with node: {error}. Install Node and playwright-core, then retry"
        ))
    })?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BridgeError::Unavailable("the browser worker has no stdout".into()))?;
    let mut lines = BufReader::new(stdout).lines();
    let line = tokio::time::timeout(Duration::from_secs(20), lines.next_line())
        .await
        .map_err(|_| BridgeError::Unavailable("the browser worker did not start in time".into()))?
        .map_err(|error| BridgeError::Unavailable(format!("browser worker startup: {error}")))?
        .ok_or_else(|| {
            BridgeError::Unavailable("the browser worker exited during startup".into())
        })?;
    let ready = line
        .strip_prefix("CAREER_OS_BROWSER_READY ")
        .ok_or_else(|| {
            BridgeError::Unavailable("the browser worker sent an unexpected greeting".into())
        })?;
    let ready: Value = serde_json::from_str(ready)
        .map_err(|error| BridgeError::Unavailable(format!("browser worker greeting: {error}")))?;
    let port = ready
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|port| u16::try_from(port).ok())
        .ok_or_else(|| {
            BridgeError::Unavailable("the browser worker did not report a port".into())
        })?;
    Ok(Worker { child, port, token })
}

fn worker_script() -> PathBuf {
    if let Some(path) = std::env::var_os("CAREER_OS_BROWSER_WORKER") {
        return PathBuf::from(path);
    }
    let current = Path::new("browser").join("worker.mjs");
    if current.exists() {
        return current;
    }
    PathBuf::from("/opt/career-os/browser/worker.mjs")
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

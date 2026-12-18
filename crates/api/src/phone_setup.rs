//! Settings → Phone access probes: what is this machine's real phone-setup
//! state right now?
//!
//! Every field is *detected*, never remembered: installed is asked of the
//! `tailscale` binary, signed-in of its status JSON, published of
//! `tailscale serve status`, the frontend port of `run.ports`. A probe that
//! cannot answer lands in `unknown` instead of guessing — the Settings card
//! shows "couldn't check" for that step rather than a false green tick.
//!
//! The action handlers (install/login/publish/unpublish) live here too:
//! they spawn the same CLI the operator would type, detached, and status
//! re-detection is the completion signal (the Updates-page pattern).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

use crate::state::AppState;

/// How long a probe may take before it counts as "couldn't check".
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// The wizard's step state. `password` means some authentication exists
/// (app-lock password or API key), matching the boot refusal rule.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneSteps {
    pub password: bool,
    pub tailscale_installed: bool,
    pub tailscale_signed_in: bool,
    pub serve_published: bool,
    /// This OS user may write serve config (`tailscale debug prefs`
    /// OperatorUser matches). Without it serve commands fail Access
    /// denied — measured live 2026-12-07.
    pub operator: bool,
    pub frontend_port: Option<u16>,
    pub serve_port: Option<u16>,
    pub device_name: Option<String>,
    pub tailnet: Option<String>,
    /// `environment` (env var, wins over everything), `config` (boot
    /// config), `wizard` (data-dir file this feature writes), `none`.
    pub origin_source: String,
    pub login_url: Option<String>,
    /// Probe names that could not answer: `installed`, `status`, `serve`,
    /// `frontend_port`.
    pub unknown: Vec<String>,
}

impl Default for PhoneSteps {
    fn default() -> Self {
        Self {
            password: false,
            tailscale_installed: false,
            tailscale_signed_in: false,
            serve_published: false,
            operator: false,
            frontend_port: None,
            serve_port: None,
            device_name: None,
            tailnet: None,
            origin_source: "none".to_string(),
            login_url: None,
            unknown: Vec::new(),
        }
    }
}

/// Which tailscale binary to run: state override (tests) → env override →
/// PATH → known Windows install path. A long-running server's PATH is
/// frozen at launch, so a just-installed Tailscale would otherwise stay
/// invisible until the app restarts.
pub fn tailscale_bin(state: &AppState) -> PathBuf {
    if let Some(path) = &state.tailscale_bin {
        return path.clone();
    }
    if let Ok(path) = std::env::var("PLACE_ME_TAILSCALE_BIN") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    if which_tailscale_on_path() {
        return PathBuf::from("tailscale");
    }
    let known = PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe");
    if known.is_file() {
        return known;
    }
    PathBuf::from("tailscale")
}

fn which_tailscale_on_path() -> bool {
    // Existence check without spawning: scan PATH ourselves so a missing
    // binary costs no process and no timeout.
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    let exe = if cfg!(windows) {
        "tailscale.exe"
    } else {
        "tailscale"
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(exe).is_file())
}

/// Run a command, capturing stdout. Argv only — never a shell string, so a
/// value from config can never become command syntax.
pub(crate) async fn run_capture(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    let output = tokio::time::timeout(
        timeout,
        tokio::process::Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| format!("{} {} timed out", program.display(), args.join(" ")))?
    .map_err(|e| format!("could not run {}: {e}", program.display()))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{} {} exited {}: {}",
            program.display(),
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// `(dns_name, magic_suffix)` from `tailscale status --json`. The DNS name
/// arrives with a trailing dot; the origin we persist never has one.
pub fn parse_status_json(raw: &str) -> Option<(String, String)> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let dns = value.get("Self")?.get("DNSName")?.as_str()?;
    let suffix = value.get("MagicDNSSuffix")?.as_str()?;
    let dns = dns.trim_end_matches('.').to_string();
    if dns.is_empty() || suffix.is_empty() {
        return None;
    }
    Some((dns, suffix.to_string()))
}

/// The local port `tailscale serve status` proxies to, from either its
/// `--json` form or its text form (`|-- / proxy http://127.0.0.1:3000`).
/// This only reports; `probe` decides published-ness by comparing ports.
/// Kept for fixtures/back-compat; probe uses the host-aware variant.
pub fn parse_serve_status(raw: &str) -> Option<u16> {
    parse_serve_status_for(raw, None)
}

/// Host-aware serve parsing (I8): in JSON, only the handler registered
/// for this device's DNS name counts — another host on the same port is
/// not our publish. With no device name yet, any host is reported (the
/// caller cannot yet judge published-ness honestly).
pub fn parse_serve_status_for(raw: &str, device: Option<&str>) -> Option<u16> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) {
        if let Some(web) = value.get("Web").and_then(|w| w.as_object()) {
            for (host, cfg) in web {
                if let Some(dev) = device {
                    let bare = host.split(':').next().unwrap_or(host);
                    if bare != dev {
                        continue;
                    }
                }
                if let Some(proxy) = cfg
                    .get("Handlers")
                    .and_then(|h| h.get("/"))
                    .and_then(|h| h.get("Proxy"))
                    .and_then(|p| p.as_str())
                {
                    if let Some(port) = proxy_port(proxy) {
                        return Some(port);
                    }
                }
            }
        }
        return None;
    }
    for line in raw.lines() {
        let line = line.trim();
        if let Some(rest) = line
            .strip_prefix("|-- / proxy ")
            .or_else(|| line.strip_prefix("proxy "))
        {
            if let Some(dev) = device {
                // Text form has no per-host sections we can trust beyond
                // the header line; require the device name to appear in
                // the header preceding the proxy line.
                let header_ok = raw
                    .lines()
                    .take_while(|l| !l.trim().starts_with("proxy") && !l.trim().starts_with("|--"))
                    .any(|l| l.contains(dev));
                if !header_ok {
                    return None;
                }
            }
            if let Some(port) = proxy_port(rest.trim()) {
                return Some(port);
            }
        }
    }
    None
}

fn proxy_port(target: &str) -> Option<u16> {
    let authority = target.split("://").nth(1).unwrap_or(target);
    authority
        .rsplit(':')
        .next()
        .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok())
}

/// The sign-in URL from a captured `tailscale up` log tail.
pub fn parse_login_url(log: &str) -> Option<String> {
    log.split_whitespace()
        .find(|t| t.starts_with("https://login.tailscale.com/"))
        .map(|t| t.trim_end_matches(['.', ',', ')']).to_string())
}

/// The frontend port this stack serves on. Chain: `run.ports` (written by
/// `run.sh`; absent after a clean stop), then `$PORT` (what `run.ps1`
/// reads). Deliberately never the backend bind port: publishing the API
/// port would expose raw JSON endpoints instead of the app.
pub fn frontend_port(data_dir: Option<&Path>) -> Option<u16> {
    if let Some(dir) = data_dir {
        if let Ok(text) = std::fs::read_to_string(dir.join("run.ports")) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("FRONTEND_PORT=") {
                    if let Ok(port) = v.trim().parse::<u16>() {
                        return Some(port);
                    }
                }
            }
        }
    }
    std::env::var("PORT")
        .ok()
        .and_then(|v| v.trim().parse::<u16>().ok())
}

/// Where the wizard persists the chosen public origin. A dedicated file —
/// deliberately not `config.yaml` (cwd-dependent, dialect traps) and not
/// `.env` (the server must not rewrite user shell config).
pub fn origin_path(data_dir: &Path) -> PathBuf {
    data_dir.join("public-origin.json")
}

/// Read a previously persisted origin. Invalid content means "no origin"
/// to the caller, never a boot failure: a stale file must not brick boot.
pub fn read_persisted_origin(data_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(origin_path(data_dir)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let origin = value.get("origin")?.as_str()?.trim();
    // validate_public_origin checks scheme/host/path/query/fragment; an
    // authority carrying credentials is still not a bare origin.
    let has_credentials = origin
        .split("://")
        .nth(1)
        .map(|rest| rest.split('/').next().unwrap_or("").contains('@'))
        .unwrap_or(false);
    if origin.is_empty()
        || has_credentials
        || place_me_core::config::validate_public_origin(origin).is_err()
    {
        None
    } else {
        Some(origin.to_string())
    }
}

/// Persist (or, with `None`, clear) the wizard-chosen origin. Atomic via
/// tmp + rename so a crash mid-write cannot leave a half file behind.
pub fn write_persisted_origin(data_dir: &Path, origin: Option<&str>) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
    let body = match origin {
        Some(o) => serde_json::json!({ "origin": o }).to_string(),
        None => "{}".to_string(),
    };
    let tmp = data_dir.join("public-origin.json.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, origin_path(data_dir)).map_err(|e| e.to_string())?;
    Ok(())
}

/// True when the origin is managed by the environment (loader precedence:
/// env wins over any file, so persisting would silently do nothing).
pub fn env_managed_origin() -> bool {
    std::env::var("PLACE_ME_PUBLIC_ORIGIN")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

/// The data dir probes care about: the resolved boot value when set
/// (production), else config resolution (tests that only set Config).
pub fn data_dir_of(state: &AppState) -> Option<PathBuf> {
    state
        .data_dir
        .clone()
        .or_else(|| state.config.resolve_data_dir().ok())
}

/// Detect the full phone-setup state. Read-only; safe to poll.
pub async fn probe(state: &AppState) -> PhoneSteps {
    let mut steps = PhoneSteps {
        password: crate::app_lock::is_enabled(state)
            || state
                .config
                .secrets
                .api_key
                .as_deref()
                .is_some_and(|k| !k.trim().is_empty()),
        ..Default::default()
    };

    let data_dir = data_dir_of(state);
    steps.frontend_port = frontend_port(data_dir.as_deref());
    if steps.frontend_port.is_none() {
        steps.unknown.push("frontend_port".to_string());
    }

    steps.origin_source = if env_managed_origin() {
        "environment".to_string()
    } else if state.config.public_origin.is_some() {
        "config".to_string()
    } else if state.effective_public_origin().is_some() {
        "wizard".to_string()
    } else {
        "none".to_string()
    };

    let bin = tailscale_bin(state);
    if run_capture(&bin, &["version"], PROBE_TIMEOUT)
        .await
        .is_err()
    {
        steps.unknown.push("installed".to_string());
        return steps;
    }
    steps.tailscale_installed = true;

    match run_capture(&bin, &["status", "--json"], PROBE_TIMEOUT).await {
        Ok(raw) => match parse_status_json(&raw) {
            Some((dns, suffix)) => {
                steps.tailscale_signed_in = true;
                steps.device_name = Some(dns);
                steps.tailnet = Some(suffix);
            }
            None => steps.unknown.push("status".to_string()),
        },
        Err(_) => steps.unknown.push("status".to_string()),
    }

    // Prefer JSON output; fall back to the text form on older CLIs.
    let serve_raw = match run_capture(&bin, &["serve", "status", "--json"], PROBE_TIMEOUT).await {
        Ok(raw) => Ok(raw),
        Err(_) => run_capture(&bin, &["serve", "status"], PROBE_TIMEOUT).await,
    };
    match serve_raw {
        Ok(raw) => {
            steps.serve_port = parse_serve_status_for(&raw, steps.device_name.as_deref());
            if steps.serve_port.is_none()
                && !raw.trim().is_empty()
                && !raw.contains("No serve config")
            {
                steps.unknown.push("serve".to_string());
            }
        }
        Err(_) => steps.unknown.push("serve".to_string()),
    }

    steps.serve_published = matches!(
        (steps.serve_port, steps.frontend_port),
        (Some(serve), Some(front)) if serve == front
    );

    // Operator check: `debug prefs` prints OperatorUser ("" when unset).
    // Only meaningful once installed; a prefs failure is "unknown", which
    // the UI renders as couldn't-check rather than not-operator.
    steps.operator = match run_capture(&bin, &["debug", "prefs"], PROBE_TIMEOUT).await {
        Ok(raw) => match parse_operator_user(&raw) {
            Some(user) => {
                let current = current_username();
                if user.is_empty() {
                    // Explicitly unset in prefs: a real "not operator".
                    false
                } else if current.is_empty() {
                    steps.unknown.push("operator".to_string());
                    false
                } else {
                    usernames_match(&user, &current)
                }
            }
            None => {
                steps.unknown.push("operator".to_string());
                false
            }
        },
        Err(_) => {
            steps.unknown.push("operator".to_string());
            false
        }
    };

    if !steps.tailscale_signed_in {
        if let Some(dir) = data_dir.as_deref() {
            if let Ok(text) = std::fs::read_to_string(dir.join("tailscale-login.log")) {
                let tail: String = text
                    .chars()
                    .rev()
                    .take(8192)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                steps.login_url = parse_login_url(&tail);
            }
        }
    }

    steps
}

// ---------------------------------------------------------------------
// Actions: install / login / publish / unpublish.
// ---------------------------------------------------------------------

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};

use place_me_core::error::Error;

use crate::error::{ApiError, ApiResult};

/// Official Windows installer, pinned to the version verified live on
/// 2026-12-07 (HEAD 200, `application/x-msi`). Bump deliberately: the
/// signer check in `windows_install_command` is what makes downloading it
/// from a server acceptable.
pub const WINDOWS_MSI_URL: &str =
    "https://pkgs.tailscale.com/stable/tailscale-setup-1.106.4-amd64.msi";

const PUBLISH_TIMEOUT: Duration = Duration::from_secs(30);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);
const PROGRESS_FILE: &str = "phone-setup-progress.json";
const INSTALL_LOG: &str = "phone-setup.log";
const LOGIN_LOG: &str = "tailscale-login.log";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneActionAccepted {
    pub started: bool,
    pub run_id: String,
    pub message: String,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/remote-access/install", post(install))
        .route("/remote-access/login", post(login))
        .route("/remote-access/publish", post(publish))
        .route("/remote-access/unpublish", post(unpublish))
        .route("/remote-access/allow-operator", post(allow_operator))
        .route("/remote-access/progress", axum::routing::get(progress))
}

/// `OperatorUser` from `tailscale debug prefs` JSON. Empty string when no
/// operator is set; `None` when the output does not parse as prefs JSON.
pub fn parse_operator_user(raw: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let user = value.get("OperatorUser")?.as_str()?;
    Some(user.to_string())
}

/// The OS user this server runs as. Env first (cheap, portable); the
/// comparison against OperatorUser only needs consistency with how
/// `tailscale set --operator` was invoked (same env on this machine).
pub fn current_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

/// Case-insensitive username comparison, ignoring a Windows domain prefix
/// (`DOMAIN\user`) on either side. Tailscale stores the bare OS user.
pub fn usernames_match(a: &str, b: &str) -> bool {
    fn tail(s: &str) -> &str {
        s.rsplit('\\').next().unwrap_or(s)
    }
    tail(a).eq_ignore_ascii_case(tail(b))
}

fn conflict(state: &AppState, message: impl std::fmt::Display, code: &'static str) -> ApiError {
    ApiError::new(
        Error::validation("phone_access", "setup", message),
        state.environment,
    )
    .with_status(StatusCode::CONFLICT)
    .with_code(code)
}

fn run_id(state: &AppState) -> String {
    format!("run-{}", state.now().timestamp_millis())
}

fn accepted(run_id: String, message: impl Into<String>) -> PhoneActionAccepted {
    PhoneActionAccepted {
        started: true,
        run_id,
        message: message.into(),
    }
}

/// Register a running phone-setup child. Returns the evicted child, if
/// any, so the caller can kill/reap it before spawning a competitor.
fn register_child(
    state: &AppState,
    phase: &str,
    child: tokio::process::Child,
) -> Option<tokio::process::Child> {
    match state.phone_children.lock() {
        Ok(mut map) => map.insert(phase.to_string(), child),
        Err(_) => None,
    }
}

fn child_running(state: &AppState, phase: &str) -> bool {
    match state.phone_children.lock() {
        Ok(mut map) => match map.get_mut(phase) {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        },
        Err(_) => false,
    }
}

/// PowerShell single-quote escaping: double embedded apostrophes.
fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// POSIX single-quote escaping for paths embedded in a shell command.
fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn data_dir_required(state: &AppState) -> ApiResult<PathBuf> {
    data_dir_of(state).ok_or_else(|| {
        conflict(
            state,
            "no data directory is configured, so phone setup cannot store its state",
            "phone_setup_no_data_dir",
        )
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneProgress {
    pub run_id: String,
    pub state: String,
    pub phase: String,
    pub message: String,
    pub error: String,
}

fn read_progress(dir: &Path) -> PhoneProgress {
    let fallback = || PhoneProgress {
        run_id: String::new(),
        state: "idle".to_string(),
        phase: "idle".to_string(),
        message: "No phone setup action has run yet.".to_string(),
        error: String::new(),
    };
    let Ok(raw) = std::fs::read_to_string(dir.join(PROGRESS_FILE)) else {
        return fallback();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return fallback();
    };
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let st = s("state");
    PhoneProgress {
        run_id: s("runId"),
        state: if st.is_empty() {
            "idle".to_string()
        } else {
            st
        },
        phase: s("phase"),
        message: s("message"),
        error: s("error"),
    }
}

fn write_progress(
    dir: &Path,
    run_id: &str,
    state_name: &str,
    phase: &str,
    message: &str,
    error: &str,
) {
    let body = serde_json::json!({
        "runId": run_id,
        "state": state_name,
        "phase": phase,
        "message": message,
        "error": error,
    });
    let tmp = dir.join("phone-setup-progress.json.tmp");
    if std::fs::write(&tmp, body.to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join(PROGRESS_FILE));
    }
}

/// Truncate-or-create a log file and return a handle to append to.
fn open_log(dir: &Path, name: &str, truncate: bool) -> Result<std::fs::File, String> {
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    opts.open(dir.join(name)).map_err(|e| e.to_string())
}

/// Elevated operator grant for this platform. Pure construction, like
/// `install_command`. Linux: `pkexec tailscale set --operator=<user>`
/// (the binary resolves through the same chain as probes). Windows:
/// elevated PowerShell running the resolved tailscale.exe.
fn operator_command(bin: &Path, user: &str) -> InstallCommand {
    operator_command_for(bin, user, host_os())
}

fn operator_command_for(bin: &Path, user: &str, os: HostOs) -> InstallCommand {
    match os {
        HostOs::Windows => {
            let exe = ps_quote(&bin.to_string_lossy());
            let script = format!(
                "Start-Process {exe} -Verb RunAs -Wait -ArgumentList 'set',{op}",
                exe = exe,
                op = ps_quote(&format!("--operator={user}")),
            );
            InstallCommand {
                program: PathBuf::from("powershell.exe"),
                script,
            }
        }
        HostOs::Linux => InstallCommand {
            program: PathBuf::from("pkexec"),
            script: String::new(),
        },
        HostOs::Macos => {
            let shell = format!(
                "{} set {}",
                sh_quote(&bin.to_string_lossy()),
                sh_quote(&format!("--operator={user}"))
            );
            InstallCommand {
                program: PathBuf::from("osascript"),
                script: format!(
                    "do shell script \"{}\" with administrator privileges",
                    shell.replace('\\', "\\\\").replace('"', "\\\"")
                ),
            }
        }
    }
}

async fn spawn_detached(
    program: &Path,
    args: &[&str],
    cwd: Option<&Path>,
    log: std::fs::File,
) -> Result<tokio::process::Child, String> {
    let log_err = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    cmd.spawn()
        .map_err(|e| format!("could not start {}: {e}", program.display()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostOs {
    Windows,
    Linux,
    Macos,
}

fn host_os() -> HostOs {
    if cfg!(windows) {
        HostOs::Windows
    } else if cfg!(target_os = "macos") {
        HostOs::Macos
    } else {
        HostOs::Linux
    }
}

/// The elevated install command for a platform. Pure construction —
/// unit-tested for all three hosts, never executed by a test.
fn install_command_for(dir: &Path, os: HostOs) -> InstallCommand {
    match os {
        HostOs::Windows => {
            let msi = dir.join("tailscale-setup.msi");
            let url = WINDOWS_MSI_URL;
            let msi_q = ps_quote(&msi.to_string_lossy());
            let url_q = ps_quote(url);
            // Download (exact host allowlist), verify signer, then elevate.
            let script = format!(
            "if ([uri]::new({url_q}).Host -ne 'pkgs.tailscale.com') {{ throw 'unexpected MSI host' }}; \
             Invoke-WebRequest -Uri {url_q} -OutFile {msi_q}; \
             $sig = Get-AuthenticodeSignature {msi_q}; \
             if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notlike '*Tailscale*') {{ throw 'MSI signature check failed' }}; \
             Start-Process msiexec.exe -Verb RunAs -Wait -ArgumentList '/i',{msi_q},'/quiet','/norestart'",
            url_q = url_q,
            msi_q = msi_q,
        );
            InstallCommand {
                program: PathBuf::from("powershell.exe"),
                script,
            }
        }
        HostOs::Linux => InstallCommand {
            program: PathBuf::from("pkexec"),
            script: linux_install_script(),
        },
        HostOs::Macos => InstallCommand {
            program: PathBuf::from("osascript"),
            script: macos_install_script(dir),
        },
    }
}

struct InstallCommand {
    program: PathBuf,
    script: String,
}

/// Proven live on Linux Mint 22.3 / Ubuntu noble (see REMOTE_ACCESS.md):
/// noarmor keyring file + `[signed-by=…]` repo line — `apt` silently
/// ignores a bare keyring file, and `.sources` files 404 upstream.
fn linux_install_script() -> String {
    "set -e\n\
curl -fsSL https://pkgs.tailscale.com/stable/ubuntu/noble.noarmor.gpg | tee /usr/share/keyrings/tailscale-archive-keyring.gpg >/dev/null\n\
printf 'deb [signed-by=/usr/share/keyrings/tailscale-archive-keyring.gpg] https://pkgs.tailscale.com/stable/ubuntu noble main\\n' | tee /etc/apt/sources.list.d/tailscale.list >/dev/null\n\
apt-get update\n\
DEBIAN_FRONTEND=noninteractive apt-get install -y tailscale\n\
systemctl enable --now tailscaled\n"
        .to_string()
}

/// macOS uses the signed official package and `osascript`'s built-in admin
/// prompt, because `pkexec` does not exist there. Pure string construction.
fn macos_install_script(dir: &Path) -> String {
    let pkg = dir.join("tailscale-macos.pkg");
    let url = "https://pkgs.tailscale.com/stable/tailscale-macos-latest.pkg";
    let pkg_q = sh_quote(&pkg.to_string_lossy());
    let url_q = sh_quote(url);
    let shell = format!(
        "set -e\n\
         curl -fsSL {url_q} -o {pkg_q}\n\
         pkgutil --check-signature {pkg_q}\n\
         installer -pkg {pkg_q} -target /\n\
         launchctl kickstart -k system/com.tailscale.tailscaled || true"
    );
    format!(
        "do shell script \"{}\" with administrator privileges",
        shell
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    )
}

fn manual_install_hint() -> &'static str {
    manual_install_hint_for(host_os())
}

fn manual_install_hint_for(os: HostOs) -> &'static str {
    match os {
        HostOs::Windows => {
            "Install Tailscale from https://tailscale.com/download/windows, then reopen Settings."
        }
        HostOs::Linux => {
            "Install Tailscale from https://tailscale.com/download/linux, then reopen Settings."
        }
        HostOs::Macos => {
            "Install Tailscale from https://tailscale.com/download/macos, then reopen Settings."
        }
    }
}

async fn install(State(state): State<AppState>) -> ApiResult<Json<PhoneActionAccepted>> {
    let steps = probe(&state).await;
    if steps.tailscale_installed {
        let id = run_id(&state);
        return Ok(Json(accepted(
            id,
            "Tailscale is already installed on this computer. Continue with sign-in below.",
        )));
    }
    let dir = data_dir_required(&state)?;
    let _ = std::fs::create_dir_all(&dir);

    let os = host_os();
    if os == HostOs::Linux
        && std::process::Command::new("pkexec")
            .arg("--version")
            .output()
            .is_err()
    {
        return Err(conflict(
            &state,
            format!(
                "this server has no graphical elevation helper (pkexec). {}",
                manual_install_hint()
            ),
            "phone_setup_no_elevation",
        ));
    }

    let cmd = install_command_for(&dir, os);
    let script_path = dir.join("phone-setup-install.sh");
    if os == HostOs::Linux {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;
        #[cfg(unix)]
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::write(&script_path, &cmd.script)
            .map_err(|e| ApiError::new(Error::Internal(e.to_string()), state.environment))?;
        #[cfg(unix)]
        let _ = std::fs::set_permissions(&script_path, perms);
    }

    if child_running(&state, "installing") {
        return Err(conflict(
            &state,
            "An install is already running. Wait for it to finish, then check the wizard again.",
            "phone_setup_install_running",
        ));
    }
    let id = run_id(&state);
    write_progress(
        &dir,
        &id,
        "running",
        "installing",
        "Installing Tailscale…",
        "",
    );
    let log = open_log(&dir, INSTALL_LOG, true)
        .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;

    let child = match os {
        HostOs::Windows => {
            spawn_detached(
                &cmd.program,
                &[
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    &cmd.script,
                ],
                Some(&dir),
                log,
            )
            .await
        }
        HostOs::Macos => spawn_detached(&cmd.program, &["-e", &cmd.script], Some(&dir), log).await,
        HostOs::Linux => {
            spawn_detached(
                &cmd.program,
                &["bash", &script_path.to_string_lossy()],
                Some(&dir),
                log,
            )
            .await
        }
    }
    .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;

    if let Some(mut old) = register_child(&state, "installing", child) {
        let _ = old.kill().await;
        let _ = old.wait().await;
    }
    let mut child = match state.phone_children.lock() {
        Ok(mut map) => map.remove("installing").expect("just registered"),
        Err(_) => {
            return Err(ApiError::new(
                Error::Internal("internal state lock poisoned".into()),
                state.environment,
            ))
        }
    };
    // Await in the background: the progress file reports done/failed, and
    // the next status probe (installed flips true) is the real signal.
    let progress_dir = dir.clone();
    let progress_id = id.clone();
    tokio::spawn(async move {
        match tokio::time::timeout(INSTALL_TIMEOUT, child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                write_progress(
                    &progress_dir,
                    &progress_id,
                    "done",
                    "installing",
                    "Tailscale installed.",
                    "",
                );
            }
            Ok(Ok(status)) => {
                write_progress(
                    &progress_dir,
                    &progress_id,
                    "failed",
                    "installing",
                    "The installer did not finish.",
                    &format!("exit {status} — see phone-setup.log in the data directory"),
                );
            }
            _ => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                write_progress(
                    &progress_dir,
                    &progress_id,
                    "failed",
                    "installing",
                    "The installer timed out and was stopped.",
                    "see phone-setup.log in the data directory",
                );
            }
        }
    });

    Ok(Json(accepted(
        id,
        if cfg!(windows) {
            "Installing Tailscale… approve the Windows permission prompt, then check back here."
                .to_string()
        } else {
            "Installing Tailscale… enter your password in the system prompt, then check back here."
                .to_string()
        },
    )))
}

async fn login(State(state): State<AppState>) -> ApiResult<Json<PhoneActionAccepted>> {
    let steps = probe(&state).await;
    if !steps.tailscale_installed {
        return Err(conflict(
            &state,
            format!("Tailscale is not installed yet. {}", manual_install_hint()),
            "phone_setup_not_installed",
        ));
    }
    if steps.tailscale_signed_in {
        return Ok(Json(accepted(
            run_id(&state),
            "This computer is already signed in to Tailscale.",
        )));
    }
    let dir = data_dir_required(&state)?;
    let _ = std::fs::create_dir_all(&dir);
    // Truncate per attempt: a stale URL from a previous attempt must never
    // be presented as current.
    let log = open_log(&dir, LOGIN_LOG, true)
        .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;
    if state
        .login_running
        .swap(true, std::sync::atomic::Ordering::SeqCst)
    {
        return Err(conflict(
            &state,
            "A sign-in attempt is already running. Finish it (or wait for it to time out), then try again.",
            "phone_setup_login_running",
        ));
    }
    let bin = tailscale_bin(&state);
    let _child = match spawn_detached(&bin, &["up"], Some(&dir), log).await {
        Ok(c) => c,
        Err(e) => {
            state
                .login_running
                .store(false, std::sync::atomic::Ordering::SeqCst);
            return Err(ApiError::new(Error::Internal(e), state.environment));
        }
    };
    if let Some(mut old) = register_child(&state, "login", _child) {
        let _ = old.kill().await;
        let _ = old.wait().await;
    }
    // Keep the handle registered for the dedupe window; detach a
    // supervisor that owns a clone of the slot: it takes the child out,
    // waits (killing at the 5-minute ceiling), then hands it back is
    // unnecessary — removal already freed the slot for the next attempt
    // only after exit. To keep dedupe honest we instead poll: take the
    // child, wait, and re-check. Simpler and send-safe:
    let slot_state = state.clone();
    tokio::spawn(async move {
        // Take ownership without holding the lock across awaits.
        let child = slot_state
            .phone_children
            .lock()
            .ok()
            .and_then(|mut m| m.remove("login"));
        if let Some(mut child) = child {
            if tokio::time::timeout(std::time::Duration::from_secs(300), child.wait())
                .await
                .is_err()
            {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
        }
        slot_state
            .login_running
            .store(false, std::sync::atomic::Ordering::SeqCst);
    });
    Ok(Json(accepted(
        run_id(&state),
        "Sign-in started. A Tailscale sign-in link will appear here in a moment — open it, sign in, and this page will update itself.",
    )))
}

fn require_published_guards(state: &AppState, steps: &PhoneSteps) -> ApiResult<()> {
    if !steps.password {
        return Err(conflict(
            state,
            "Set an app-lock password (Settings -> Security) or an API key first — the server refuses a public address without authentication.",
            "phone_setup_password_required",
        ));
    }
    if !steps.tailscale_installed {
        return Err(conflict(
            state,
            format!("Tailscale is not installed yet. {}", manual_install_hint()),
            "phone_setup_not_installed",
        ));
    }
    if !steps.tailscale_signed_in {
        return Err(conflict(
            state,
            "Sign in to Tailscale first (step 3 above).",
            "phone_setup_not_signed_in",
        ));
    }
    // Distinguish "known not operator" from "couldn't check": when the
    // operator probe is unknown (prefs unreadable, or this process cannot
    // tell its own username), refusing with the not-operator message would
    // send the reader to a grant flow they may not need. The serve call
    // itself still fails honestly if permission is truly absent.
    if !steps.operator && !steps.unknown.iter().any(|u| u == "operator") {
        return Err(conflict(
            state,
            "This OS user may not publish yet (Tailscale operator not set). Use Allow publishing permission below — it asks your computer for permission once.",
            "phone_setup_not_operator",
        ));
    }
    Ok(())
}

async fn publish(State(state): State<AppState>) -> ApiResult<Json<crate::routes::RemoteAccess>> {
    let steps = probe(&state).await;
    require_published_guards(&state, &steps)?;
    let Some(port) = steps.frontend_port else {
        return Err(conflict(
            &state,
            "Could not tell which port the frontend is on (no run.ports and no $PORT). Start Place Me with ./run.sh (or run.ps1) so the port is recorded, then try again.",
            "phone_setup_port_unknown",
        ));
    };
    // Preflight: never point Serve at a dead port and call it ready.
    let health_url = format!("http://127.0.0.1:{port}/api/health");
    let healthy = state
        .http
        .get(&health_url)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    if !healthy {
        return Err(conflict(
            &state,
            format!(
                "Nothing healthy answered at {health_url}. Is the frontend running on port {port}?"
            ),
            "phone_setup_frontend_unreachable",
        ));
    }

    let dir = data_dir_required(&state)?;
    let bin = tailscale_bin(&state);
    let target = format!("http://127.0.0.1:{port}");
    run_capture(
        &bin,
        &["serve", "--bg", "--https=443", &target],
        PUBLISH_TIMEOUT,
    )
    .await
    .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;

    let after = probe(&state).await;
    let Some(dns) = after.device_name.clone() else {
        return Err(ApiError::new(
            Error::Internal(
                "Serve started but this machine's Tailscale name could not be read back. Check `tailscale serve status`."
                    .to_string(),
            ),
            state.environment,
        ));
    };
    let derived = format!("https://{dns}");
    if let Err(why) = place_me_core::config::validate_public_origin(&derived) {
        return Err(ApiError::new(Error::Internal(why), state.environment));
    }
    // I3: when the environment manages the origin, it is authoritative —
    // applying a derived DNS live would diverge from what a restart loads.
    // Reuse it verbatim and write nothing.
    let origin = if env_managed_origin() {
        state.config.public_origin.clone().unwrap_or(derived)
    } else {
        write_persisted_origin(&dir, Some(&derived))
            .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;
        derived
    };
    state.set_public_origin(Some(origin));

    let fresh = crate::phone_setup::probe(&state).await;
    let origin_now = state.effective_public_origin();
    Ok(Json(crate::routes::RemoteAccess {
        enabled: origin_now.is_some(),
        public_origin: origin_now,
        authenticated_required: fresh.password,
        steps: fresh,
    }))
}

async fn unpublish(State(state): State<AppState>) -> ApiResult<Json<crate::routes::RemoteAccess>> {
    let dir = data_dir_required(&state)?;
    let bin = tailscale_bin(&state);
    let before = probe(&state).await;
    if before.tailscale_installed
        && !before.operator
        && !before.unknown.iter().any(|u| u == "operator")
    {
        return Err(conflict(
            &state,
            "This OS user may not manage publishing yet (Tailscale operator not set). Use Allow publishing permission below, then turn phone access off.",
            "phone_setup_not_operator",
        ));
    }
    // `serve reset` removes every serve config (verified on CLI 1.106).
    // Its result is load-bearing: if it denies, Serve stays up and we must
    // not clear config or claim "off" (C2 — the measured false-success).
    if before.tailscale_installed {
        run_capture(&bin, &["serve", "reset"], PUBLISH_TIMEOUT)
            .await
            .map_err(|e| {
                ApiError::new(
                    Error::Internal(format!(
                        "Tailscale Serve was not turned off ({e}). Phone access is still published; grant publishing permission below and try again."
                    )),
                    state.environment,
                )
                .with_status(StatusCode::CONFLICT)
                .with_code("phone_setup_reset_failed")
            })?;
        let after = probe(&state).await;
        if after.serve_port.is_some() {
            return Err(conflict(
                &state,
                "Tailscale Serve is still publishing after the reset. Phone access was NOT turned off; check `tailscale serve status`.",
                "phone_setup_reset_failed",
            ));
        }
    }
    // Even when the origin is env-managed, Serve is off above and the
    // live + persisted origin must clear now — otherwise the lock-off
    // path stays refused forever with no in-app way out. The env var
    // still wins at the next boot; that residue is reported honestly
    // in the response steps/message by the caller via probe, and the
    // user removes the variable to make it stick across restarts.
    let _ = write_persisted_origin(&dir, None);
    state.set_public_origin(None);
    let steps = probe(&state).await;
    Ok(Json(crate::routes::RemoteAccess {
        enabled: state.effective_public_origin().is_some(),
        public_origin: state.effective_public_origin(),
        authenticated_required: steps.password,
        steps,
    }))
}

async fn progress(State(state): State<AppState>) -> ApiResult<Json<PhoneProgress>> {
    Ok(Json(match data_dir_of(&state) {
        Some(dir) => read_progress(&dir),
        None => PhoneProgress {
            run_id: String::new(),
            state: "idle".to_string(),
            phase: "idle".to_string(),
            message: "No data directory is configured.".to_string(),
            error: String::new(),
        },
    }))
}

async fn allow_operator(State(state): State<AppState>) -> ApiResult<Json<PhoneActionAccepted>> {
    let steps = probe(&state).await;
    if !steps.tailscale_installed {
        return Err(conflict(
            &state,
            format!("Tailscale is not installed yet. {}", manual_install_hint()),
            "phone_setup_not_installed",
        ));
    }
    if steps.operator {
        return Ok(Json(accepted(
            run_id(&state),
            "This user may already publish (Tailscale operator is set).",
        )));
    }
    let user = current_username();
    if user.is_empty() {
        return Err(conflict(
            &state,
            "Could not tell which OS user this server runs as. Run `tailscale set --operator=<your-user>` in a terminal instead.",
            "phone_setup_operator_unknown_user",
        ));
    }
    let dir = data_dir_required(&state)?;
    let _ = std::fs::create_dir_all(&dir);
    let log = open_log(&dir, INSTALL_LOG, true)
        .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;
    let bin = tailscale_bin(&state);
    let cmd = operator_command(&bin, &user);

    let os = host_os();
    if os == HostOs::Linux
        && std::process::Command::new("pkexec")
            .arg("--version")
            .output()
            .is_err()
    {
        return Err(conflict(
            &state,
            "No graphical elevation helper (pkexec) on this system. Run `sudo tailscale set --operator=$USER` in a terminal, then reopen Settings.",
            "phone_setup_no_elevation",
        ));
    }

    let mut child = match os {
        HostOs::Windows => {
            spawn_detached(
                &cmd.program,
                &[
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    &cmd.script,
                ],
                Some(&dir),
                log,
            )
            .await
        }
        HostOs::Macos => spawn_detached(&cmd.program, &["-e", &cmd.script], Some(&dir), log).await,
        HostOs::Linux => {
            spawn_detached(
                &cmd.program,
                &[
                    bin.to_string_lossy().as_ref(),
                    "set",
                    &format!("--operator={user}"),
                ],
                Some(&dir),
                log,
            )
            .await
        }
    }
    .map_err(|e| ApiError::new(Error::Internal(e), state.environment))?;

    let progress_dir = dir.clone();
    let progress_id = run_id(&state);
    let task_progress_id = progress_id.clone();
    tokio::spawn(async move {
        match tokio::time::timeout(INSTALL_TIMEOUT, child.wait()).await {
            Ok(Ok(status)) if status.success() => {
                write_progress(
                    &progress_dir,
                    &task_progress_id,
                    "done",
                    "operator",
                    "Publishing permission granted.",
                    "",
                );
            }
            _ => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                write_progress(
                    &progress_dir,
                    &task_progress_id,
                    "failed",
                    "operator",
                    "The permission prompt did not complete and was stopped.",
                    "see phone-setup.log in the data directory",
                );
            }
        }
    });

    Ok(Json(accepted(
        progress_id,
        "Approve the permission prompt from your computer, then Publish will unlock here.",
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_install_uses_signed_package_and_admin_prompt() {
        let dir = PathBuf::from("/tmp/place me data");
        let cmd = install_command_for(&dir, HostOs::Macos);
        assert_eq!(cmd.program, PathBuf::from("osascript"));
        assert!(cmd.script.starts_with("do shell script \""));
        assert!(cmd.script.contains("with administrator privileges"));
        assert!(cmd
            .script
            .contains("pkgs.tailscale.com/stable/tailscale-macos-latest.pkg"));
        assert!(cmd.script.contains("pkgutil --check-signature"));
        assert!(cmd.script.contains("installer -pkg"));
        assert!(cmd
            .script
            .contains("/tmp/place me data/tailscale-macos.pkg"));
    }

    #[test]
    fn macos_operator_grant_uses_admin_prompt_not_pkexec() {
        let cmd = operator_command_for(
            Path::new("/opt/homebrew/bin/tailscale"),
            "alice",
            HostOs::Macos,
        );
        assert_eq!(cmd.program, PathBuf::from("osascript"));
        assert!(cmd.script.contains("with administrator privileges"));
        assert!(cmd.script.contains("--operator=alice"));
        assert!(!cmd.script.contains("pkexec"));
    }

    #[test]
    fn linux_and_windows_commands_stay_on_their_own_elevation_paths() {
        let linux = install_command_for(Path::new("/tmp"), HostOs::Linux);
        assert_eq!(linux.program, PathBuf::from("pkexec"));
        assert!(linux.script.contains("apt-get install -y tailscale"));

        let windows = install_command_for(Path::new("/tmp"), HostOs::Windows);
        assert_eq!(windows.program, PathBuf::from("powershell.exe"));
        assert!(windows.script.contains("Get-AuthenticodeSignature"));
    }

    #[test]
    fn manual_hint_points_macos_users_at_the_macos_download() {
        assert!(manual_install_hint_for(HostOs::Macos).contains("download/macos"));
        assert!(manual_install_hint_for(HostOs::Linux).contains("download/linux"));
        assert!(manual_install_hint_for(HostOs::Windows).contains("download/windows"));
    }

    #[test]
    fn shell_quote_escapes_apostrophes() {
        assert_eq!(sh_quote("/tmp/it's here"), "'/tmp/it'\\''s here'");
    }
}

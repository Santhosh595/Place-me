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
pub fn parse_serve_status(raw: &str) -> Option<u16> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) {
        if let Some(web) = value.get("Web").and_then(|w| w.as_object()) {
            for (_, host) in web {
                if let Some(proxy) = host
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
    if origin.is_empty() {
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
        Ok(raw) => steps.serve_port = parse_serve_status(&raw),
        Err(_) => steps.unknown.push("serve".to_string()),
    }

    steps.serve_published = matches!(
        (steps.serve_port, steps.frontend_port),
        (Some(serve), Some(front)) if serve == front
    );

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
